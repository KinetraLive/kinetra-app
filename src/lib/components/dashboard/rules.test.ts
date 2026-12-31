// The Dashboard's pure rules: the greeting, the Getting started steps and the pre-show check.
import { describe, expect, it } from "vitest";
import type {
  CloudView,
  LiveScreenView,
  OutputConfig,
  OutputStatus,
  ServerStatus,
  SourceSummary,
  TemplateSummary,
} from "$lib/types";
import { firstName, greeting, partOfDay } from "./greeting";
import { ago, overall, preShowRows, type PreShowInput } from "./preshow";
import { showStart, startSteps } from "./start";

const at = (h: number, m = 0) => new Date(2026, 11, 19, h, m);

describe("greeting", () => {
  it("follows the local clock: morning before 12, afternoon 12 to 18, evening from 18", () => {
    expect(partOfDay(at(0))).toBe("morning");
    expect(partOfDay(at(11, 59))).toBe("morning");
    expect(partOfDay(at(12))).toBe("afternoon");
    expect(partOfDay(at(17, 59))).toBe("afternoon");
    expect(partOfDay(at(18))).toBe("evening");
    expect(partOfDay(at(23, 59))).toBe("evening");
  });

  it("uses the account's first name, or none", () => {
    expect(greeting(at(9), "Ada  Lovelace")).toBe("Good morning, Ada");
    expect(greeting(at(13), null)).toBe("Good afternoon");
    expect(greeting(at(20), "   ")).toBe("Good evening");
    expect(firstName("x".repeat(60))).toHaveLength(40);
  });
});

const tmpl = { id: "t" } as TemplateSummary;
const screenWith = (layers: Partial<LiveScreenView["layers"][number]>[]): LiveScreenView =>
  ({
    screen: { id: "s1", name: "Main", width: 1920, height: 1080, background: "transparent" },
    layers: layers.map((l, n) => ({ id: `l${n}`, name: `Layer ${n}`, onAir: false, fields: {}, fieldDefs: [], pending: false, ...l })),
  }) as LiveScreenView;

describe("Getting started", () => {
  it("ticks template and screen from the project, the rest from the record", () => {
    const none = startSteps([], [], undefined);
    expect(none.map((s) => s.done)).toEqual([false, false, false, false]);
    const some = startSteps([tmpl], [screenWith([{}])], { connected: true });
    expect(some.map((s) => s.done)).toEqual([true, true, true, false]);
    expect(some.every((s) => s.href.startsWith("https://docs.kinetra.live/"))).toBe(true);
  });

  it("a screen with only a media layer doesn't count as a template on a screen", () => {
    const media = screenWith([{ media: {} as never }]);
    expect(startSteps([tmpl], [media], undefined)[1].done).toBe(false);
  });

  it("shows until every step is done or it was hidden", () => {
    const all = startSteps([tmpl], [screenWith([{}])], { connected: true, onAir: true });
    expect(showStart(all, { connected: true, onAir: true })).toBe(false);
    const open = startSteps([], [], undefined);
    expect(showStart(open, undefined)).toBe(true);
    expect(showStart(open, { hidden: true })).toBe(false);
  });
});

const running: ServerStatus = { state: "running", port: 7770, url: "http://127.0.0.1:7770", lanUrl: "http://192.168.1.5:7770" };
const base = (over: Partial<PreShowInput> = {}): PreShowInput => ({
  now: 1_000_000_000,
  server: running,
  lanOn: false,
  screens: [],
  viewers: {},
  outputs: [],
  outputStatus: [],
  sources: [],
  controlApi: null,
  midi: null,
  osc: null,
  cloud: null,
  ...over,
});
const row = (i: PreShowInput, id: string) => preShowRows(i).find((r) => r.id === id);

