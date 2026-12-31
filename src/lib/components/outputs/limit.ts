/**
 * Words for the plan's output limit (`OutputLimitView`, `core::output_limit`): how many are in
 * use, the message when a turn-on was refused (naming what runs, so it's easy to switch), and the
 * outputs that didn't start at launch. Pure, so Preferences, the main window's notice and the
 * Dashboard's pre-show check say the same thing.
 */
import type { OutputLimitView, RefusedOutput } from "$lib/types";

/** "1 of 1 in use". */
export const inUse = (v: OutputLimitView): string => `${v.used} of ${v.limit} in use`;

/** "Program", "Program and Stage", "Program, Stage and Lobby". */
export function nameList(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

/** "Kinetra Free runs 1 output at a time" / "Your plan runs 8 outputs at a time". */
export function runsAtATime(v: OutputLimitView): string {
  const plan = v.free ? "Kinetra Free" : "Your plan";
  return `${plan} runs ${v.limit} ${v.limit === 1 ? "output" : "outputs"} at a time`;
}

/** What to turn off first: the running outputs by name (up to two), else "one". */
function turnOff(v: OutputLimitView): string {
  const names = v.running;
  return names.length >= 1 && names.length <= 2 ? `Turn off ${nameList(names)} first` : "Turn one off first";
}

/** What the plan allows and what to do about it; the upgrade part only on Free below Pro. */
export function limitParts(v: OutputLimitView): { lead: string; upgrade: string | null } {
  return { lead: `${runsAtATime(v)}. ${turnOff(v)}`, upgrade: v.upgradeTo ? `upgrade to Pro for up to ${v.upgradeTo}` : null };
}

/** The whole message as text: "Kinetra Free runs 1 output at a time. Turn off Program first, or
 * upgrade to Pro for up to 8." */
export function limitMessage(v: OutputLimitView): string {
  const { lead, upgrade } = limitParts(v);
  return upgrade ? `${lead}, or ${upgrade}.` : `${lead}.`;
}

/** Why output `id` is off because of the limit, if it is. */
export const refusalOf = (v: OutputLimitView | null, id: string): RefusedOutput | undefined =>
  v?.refused.find((r) => r.id === id);

/** The outputs that didn't start at launch, by name. */
export const notStartedNames = (v: OutputLimitView | null): string[] =>
  (v?.refused ?? []).filter((r) => r.reason === "start").map((r) => r.name);

/** Outputs held back at launch or after a display change so they don't cover Kinetra's window. */
export const coveringRefusals = (v: OutputLimitView | null): RefusedOutput[] => (v?.refused ?? []).filter((r) => r.reason === "cover");

/** The main window's notice (any plan): "Program didn't start, so it doesn't cover Kinetra." */
export function coverNotice(v: OutputLimitView | null): string | null {
  const names = coveringRefusals(v).map((r) => r.name);
  if (names.length === 0) return null;
  return `${nameList(names)} didn't start, so ${names.length === 1 ? "it doesn't" : "they don't"} cover Kinetra.`;
}

/** For the pre-show check: "Program and Stage didn't start" (null when every output started),
 * whether the limit or covering Kinetra kept them off. */
export function notStartedLine(v: OutputLimitView | null): string | null {
  const names = [...notStartedNames(v), ...coveringRefusals(v).map((r) => r.name)];
  return names.length === 0 ? null : `${nameList(names)} didn't start`;
}

/** The main window's notice while on Free: "Kinetra Free runs 1 output at a time, so Stage and
 * Lobby didn't start." Null when nothing was held back, or after an upgrade (they then start
 * when turned on). */
export function notStartedNotice(v: OutputLimitView | null): string | null {
  const names = notStartedNames(v);
  if (!v?.free || names.length === 0) return null;
  return `${runsAtATime(v)}, so ${nameList(names)} didn't start.`;
}
