// Release notes as the update dialog and Preferences › About show them: one item per line
// (CHANGELOG.md writes one paragraph per line; a canary's fallback is "- commit subject" lines).

/** The items of a version's notes: one per non-empty line, a leading "-", "*" or "•" dropped. */
export function noteItems(notes: string | null | undefined): string[] {
  return (notes ?? "")
    .split(/\r?\n/)
    .map((l) => l.trim().replace(/^[-*•]\s+/, "").trim())
    .filter(Boolean);
}

/** "Dec 8, 2026" from an RFC 3339 date; "" when there is none or it doesn't parse. */
export function releaseDate(date: string | null | undefined): string {
  if (!date) return "";
  const d = new Date(date);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
}
