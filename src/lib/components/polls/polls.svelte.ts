// The Polls page's state: the account's polls (from the server, only when the core may ask), the
// quota, live updates (`poll-live`) and the actions. Every failure becomes a toast in plain words (`pollError`);
// the core decides access, the page only displays it.

import { on, toAppError } from "$lib/api";
import * as api from "$lib/api/polls";
import { listSources } from "$lib/api/sources";
import { project } from "$lib/stores/project.svelte";
import { license } from "$lib/components/license/state.svelte";

const accountOf = (): string | null => (license.view?.signedIn ? (license.view.account?.email ?? null) : null);
import { toasts } from "$lib/stores/toasts.svelte";
import type { PollConn, PollData, PollInput, PollQuota } from "$lib/types";
import { pollError } from "./model";

export type Selection = { kind: "poll"; id: string } | { kind: "new" } | null;

/** What the page showed when it was last left (polls are the account's; poll sources the
 *  project's), so a return visit draws at once instead of waiting for the server again. */
let kept: {
  /** The signed-in account's email (another account, or none, starts empty). */
  account: string | null;
  project: string | null;
  polls: PollData[];
  quota: PollQuota | null;
  linked: ReadonlyMap<string, string>;
  selection: Selection;
} | null = null;

export class PollsState {
  /** The account's polls, newest first (empty without access). */
  polls = $state.raw<PollData[]>([]);
  /** Null: not asked (no access) or not loaded yet. */
  quota = $state.raw<PollQuota | null>(null);
  /** Poll sources linked to a server poll: poll id → source id ("Use in a source" reuses it). */
  linked = $state.raw<ReadonlyMap<string, string>>(new Map());
  /** How each poll's results arrive (only polls with a stream or a watcher). */
  conn = $state.raw<Readonly<Record<string, PollConn>>>({});
  loaded = $state(false);
  /** "Show my existing polls" was asked this visit. */
  askedExisting = $state(false);
  selection = $state.raw<Selection>(null);
  busy = $state(false);

  #watched: string | null = null;

  constructor() {
    if (!kept || kept.account === null || kept.account !== accountOf()) return;
    // The page as it was left: shown at once, refreshed by `load`.
    this.polls = kept.polls;
    this.quota = kept.quota;
    if (kept.project === (project.current?.path ?? null)) this.linked = kept.linked;
    this.selection = kept.selection?.kind === "poll" ? kept.selection : (kept.polls[0] ? { kind: "poll", id: kept.polls[0].id } : null);
    this.loaded = true;
  }

  /** Events and the first load; returns the teardown. */
  connect(): () => void {
    const s = this.selection;
    if (s?.kind === "poll") this.watch(s.id);
    const offLive = on("poll-live", (l) => {
      this.conn = { ...this.conn, [l.id]: l.conn };
      if (l.poll) this.#put(l.poll);
      if (l.conn === "gone") this.#drop(l.id);
    });
    const offFiles = on("project-files-changed", (c) => {
      if (c.kind === "source") void this.loadSources();
    });
    void this.load();
    return () => {
      if (this.loaded) {
        kept = {
          account: accountOf(),
          project: project.current?.path ?? null,
          polls: this.polls,
          quota: this.quota,
          linked: this.linked,
          selection: this.selection,
        };
      }
      offLive();
      offFiles();
      this.watch(null);
    };
  }

  async load(): Promise<void> {
    await Promise.all([this.loadPolls(), this.loadSources()]);
    this.loaded = true;
    // No selection yet, or the kept one is gone since: the newest poll.
    const s = this.selection;
    if (!s || (s.kind === "poll" && !this.polls.some((p) => p.id === s.id))) {
      const first = this.polls[0] ?? null;
      this.select(first ? { kind: "poll", id: first.id } : null);
    }
  }

  async loadPolls(onDemand = false): Promise<void> {
    try {
      const [polls, quota] = await Promise.all([api.listPolls(onDemand), api.pollsQuota()]);
      this.polls = polls;
      this.quota = quota;
      if (onDemand) this.askedExisting = true;
    } catch (e) {
      // Signed out or offline: the list stays as it was; the page explains with the lock.
      if (onDemand) toasts.push({ kind: "error", message: `Couldn't load your polls: ${pollError(e)}` });
    }
  }

