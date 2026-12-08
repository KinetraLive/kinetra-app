// WCAG 2.1 contrast of every text / UI pair the two design directions use, in both themes.
// node docs/design-draft/contrast.mjs   (prints Markdown tables; fails if a pair misses its target)

const hex = (h) => h.replace("#", "").match(/../g).map((x) => parseInt(x, 16) / 255);
const lin = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const lum = (h) => {
  const [r, g, b] = hex(h).map(lin);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
export const ratio = (a, b) => {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

/** Each direction's palettes: the same keys in both themes. */
export const DIRECTIONS = {
  "A · Graphite": {
    dark: {
      bg: "#111214", s1: "#17181b", s2: "#1d1e22", s3: "#25272b", line: "#2d2f34", lineStrong: "#6c7077",
      text: "#ecece9", muted: "#b5b8bd", brand: "#0a9cc4", brandInk: "#06141a", brandText: "#3cc3e8", tbarFill: "#0a9cc4",
      program: "#ff4545", programInk: "#0c0d11", preview: "#2fd27a", warning: "#f5b83d", danger: "#f2676d", panicInk: "#0c0d11",
    },
    light: {
      bg: "#ececea", s1: "#ffffff", s2: "#f6f6f4", s3: "#ebebe8", line: "#dadad6", lineStrong: "#8a8c90",
      text: "#16171a", muted: "#4b4e54", brand: "#0a9cc4", brandInk: "#06141a", brandText: "#06779a", tbarFill: "#06779a",
      program: "#d92b2b", programInk: "#ffffff", preview: "#16834a", warning: "#9a6200", danger: "#c42b31", panicInk: "#ffffff",
    },
  },
  "B · Air": {
    dark: {
      bg: "#0c0f12", s1: "#141a1f", s2: "#1a2127", s3: "#222a31", line: "#28313a", lineStrong: "#66727c",
      text: "#eef2f5", muted: "#b3bec6", brand: "#0a9cc4", brandInk: "#06141a", brandText: "#4fcbee", tbarFill: "#0a9cc4",
      program: "#ff4d4d", programInk: "#0c0d11", preview: "#34d583", warning: "#f6bd4a", danger: "#f47076", panicInk: "#0c0d11",
    },
    light: {
      bg: "#e8edf0", s1: "#ffffff", s2: "#f3f6f8", s3: "#e9eef1", line: "#d4dce1", lineStrong: "#86939b",
      text: "#0e1417", muted: "#45525a", brand: "#0a9cc4", brandInk: "#06141a", brandText: "#06779a", tbarFill: "#06779a",
      program: "#d42a2a", programInk: "#ffffff", preview: "#13804a", warning: "#965f00", danger: "#bf2a30", panicInk: "#ffffff",
    },
  },
};

/** [label, foreground key, background key, target]: 4.5 text, 3 large text / UI parts. */
const PAIRS = [
  ["Body text on panel", "text", "s1", 4.5],
  ["Body text on canvas", "text", "bg", 4.5],
  ["12 px muted text on panel", "muted", "s1", 4.5],
  ["12 px muted text on raised", "muted", "s3", 4.5],
  ["12 px muted text on canvas", "muted", "bg", 4.5],
  ["Secondary text in layer and cue rows (surface 2)", "muted", "s2", 4.5],
  ["Link / focus text (brand text) on panel", "brandText", "s1", 4.5],
  ["TAKE label and its Ctrl+Enter hint on brand fill", "brandInk", "brand", 4.5],
  ["TAKE fill against its panel", "brand", "s1", 3],
  ["On-air chip text on program fill", "programInk", "program", 4.5],
  ["On-air chip fill against the top bar", "program", "s1", 3],
  ["Outlined PANIC text, Shift+Esc hint and border on panel", "danger", "s1", 4.5],
  ["Filled PANIC label and hint (on air) on danger fill", "panicInk", "danger", 4.5],
  ["Preview tally against panel", "preview", "s1", 3],
  ["Warning text on panel", "warning", "s1", 4.5],
  ["Input border (field line) against panel", "lineStrong", "s1", 3],
  ["T-bar track border against panel", "lineStrong", "s1", 3],
  ["T-bar fill against its track (dark: brand, light: brand text)", "tbarFill", "s3", 3],
  ["T-bar handle against its track", "text", "s3", 3],
  ["T-bar % on panel", "text", "s1", 4.5],
  ["Tooltip text (panel color on body-text fill)", "s1", "text", 4.5],
  ["Transition control and popover borders against panel", "lineStrong", "s1", 3],
];

let failed = 0;
for (const [name, themes] of Object.entries(DIRECTIONS)) {
  console.log(`\n### ${name}\n\n| Pair | Dark | Light | Needs |\n|---|---|---|---|`);
  for (const [label, fg, bg, need] of PAIRS) {
    const d = ratio(themes.dark[fg], themes.dark[bg]);
    const l = ratio(themes.light[fg], themes.light[bg]);
    const mark = (r) => (r >= need ? r.toFixed(2) : `**${r.toFixed(2)} ✗**`);
    if (d < need || l < need) failed++;
    console.log(`| ${label} | ${mark(d)} | ${mark(l)} | ${need} |`);
  }
}
console.log(`\nBrand #0a9cc4 as text on white: ${ratio("#0a9cc4", "#ffffff").toFixed(2)} (fails 4.5), on #111214: ${ratio("#0a9cc4", "#111214").toFixed(2)}; #06779a on white: ${ratio("#06779a", "#ffffff").toFixed(2)}.`);
if (failed) {
  console.error(`${failed} pair(s) below target`);
  process.exit(1);
}