describe("pre-show check", () => {
  it("server: running with LAN, the URL to copy follows LAN", () => {
    expect(row(base(), "server")).toMatchObject({ level: "ok", reason: "Running · LAN off", action: { kind: "copy", url: "http://127.0.0.1:7770" } });
    expect(row(base({ lanOn: true }), "server")).toMatchObject({ reason: "Running · LAN on", action: { url: "http://192.168.1.5:7770" } });
    expect(row(base({ server: { state: "error", code: "portInUse", port: 7770, message: "" } as ServerStatus }), "server")).toMatchObject({
      level: "broken",
      reason: "Port 7770 is in use",
      action: { kind: "prefs", section: "server" },
    });
    expect(row(base({ server: { state: "stopped" } }), "server")?.level).toBe("broken");
  });

  it("screens: connected count and on-air layers; nothing connected offers the URL", () => {
    const s = screenWith([{ onAir: true }, { onAir: true }, {}]);
    expect(row(base({ screens: [s], viewers: { s1: 2 } }), "screen:s1")).toMatchObject({ level: "ok", reason: "2 connected · 2 on air" });
    expect(row(base({ screens: [s] }), "screen:s1")).toMatchObject({
      level: "check",
      reason: "Nothing connected · 2 on air",
      action: { kind: "copy", url: "http://127.0.0.1:7770/screen/s1" },
    });
  });

  it("screens: a display output showing it counts as connected", () => {
    const outputs = [{ id: "o1", name: "Stage left", enabled: true, kind: "display", screenId: "s1" }] as OutputConfig[];
    const outputStatus = [{ id: "o1", state: "showing", message: null }] as OutputStatus[];
    expect(row(base({ screens: [screenWith([{}])], outputs, outputStatus }), "screen:s1")).toMatchObject({ level: "ok", reason: "On Stage left" });
  });

  it("outputs: NDI says dropping frames or no receivers, never a count", () => {
    const outputs = [{ id: "n", name: "NDI 1", enabled: true, kind: "ndi", screenId: "s1" }] as OutputConfig[];
    const st = (ndi: object) => [{ id: "n", state: "showing", message: null, ndi }] as OutputStatus[];
    expect(row(base({ outputs, outputStatus: st({ receivers: 2, dropping: false }) }), "output:n")).toMatchObject({ level: "ok", reason: "Sending" });
    expect(row(base({ outputs, outputStatus: st({ receivers: 0, dropping: false }) }), "output:n")).toMatchObject({ level: "check", reason: "No receivers" });
    expect(row(base({ outputs, outputStatus: st({ receivers: 1, dropping: true }) }), "output:n")).toMatchObject({ level: "check", reason: "Dropping frames" });
  });

  it("outputs: DeckLink late / dropped / reference, missing runtime is broken, disabled ones are left out", () => {
    const outputs = [
      { id: "d", name: "SDI 1", enabled: true, kind: "decklink", screenId: "s1" },
      { id: "x", name: "Off", enabled: false, kind: "display", screenId: "s1" },
    ] as OutputConfig[];
    const st = (decklink: object, state = "showing") => [{ id: "d", state, message: null, decklink }] as OutputStatus[];
    const ok = { running: true, late: 0, dropped: 0, reference: "locked" };
    expect(row(base({ outputs, outputStatus: st(ok) }), "output:d")).toMatchObject({ level: "ok", reason: "Playing" });
    expect(row(base({ outputs, outputStatus: st({ ...ok, late: 3, reference: "notLocked" }) }), "output:d")).toMatchObject({
      level: "check",
      reason: "3 late · Reference not locked",
    });
    expect(row(base({ outputs, outputStatus: st(ok, "deckLinkMissing") }), "output:d")).toMatchObject({ level: "broken", action: { section: "outputs" } });
    expect(row(base({ outputs, outputStatus: st(ok) }), "output:x")).toBeUndefined();
  });

  it("outputs: those that didn't start above the plan's limit get a row; refused turn-ons don't", () => {
    const outputs = [
      { id: "a", name: "Program", enabled: false, kind: "display", screenId: "s1" },
      { id: "b", name: "Stage", enabled: false, kind: "ndi", screenId: "s1" },
    ] as OutputConfig[];
    const outputLimit = {
      used: 1,
      limit: 1,
      free: true,
      upgradeTo: 8,
      running: ["Lobby"],
      refused: [
        { id: "a", name: "Program", reason: "start" },
        { id: "b", name: "Stage", reason: "turnOn" },
      ],
    } as const;
    const view = { ...outputLimit, running: [...outputLimit.running], refused: [...outputLimit.refused] };
    expect(row(base({ outputs, outputLimit: view }), "output:a")).toMatchObject({
      level: "check",
      reason: "Didn't start · Kinetra Free runs 1 output at a time",
      action: { section: "outputs" },
    });
    // After an upgrade the row says how to start it (it never starts by itself).
    const paid = { ...view, limit: 8, free: false, upgradeTo: null };
    expect(row(base({ outputs, outputLimit: paid }), "output:a")).toMatchObject({ level: "check", reason: "Didn't start · Turn it on to start it" });
    expect(row(base({ outputs, outputLimit: view }), "output:b")).toBeUndefined();
    expect(row(base({ outputs }), "output:a")).toBeUndefined();
  });

  it("data sources: only those in use, with last fetch and rows, or the error", () => {
    const api = (state: string, extra: object = {}) =>
      ({ id: "a", name: "Scores", usedBy: ["s1"], api: { state, lastOkAt: 1_000_000_000 - 120_000, rows: 12, message: null, ...extra } }) as unknown as SourceSummary;
    expect(row(base({ sources: [api("ok")] }), "source:a")).toMatchObject({ level: "ok", reason: "Updated 2 min ago · 12 rows" });
    expect(row(base({ sources: [api("error", { message: "HTTP 500" })] }), "source:a")).toMatchObject({
      level: "broken",
      reason: "HTTP 500",
      action: { kind: "href", href: "/sources/a" },
    });
    const unused = { ...api("error"), usedBy: [] } as SourceSummary;
    expect(row(base({ sources: [unused] }), "source:a")).toBeUndefined();
  });

  it("Control API, MIDI and OSC show only when set up", () => {
    expect(preShowRows(base()).map((r) => r.id)).toEqual(["server", "screens"]);
    const controlApi = { enabled: true, clients: [{ name: "Companion" }] } as never;
    expect(row(base({ controlApi }), "control")).toMatchObject({ level: "ok", reason: "Companion connected" });
    const midi = { devices: [{ name: "APC mini", input: true }] as never, named: ["APC mini", "X-Touch"] };
    expect(row(base({ midi }), "midi")).toMatchObject({ level: "check", reason: "X-Touch not connected" });
    expect(row(base({ osc: { state: "listening", port: 9000, lan: false } }), "osc")).toMatchObject({ level: "ok" });
  });

  it("cloud backup only for a project with backup on", () => {
    const cloud = (project: object | null, state = "ok") => ({ access: "available", state, project }) as unknown as CloudView;
    expect(row(base({ cloud: cloud(null) }), "cloud")).toBeUndefined();
    expect(row(base({ cloud: cloud({ backup: false }) }), "cloud")).toBeUndefined();
    expect(row(base({ cloud: cloud({ backup: true, lastBackupAt: new Date(1_000_000_000 - 3_600_000).toISOString() }) }), "cloud")).toMatchObject({
      level: "ok",
      reason: "Backed up 1 h ago",
    });
    expect(row(base({ cloud: cloud({ backup: true, error: "Couldn't reach the server" }) }), "cloud")?.level).toBe("broken");
  });

  it("overall: Ready, or how many things to check", () => {
    expect(overall(preShowRows(base()))).toEqual({ ready: false, text: "1 thing to check" });
    expect(overall(preShowRows(base({ screens: [screenWith([{}])], viewers: { s1: 1 } })))).toEqual({ ready: true, text: "Ready" });
    const two = base({ screens: [screenWith([{}]), { ...screenWith([{}]), screen: { ...screenWith([]).screen, id: "s2" } }] });
    expect(overall(preShowRows(two))).toEqual({ ready: false, text: "2 things to check" });
    expect(ago(0, 30_000)).toBe("just now");
  });
});
