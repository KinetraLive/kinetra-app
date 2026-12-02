// The Pro trial popups' words (display only: the core decides which popup is due, see
// core/cloud/trial.rs). `days` is the trial's length from the server, never a fixed number.

import type { TrialView } from "$lib/types";

export interface TrialCopy {
  title: string;
  body: string;
  /** Offer "Upgrade to Pro". */
  upgrade: boolean;
  /** The closing button's label. */
  close: string;
}

const trialName = (days: number | null) => (days ? `${days}-day Pro trial` : "Pro trial");

/** "Dec 9" / "Dec 9 at 3:12 PM" from unix seconds. */
const day = (unix: number) => new Date(unix * 1000).toLocaleDateString("en-US", { month: "short", day: "numeric" });
const time = (unix: number) => new Date(unix * 1000).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });

/** "in 2 days" / "in 5 hours" / "in less than an hour". */
function left(endsAt: number, now: number): string {
  const s = Math.max(0, endsAt - now);
  if (s >= 86_400) {
    const d = Math.round(s / 86_400);
    return d === 1 ? "in 1 day" : `in ${d} days`;
  }
  const h = Math.floor(s / 3600);
  return h >= 2 ? `in ${h} hours` : h === 1 ? "in 1 hour" : "in less than an hour";
}

export function trialCopy(t: TrialView, now = Date.now() / 1000): TrialCopy | null {
  switch (t.show) {
    case "started":
      return {
        title: `You've received a ${trialName(t.days)}`,
        body: `It ends on ${day(t.endsAt)}. We'll notify you before it expires.`,
        upgrade: false,
        close: "Got it",
      };
    case "endsSoon":
      return {
        title: `Your Pro trial ends ${left(t.endsAt, now)}`,
        body: `It ends on ${day(t.endsAt)} at ${time(t.endsAt)}. Upgrade to keep Pro features.`,
        upgrade: true,
        close: "Not now",
      };
    case "ended":
      return {
        title: `Your ${trialName(t.days)} has ended`,
        body: "Kinetra continues on Free. Cloud backups you made stay available to download.",
        upgrade: true,
        close: "Continue on Free",
      };
    default:
      return null;
  }
}
