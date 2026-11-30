// Kept data for drawing pages at once (perf pass phase 2): the last reply of a list command, per
// open project, so a page visited before draws its final layout in the first frame from what it
// saw last, then refreshes in the background (stale while revalidate) and replaces it.
//
// - `kept(key)`: the last value, or null (never loaded, or another project is open now).
// - `fetchKept(key, load)`: calls `load`, keeps the reply and returns it; concurrent calls for the
//   same key share one request.
// - `keep(key, value)`: after a mutation whose reply already holds the new list.
//
// Keys starting with "app:" hold data that is the same for every project (the built-in presets)
// and survive a project switch. Everything else is dropped when another project opens: every
// read checks the open project's folder first.
//
// Pages always refresh on mount, so a kept value is at most one visit old and an outside edit
// (`project-files-changed`) shows within that visit's refresh. Plain module state, no runes: pages
// copy the value into their own `$state` (one shared chunk of a few hundred bytes).

import { project } from "./project.svelte";

let owner: string | null = null;
const values = new Map<string, unknown>();
const inflight = new Map<string, Promise<unknown>>();

const isApp = (key: string) => key.startsWith("app:");

/** Drops the project's values when another project (or none) is open now. */
function sync(): string | null {
  const path = project.current?.path ?? null;
  if (path !== owner) {
    owner = path;
    for (const k of [...values.keys()]) if (!isApp(k)) values.delete(k);
    for (const k of [...inflight.keys()]) if (!isApp(k)) inflight.delete(k);
  }
  return path;
}

/** The last value kept under `key` for the open project, or null. */
export function kept<T>(key: string): T | null {
  const path = sync();
  if (!path && !isApp(key)) return null;
  return (values.get(key) as T | undefined) ?? null;
}

/** Keeps `value` under `key` for the open project. */
export function keep<T>(key: string, value: T): void {
  const path = sync();
  if (!path && !isApp(key)) return;
  values.set(key, value);
}

/** Loads, keeps and returns; concurrent calls for one key share the request. */
export function fetchKept<T>(key: string, load: () => Promise<T>): Promise<T> {
  const path = sync();
  const running = inflight.get(key) as Promise<T> | undefined;
  if (running) return running;
  const p = load().then(
    (v) => {
      // A reply for a project that is no longer open is returned but not kept.
      if (inflight.get(key) === p) inflight.delete(key);
      if (isApp(key) || (path && project.current?.path === path)) keep(key, v);
      return v;
    },
    (e: unknown) => {
      if (inflight.get(key) === p) inflight.delete(key);
      throw e;
    },
  );
  inflight.set(key, p);
  return p;
}

/** Forgets one key (a mutation whose reply doesn't hold the new list). */
export function forget(key: string): void {
  values.delete(key);
}

/** Forgets everything (tests start each case from nothing). */
export function forgetAll(): void {
  values.clear();
  inflight.clear();
}
