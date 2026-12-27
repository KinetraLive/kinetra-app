// The Dashboard's title: "Good morning / afternoon / evening, <first name>" from this computer's
// clock (morning before 12, afternoon 12–18, evening from 18) and the signed-in account's name.

export type PartOfDay = "morning" | "afternoon" | "evening";

export function partOfDay(at: Date): PartOfDay {
  const h = at.getHours();
  return h < 12 ? "morning" : h < 18 ? "afternoon" : "evening";
}

/** The first word of the account's name; null without one (never the email address). */
export function firstName(name: string | null | undefined): string | null {
  const first = name?.trim().split(/\s+/)[0];
  return first ? first.slice(0, 40) : null;
}

export function greeting(at: Date, name: string | null | undefined): string {
  const who = firstName(name);
  return `Good ${partOfDay(at)}${who ? `, ${who}` : ""}`;
}
