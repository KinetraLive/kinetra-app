// Release notes as the update dialog and Preferences › About show them. CHANGELOG.md groups a
// version's items under "### New" / "### Changed" / "### Fixed", one "- item" per line, with
// **bold** for a renamed thing's new name. Older notes are one paragraph per line, and a canary's
// fallback is "- commit subject" lines: both are items without a group. A line without "- " after
// the groups (a stable release's "Full changelog: kinetra.live/changelog") is a footer. Web
// addresses (https://…, and kinetra.live with its subdomains) become links; nothing else does.

/** One run of an item's text; `bold` from `**…**`, `href` for a web address (always https). */
export interface NoteRun {
  text: string;
  bold: boolean;
  href?: string;
}

/**
 * A group of items: `title` from a `### Title` line, null for items before any. `footer`: plain
 * lines after titled groups, shown as text rather than list items.
 */
export interface NoteGroup {
  title: string | null;
  items: NoteRun[][];
  footer?: boolean;
}

const HEADING = /^#{1,6}\s+(.+?)\s*#*$/;

const BULLET = /^[-*•]\s+/;

function clean(line: string): string {
  return line.trim().replace(BULLET, "").trim();
}

// https://… or a bare (sub)domain of kinetra.live, with an optional path. No lookbehind (older
// WebKit on macOS 11 lacks it): the character before is checked in code.
const WEB = /https:\/\/[^\s<>"]+|(?:[a-z0-9-]+\.)*kinetra\.live(?:\/[^\s<>"]*)?/gi;
// Sentence punctuation after an address isn't part of it.
const TRAILING = /[.,;:!?)\]'"]+$/;

/** `text` split into plain runs and link runs, all with `bold`. */
function linkRuns(text: string, bold: boolean, runs: NoteRun[]): void {
  let at = 0;
  WEB.lastIndex = 0;
  for (let m = WEB.exec(text); m; m = WEB.exec(text)) {
    const before = text[m.index - 1];
    // Part of a longer word, address or email (x@kinetra.live, notkinetra.live): not a link.
    if (before !== undefined && /[\w@./-]/.test(before)) continue;
    const address = m[0].replace(TRAILING, "");
    if (!address || /^https:\/\/$/i.test(address)) continue;
    if (m.index > at) runs.push({ text: text.slice(at, m.index), bold });
    const href = /^https:\/\//i.test(address) ? address : `https://${address}`;
    runs.push({ text: address, bold, href });
    at = m.index + address.length;
    WEB.lastIndex = at;
  }
  if (at < text.length) runs.push({ text: text.slice(at), bold });
}

/** An item's runs: `**…**` bold, web addresses links, the rest plain; a lone `**` stays as text. */
export function noteRuns(item: string): NoteRun[] {
  const runs: NoteRun[] = [];
  const re = /\*\*(.+?)\*\*/g;
  let at = 0;
  for (let m = re.exec(item); m; m = re.exec(item)) {
    if (m.index > at) linkRuns(item.slice(at, m.index), false, runs);
    linkRuns(m[1], true, runs);
    at = m.index + m[0].length;
  }
  if (at < item.length) linkRuns(item.slice(at), false, runs);
  return runs;
}

/** A version's notes in groups; empty groups are left out. */
export function noteGroups(notes: string | null | undefined): NoteGroup[] {
  const groups: NoteGroup[] = [];
  let group: NoteGroup = { title: null, items: [] };
  for (const raw of (notes ?? "").split(/\r?\n/)) {
    const heading = HEADING.exec(raw.trim());
    if (heading) {
      if (group.items.length) groups.push(group);
      group = { title: heading[1], items: [] };
      continue;
    }
    const line = clean(raw);
    if (!line) continue;
    // A plain line after a titled group: the footer.
    if (group.title !== null && !BULLET.test(raw.trim())) {
      if (group.items.length) groups.push(group);
      group = { title: null, items: [], footer: true };
    }
    group.items.push(noteRuns(line));
  }
  if (group.items.length) groups.push(group);
  return groups;
}

/** "Dec 8, 2026" from an RFC 3339 date; "" when there is none or it doesn't parse. */
export function releaseDate(date: string | null | undefined): string {
  if (!date) return "";
  const d = new Date(date);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
}
