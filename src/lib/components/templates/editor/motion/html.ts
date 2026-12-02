// Just enough HTML for the Motion dock: the element tree of a look's markup with each start
// tag's place in the text, so the dock can find `data-anim` names, tell text and list elements
// (their default unit is %), and name an element picked in the preview (add or change its
// `data-anim`) without touching anything else in the markup.

export interface HtmlEl {
  tag: string;
  /** Offset of `<` and of the character after the start tag's `>`. */
  start: number;
  tagEnd: number;
  attrs: Map<string, { value: string; start: number; end: number }>;
  children: HtmlEl[];
  /** The element's own text (not its children's). */
  text: string;
}

const VOID = new Set(["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"]);
const RAW = new Set(["script", "style", "textarea", "title"]);

/** The element tree (top-level elements). Tolerant: stray end tags are ignored, unclosed
 *  elements close at the end. */
export function parseHtml(html: string): HtmlEl[] {
  const top: HtmlEl[] = [];
  const stack: HtmlEl[] = [];
  let i = 0;
  const n = html.length;
  const addText = (s: string) => {
    if (stack.length) stack[stack.length - 1].text += s;
  };
  while (i < n) {
    const lt = html.indexOf("<", i);
    if (lt < 0) {
      addText(html.slice(i));
      break;
    }
    addText(html.slice(i, lt));
    if (html.startsWith("<!--", lt)) {
      const e = html.indexOf("-->", lt + 4);
      i = e < 0 ? n : e + 3;
      continue;
    }
    if (html[lt + 1] === "/") {
      const gt = html.indexOf(">", lt);
      const tag = html.slice(lt + 2, gt < 0 ? n : gt).trim().toLowerCase();
      const at = stack.map((s) => s.tag).lastIndexOf(tag);
      if (at >= 0) stack.length = at;
      i = gt < 0 ? n : gt + 1;
      continue;
    }
    const m = /^<([a-zA-Z][\w:-]*)/.exec(html.slice(lt, lt + 64));
    if (!m) {
      addText("<");
      i = lt + 1;
      continue;
    }
    const tag = m[1].toLowerCase();
    // Attributes until the start tag's `>` (quotes respected).
    const attrs: HtmlEl["attrs"] = new Map();
    let j = lt + m[0].length;
    let selfClose = false;
    while (j < n) {
      while (j < n && /\s/.test(html[j])) j++;
      if (html[j] === ">") {
        j++;
        break;
      }
      if (html.startsWith("/>", j)) {
        selfClose = true;
        j += 2;
        break;
      }
      const a = /^[^\s"'>/=]+/.exec(html.slice(j, j + 256));
      if (!a) {
        j++;
        continue;
      }
      const aStart = j;
      const name = a[0].toLowerCase();
      j += a[0].length;
      let k = j;
      while (k < n && /\s/.test(html[k])) k++;
      let value = "";
      if (html[k] === "=") {
        k++;
        while (k < n && /\s/.test(html[k])) k++;
        const q = html[k];
        if (q === '"' || q === "'") {
          const e = html.indexOf(q, k + 1);
          value = html.slice(k + 1, e < 0 ? n : e);
          j = e < 0 ? n : e + 1;
        } else {
          const v = /^[^\s>]*/.exec(html.slice(k))![0];
          value = v;
          j = k + v.length;
        }
      }
      if (!attrs.has(name)) attrs.set(name, { value, start: aStart, end: j });
    }
    const el: HtmlEl = { tag, start: lt, tagEnd: j, attrs, children: [], text: "" };
    (stack.length ? stack[stack.length - 1].children : top).push(el);
    i = j;
    if (selfClose || VOID.has(tag)) continue;
    if (RAW.has(tag)) {
      const close = html.toLowerCase().indexOf(`</${tag}`, j);
      i = close < 0 ? n : close;
      continue;
    }
    stack.push(el);
  }
  return top;
}

/** The template root: the first element of the markup. */
export const rootOf = (html: string) => parseHtml(html)[0] ?? null;

/** The element at `path` (child indices from the root). */
export function atPath(root: HtmlEl | null, path: number[]): HtmlEl | null {
  let el = root;
  for (const i of path) el = el?.children[i] ?? null;
  return el;
}

function* walk(el: HtmlEl): Generator<HtmlEl> {
  yield el;
  for (const c of el.children) yield* walk(c);
}

export interface AnimEl {
  name: string;
  /** Repeats per list row (`data-each`) or shows a bound text field: % by default. */
  pct: boolean;
  list: boolean;
}

/** Every `data-anim` element of the look, in document order (each name once). */
export function animElements(html: string, textKeys: ReadonlySet<string>): AnimEl[] {
  const root = rootOf(html);
  const out: AnimEl[] = [];
  if (!root) return out;
  const seen = new Set<string>();
  for (const el of walk(root)) {
    const name = el.attrs.get("data-anim")?.value.trim() ?? "";
    if (!/^[a-z][a-z0-9-]{0,31}$/.test(name) || seen.has(name)) continue;
    seen.add(name);
    const list = el.attrs.has("data-each");
    const keys = [...el.text.matchAll(/\{\{\s*\.?([\w-]+)\s*\}\}/g)].map((m) => m[1]);
    out.push({ name, list, pct: list || el.text.includes("{{.") || keys.some((k) => textKeys.has(k)) });
  }
  return out;
}

/** A name for an element: its first class, else the field it shows, else its tag. */
export function suggestName(el: HtmlEl, taken: ReadonlySet<string>): string {
  const cls = el.attrs.get("class")?.value.trim().split(/\s+/)[0] ?? "";
  const bound = /\{\{\s*\.?([\w-]+)\s*\}\}/.exec(el.text)?.[1] ?? "";
  let base = (cls || bound || el.tag).toLowerCase().replace(/[^a-z0-9-]+/g, "-").replace(/^[^a-z]+/, "").replace(/-+$/, "");
  if (!base) base = "element";
  base = base.slice(0, 28);
  if (!taken.has(base)) return base;
  for (let i = 2; ; i++) if (!taken.has(`${base}-${i}`)) return `${base}-${i}`;
}

/** The markup with `el` named `name` (its data-anim set or added; nothing else changes). */
export function setAnimName(html: string, el: HtmlEl, name: string): string {
  const a = el.attrs.get("data-anim");
  if (a) return `${html.slice(0, a.start)}data-anim="${name}"${html.slice(a.end)}`;
  // Before `>` or `/>` of the start tag.
  const close = html[el.tagEnd - 2] === "/" ? el.tagEnd - 2 : el.tagEnd - 1;
  const pad = /\s/.test(html[close - 1]) ? "" : " ";
  return `${html.slice(0, close)}${pad}data-anim="${name}"${html[close] === "/" ? " " : ""}${html.slice(close)}`;
}