  async loadSources(): Promise<void> {
    try {
      const all = (await listSources()).filter((s) => s.kind === "poll");
      this.linked = new Map(all.flatMap((s) => (s.poll?.pollId ? [[s.poll.pollId, s.id] as const] : [])));
    } catch {
      // No project: no poll sources.
    }
  }

  async refreshQuota(): Promise<void> {
    try {
      this.quota = await api.pollsQuota();
    } catch {
      // Cosmetic: the last numbers stay.
    }
  }

  get selectedPoll(): PollData | null {
    const s = this.selection;
    return s?.kind === "poll" ? (this.polls.find((p) => p.id === s.id) ?? null) : null;
  }

  select(s: Selection): void {
    this.selection = s;
    this.watch(s?.kind === "poll" ? s.id : null);
  }

  /** Live results for the poll on screen (counted in the core: one watch at a time here). */
  watch(id: string | null): void {
    if (this.#watched === id) return;
    const prev = this.#watched;
    this.#watched = id;
    if (prev) void api.watchPoll(prev, false).catch(() => {});
    if (id) void api.watchPoll(id, true).catch(() => {});
  }

  #put(p: PollData): void {
    const i = this.polls.findIndex((x) => x.id === p.id);
    this.polls = i < 0 ? [p, ...this.polls] : this.polls.map((x) => (x.id === p.id ? p : x));
  }

  #drop(id: string): void {
    const i = this.polls.findIndex((x) => x.id === id);
    if (i < 0) return;
    this.polls = this.polls.filter((x) => x.id !== id);
    if (this.selection?.kind === "poll" && this.selection.id === id) {
      const next = this.polls[Math.min(i, this.polls.length - 1)];
      this.select(next ? { kind: "poll", id: next.id } : null);
    }
  }

  /** Runs a poll command; a failure is a toast, the result goes into the list. */
  async #run(what: string, f: () => Promise<PollData | void>): Promise<PollData | null> {
    this.busy = true;
    try {
      const p = await f();
      if (p) this.#put(p);
      return p ?? null;
    } catch (e) {
      if (toAppError(e).code === "cloud" && toAppError(e).apiCode === "not_found") {
        const s = this.selection;
        if (s?.kind === "poll") this.#drop(s.id);
      }
      toasts.push({ kind: "error", message: `Couldn't ${what}: ${pollError(e)}` });
      return null;
    } finally {
      this.busy = false;
    }
  }

  async create(input: PollInput): Promise<PollData | null> {
    const p = await this.#run("create the poll", () => api.createPoll(input));
    if (p) {
      this.select({ kind: "poll", id: p.id });
      void this.refreshQuota();
    }
    return p;
  }

  update = (id: string, input: PollInput) => this.#run("save the poll", () => api.updatePoll(id, input));

  async open(id: string): Promise<void> {
    if (await this.#run("open the poll", () => api.openPoll(id))) void this.refreshQuota();
  }

  async close(id: string): Promise<void> {
    if (await this.#run("close the poll", () => api.closePoll(id))) void this.refreshQuota();
  }

  reset = (id: string) => this.#run("reset the votes", () => api.resetPoll(id));

  async remove(id: string): Promise<void> {
    this.busy = true;
    try {
      await api.deletePoll(id);
      this.#drop(id);
      void this.refreshQuota();
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't delete the poll: ${pollError(e)}` });
    } finally {
      this.busy = false;
    }
  }

  /** A new draft with the same question and answers (to run a closed or expiring poll again). */
  duplicate = (p: PollData) =>
    this.create({
      question: p.question,
      options: p.options.map((o) => o.label),
      showResults: p.showResults,
      ...(p.durationSeconds !== null ? { durationSeconds: p.durationSeconds } : {}),
    });

  /** The poll source showing `p` (made when there is none): bind it on any screen. */
  async useInSource(p: PollData): Promise<string | null> {
    const have = this.linked.get(p.id) ?? (await api.pollSourceFor(p.id).catch(() => null));
    if (have) return have;
    try {
      const doc = await api.createPollSource(p.question.slice(0, 100) || "Poll", p);
      this.linked = new Map([...this.linked, [p.id, doc.id]]);
      return doc.id;
    } catch (e) {
      toasts.push({ kind: "error", message: `Couldn't make a source for this poll: ${toAppError(e).message}` });
      return null;
    }
  }
}
