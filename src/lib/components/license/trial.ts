// The Pro trial popups' words (display only: the core decides which popup is due, see
// core/cloud/trial.rs). `days` is the trial's length from the server, never a fixed number.

import type { CloudLicense, TrialView } from "$lib/types";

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
        body: `It ends on ${day(t.endsAt)}. We'll notify you before it expires. Templates you make with AI during the trial need Pro to edit once it ends.`,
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
        body: "Kinetra continues on Free. Cloud backups you made stay available to download. Templates you made with AI keep working, with a trial mark on air until you upgrade.",
        upgrade: true,
        close: "Continue on Free",
      };
    default:
      return null;
  }
}

/** "5 days left" / "5 hours left" / "Less than an hour left" (the License page's plan line). */
export function trialLeft(endsAt: number, now = Date.now() / 1000): string {
  const s = Math.max(0, endsAt - now);
  if (s >= 86_400) {
    const d = Math.ceil(s / 86_400);
    return d === 1 ? "1 day left" : `${d} days left`;
  }
  const h = Math.floor(s / 3600);
  return h >= 2 ? `${h} hours left` : h === 1 ? "1 hour left" : "Less than an hour left";
}

/** Why this computer has no Pro: a license on the account with Pro features and every computer
 *  in use, none of them this one ("Kinetra Trial covers 1 computer and is in use on STUDIO-PC."). */
export function elsewhereText(licenses: CloudLicense[], hasPro: boolean, name: (plan: string, planName: string | null) => string): string | null {
  if (hasPro) return null;
  const l = licenses.find(
    (l) =>
      l.status === "active" &&
      l.entitlements.some((e) => e.startsWith("pro.")) &&
      l.seats > 0 &&
      l.seats_used >= l.seats &&
      !l.activations.some((a) => a.this_machine),
  );
  if (!l) return null;
  const where = l.activations.find((a) => a.slot === "main")?.machine_name ?? l.activations[0]?.machine_name;
  const covers = l.seats === 1 ? "1 computer" : `${l.seats} computers`;
  return `${name(l.plan, l.plan_name ?? null)} covers ${covers}${where ? ` and is in use on ${where}` : ", all in use"}. This computer uses Free.`;
}
