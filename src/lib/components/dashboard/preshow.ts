// The Dashboard's pre-show check: one row per thing the show depends on, built only from what
// Kinetra already knows (live state, browser sources per screen, outputs, data sources, Control
// API, MIDI, OSC, cloud backup). Plain TypeScript so the rules are unit-testable.
//
// Levels: `ok` (green dot), `check` (amber: worth a look), `broken` (red error text with a warning
// icon; never a red dot, red is on air). Things a project doesn't use get no row.

import { runsAtATime } from "$lib/components/outputs/limit";
import type {
  CloudView,
  ControlApiView,
  LiveScreenView,
  MidiDevice,
  OscStatus,
  OutputConfig,
  OutputLimitView,
  OutputStatus,
  ScreenViewers,
  ServerStatus,
  SourceSummary,
} from "$lib/types";

export type Level = "ok" | "check" | "broken";

export type RowAction =
  | { kind: "copy"; url: string; label: string }
  | { kind: "href"; href: string; label: string }
  | { kind: "prefs"; section: string; label: string };

export interface PreShowRow {
  /** Stable: "server", "screen:<id>", "output:<id>", "source:<id>", "control", "midi", "osc", "cloud". */
  id: string;
  label: string;
  level: Level;
  /** One line. */
  reason: string;
  action?: RowAction;
}

export interface PreShowInput {
  now: number;
  server: ServerStatus | null;
  lanOn: boolean;
  screens: readonly LiveScreenView[];
  viewers: ScreenViewers;
  outputs: readonly OutputConfig[];
  outputStatus: readonly OutputStatus[];
  /** The plan's output limit: outputs that didn't start at launch get a row. */
  outputLimit?: OutputLimitView | null;
  sources: readonly SourceSummary[];
  controlApi: ControlApiView | null;
  /** Only with MIDI mappings in the project: the devices they name (null = any) and what's connected. */
  midi: { devices: readonly MidiDevice[]; named: readonly string[] } | null;
  osc: OscStatus | null;
  cloud: CloudView | null;
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** "2 min ago" from epoch ms. */
export function ago(at: number, now: number): string {
  const s = Math.max(0, Math.round((now - at) / 1000));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return `${Math.floor(s / 86400)} d ago`;
}

function serverRow(i: PreShowInput): PreShowRow {
  const s = i.server;
  const lan = i.lanOn ? "LAN on" : "LAN off";
  const prefs = { kind: "prefs", section: "server", label: "Server settings" } as const;
  switch (s?.state) {
    case "running": {
      const url = (i.lanOn && s.lanUrl) || s.url;
      return { id: "server", label: "Output server", level: "ok", reason: `Running · ${lan}`, action: { kind: "copy", url, label: "Copy URL" } };
    }
    case "starting":
      return { id: "server", label: "Output server", level: "check", reason: "Starting…" };
    case "error":
      return {
        id: "server",
        label: "Output server",
        level: "broken",
        reason: s.code === "portInUse" ? `Port ${s.port} is in use` : "Couldn't start",
        action: prefs,
      };
    default:
      return { id: "server", label: "Output server", level: "broken", reason: "Stopped", action: prefs };
  }
}

/** Display output windows that show a screen right now (a fill + key pair in one spanning window
 *  counts once). */
function windowsOf(screenId: string, i: PreShowInput): OutputConfig[] {
  const st = new Map(i.outputStatus.map((s) => [s.id, s]));
  return i.outputs.filter((o) => o.enabled && o.screenId === screenId && st.get(o.id)?.state === "showing");
}

function screenRows(i: PreShowInput): PreShowRow[] {
  const running = i.server?.state === "running" ? i.server : null;
  if (i.screens.length === 0)
    return [{ id: "screens", label: "Screens", level: "check", reason: "No screens yet", action: { kind: "href", href: "/screens", label: "Screens" } }];
  return i.screens.map((v) => {
    const id = v.screen.id;
    const n = i.viewers[id] ?? 0;
    const onAir = v.layers.filter((l) => l.onAir).length;
    const air = onAir > 0 ? ` · ${onAir} on air` : "";
    const outs = windowsOf(id, i);
    if (n > 0) return { id: `screen:${id}`, label: v.screen.name, level: "ok", reason: `${n} connected${air}` };
    if (outs.length > 0)
      return { id: `screen:${id}`, label: v.screen.name, level: "ok", reason: `On ${outs.map((o) => o.name).join(", ")}${air}` };
    const url = running ? `${(i.lanOn && running.lanUrl) || running.url}/screen/${id}` : null;
    return {
      id: `screen:${id}`,
      label: v.screen.name,
      level: "check",
      reason: `Nothing connected${air}`,
      ...(url ? { action: { kind: "copy", url, label: "Copy URL" } as const } : {}),
    };
  });
}

function outputRows(i: PreShowInput): PreShowRow[] {
  const prefs = { kind: "prefs", section: "outputs", label: "Outputs" } as const;
  const rows: PreShowRow[] = [];
  for (const o of i.outputs) {
    if (!o.enabled) {
      const r = i.outputLimit?.refused.find((x) => x.id === o.id && x.reason === "start");
      if (r && i.outputLimit) {
        rows.push({
          id: `output:${o.id}`,
          label: o.name,
          level: "check",
          reason: i.outputLimit.free ? `Didn't start · ${runsAtATime(i.outputLimit)}` : "Didn't start · Turn it on to start it",
          action: prefs,
        });
      }
      continue;
    }
    const s = i.outputStatus.find((x) => x.id === o.id);
    const row = (level: Level, reason: string): PreShowRow => ({
      id: `output:${o.id}`,
      label: o.name,
      level,
      reason,
      ...(level === "ok" ? {} : { action: prefs }),
    });
    if (!s) {
      rows.push(row("check", "Starting…"));
      continue;
    }
    switch (s.state) {
      case "displayMissing":
        rows.push(row("broken", "Display not connected"));
        continue;
      case "screenMissing":
        rows.push(row("broken", "Its screen is gone"));
        continue;
      case "ndiMissing":
        rows.push(row("broken", "NDI Runtime isn't installed"));
        continue;
      case "deckLinkMissing":
        rows.push(row("broken", "Desktop Video isn't installed"));
        continue;
      case "failed":
        rows.push(row("broken", s.message ?? "Couldn't start"));
        continue;
      case "noProject":
      case "off":
        continue;
    }
    if (s.ndi) {
      if (s.ndi.dropping) rows.push(row("check", "Dropping frames"));
      else if (s.ndi.receivers === 0) rows.push(row("check", "No receivers"));
      else rows.push(row("ok", "Sending"));
      continue;
    }
    if (s.decklink) {
      const d = s.decklink;
      const problems = [
        d.late > 0 ? `${d.late} late` : "",
        d.dropped > 0 ? `${d.dropped} dropped` : "",
        d.reference === "notLocked" ? "Reference not locked" : "",
      ].filter(Boolean);
      if (!d.running) rows.push(row("check", "Starting…"));
      else if (problems.length) rows.push(row("check", problems.join(" · ")));
      else rows.push(row("ok", "Playing"));
      continue;
    }
    rows.push(row("ok", s.message ?? "Showing"));
  }
  return rows;
}

function sourceRows(i: PreShowInput): PreShowRow[] {
  const rows: PreShowRow[] = [];
  for (const s of i.sources) {
    // Only live data the show uses: a source no layer is bound to can't spoil it.
    if (s.usedBy.length === 0) continue;
    const open = { kind: "href", href: `/sources/${s.id}`, label: "Open source" } as const;
    const row = (level: Level, reason: string): PreShowRow => ({
      id: `source:${s.id}`,
      label: s.name,
      level,
      reason,
      ...(level === "ok" ? {} : { action: open }),
    });
    const rowsText = (n: number) => plural(n, "row");
    if (s.api) {
      const a = s.api;
      const fresh = a.lastOkAt ? `Updated ${ago(a.lastOkAt, i.now)} · ${rowsText(a.rows)}` : null;
      switch (a.state) {
        case "error":
          rows.push(row("broken", a.message ?? "Couldn't fetch"));
          break;
        case "secretMissing":
          rows.push(row("broken", "A secret is missing on this computer"));
          break;
        case "backoff":
          rows.push(row("check", `Retrying${a.message ? ` · ${a.message}` : ""}`));
          break;
        case "paused":
          rows.push(row("check", "Paused"));
          break;
        default:
          rows.push(fresh ? row("ok", fresh) : row(a.state === "fetching" ? "ok" : "check", a.state === "fetching" ? "Fetching…" : "Not fetched yet"));
      }
    } else if (s.socket) {
      const k = s.socket;
      switch (k.state) {
        case "live":
        case "connected":
          rows.push(row("ok", `Live · ${rowsText(k.rows)}`));
          break;
        case "error":
          rows.push(row("broken", k.message ?? "Couldn't connect"));
          break;
        case "paused":
          rows.push(row("check", "Paused"));
          break;
        case "stale":
          rows.push(row("check", "No new data"));
          break;
        case "idle":
          rows.push(row("check", "Not connected yet"));
          break;
        default:
          rows.push(row("check", "Connecting…"));
      }
    } else if (s.poll) {
      const p = s.poll;
      if (!p.pollId) rows.push(row("check", "No poll linked"));
      else if (p.conn === "gone") rows.push(row("broken", "The poll was deleted"));
      else if (p.conn === "signedOut") rows.push(row("broken", "Sign in to show results"));
      else if (p.conn === "live" || p.conn === "polling") rows.push(row("ok", `${plural(p.totalVotes, "vote")}`));
      else rows.push(row("check", "Connecting…"));
    }
  }
  return rows;
}

function controlRows(i: PreShowInput): PreShowRow[] {
  const rows: PreShowRow[] = [];
  const c = i.controlApi;
  if (c?.enabled) {
    const names = [...new Set(c.clients.map((x) => x.name))];
    rows.push(
      names.length
        ? { id: "control", label: "Control API", level: "ok", reason: `${names.join(", ")} connected` }
        : {
            id: "control",
            label: "Control API",
            level: "check",
            reason: "Nothing connected",
            action: { kind: "prefs", section: "control-api", label: "Control API" },
          },
    );
  }
  if (i.midi) {
    const present = new Set(i.midi.devices.filter((d) => d.input).map((d) => d.name));
    const missing = i.midi.named.filter((n) => !present.has(n));
    const action = { kind: "prefs", section: "midi", label: "MIDI settings" } as const;
    if (missing.length) rows.push({ id: "midi", label: "MIDI", level: "check", reason: `${missing.join(", ")} not connected`, action });
    else if (present.size === 0) rows.push({ id: "midi", label: "MIDI", level: "check", reason: "No MIDI device connected", action });
    else rows.push({ id: "midi", label: "MIDI", level: "ok", reason: [...present].join(", ") });
  }
  const o = i.osc;
  if (o?.state === "listening") rows.push({ id: "osc", label: "OSC", level: "ok", reason: `Listening on port ${o.port}` });
  else if (o?.state === "error")
    rows.push({
      id: "osc",
      label: "OSC",
      level: "broken",
      reason: o.code === "portInUse" ? `Port ${o.port} is in use` : o.message,
      action: { kind: "prefs", section: "osc", label: "OSC settings" },
    });
  return rows;
}

function cloudRow(i: PreShowInput): PreShowRow | null {
  const c = i.cloud;
  const p = c?.project;
  if (!c || c.access !== "available" || !p?.backup) return null;
  const row = (level: Level, reason: string): PreShowRow => ({
    id: "cloud",
    label: "Cloud backup",
    level,
    reason,
    ...(level === "ok" ? {} : { action: { kind: "prefs", section: "cloud", label: "Cloud backup" } as const }),
  });
  if (p.run) return row("ok", p.run.paused ? "Paused while on air" : "Backing up…");
  if (p.error) return row("broken", p.error);
  if (p.conflict) return row("check", "Changed on another computer");
  if (p.question) return row("check", "Needs an answer");
  if (c.state === "full") return row("check", "Storage is full");
  if (c.state === "lapsed") return row("check", "Backups are paused");
  if (p.lastBackupAt) {
    const t = Date.parse(p.lastBackupAt);
    if (!Number.isNaN(t)) return row("ok", `Backed up ${ago(t, i.now)}`);
  }
  return row("check", "Not backed up yet");
}

export function preShowRows(i: PreShowInput): PreShowRow[] {
  const rows = [serverRow(i)];
  const outdated = i.server?.state === "running" ? (i.server.outdatedRenderers?.length ?? 0) : 0;
  if (outdated > 0)
    rows.push({
      id: "outdated",
      label: "Browser sources",
      level: "check",
      // The card shows the existing notice below the rows (which screens, what to update).
      reason: `${plural(outdated, "browser source")} on an outdated browser`,
    });
  rows.push(...screenRows(i), ...outputRows(i), ...sourceRows(i), ...controlRows(i));
  const cloud = cloudRow(i);
  if (cloud) rows.push(cloud);
  return rows;
}

/** "Ready", or how many rows need a look. */
export function overall(rows: readonly PreShowRow[]): { ready: boolean; text: string } {
  const n = rows.filter((r) => r.level !== "ok").length;
  return n === 0 ? { ready: true, text: "Ready" } : { ready: false, text: `${plural(n, "thing")} to check` };
}
