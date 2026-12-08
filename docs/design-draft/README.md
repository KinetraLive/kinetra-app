# Design draft: two directions for Kinetra's look

This is a draft for choosing a direction. It contains no app code: static HTML/CSS mockups only.
Both directions keep every feature and workflow of today's app. They change the look, not what
the app does. Both start from [`docs/UI_DIRECTION.md`](../UI_DIRECTION.md) and its owner decisions
(section 7).

| File | What it is |
|---|---|
| [`direction-a-graphite.html`](direction-a-graphite.html) | Direction A, "Graphite" |
| [`direction-b-air.html`](direction-b-air.html) | Direction B, "Air" |
| [`contrast.mjs`](contrast.mjs) | WCAG 2.1 contrast of every text and UI pair in both directions and both themes (`node docs/design-draft/contrast.mjs`; exits 1 if a pair misses its target) |
| [`shoot.mjs`](shoot.mjs) | Takes the screenshots (headless installed Edge): `node docs/design-draft/shoot.mjs <folder>` |
| `fonts/` | The woff2 files the mockups use, with their licenses (SIL OFL 1.1) |

Open a file in a browser. The black bar at the top switches between the screens (Control, Template
editor, Rundown, Preferences), the theme (dark, light) and the on-air state (On air, Nothing on
air). The same views open from the URL, for example
`direction-b-air.html?screen=rundown&theme=light&air=off&chrome=0` (`chrome=0` hides the bar).

The mockups use realistic content from the app: the "Evening News" project, its screens (Main
program, Lower thirds, Opener, Confidence, Sports), layers, the Guests source and cues. The
"kinetra" text in the top bar stands in for the real wordmark image, which the app keeps using.

## What both directions share

These follow from UI_DIRECTION.md section 4 and the owner's decisions.

- **Brand color `#0A9CC4`** fills exactly one thing: **TAKE** (with dark ink `#06141A` on it,
  5.85:1). The logo mark uses it for its short top bar. As text or focus color on light
  backgrounds it fails AA (3.20:1 on white), so text and links use **`#06779A`** in the light
  theme (5.11:1 on white) and a lighter cyan in the dark theme (`#3CC3E8` / `#4FCBEE`).
- **TAKE is the only filled button.** CUT is a neutral button next to it.
- **PANIC** is outlined in the danger red while nothing is on air and becomes solid once anything
  is on air (switch with "On air" / "Nothing on air" in the mockup bar).
- **The on-air chip** sits in the top bar: a red "ON AIR · 5 layers" while something is in
  Program, a quiet "Nothing on air" otherwise. Clicking it goes to Control.
- **Tally colors stay reserved for status:** red = Program / on air, green = Preview / cued /
  running. Always a dot with text next to it. No success green; no decoration in red or green.
- **Amber** only for problems and "Automation off".
- **Neutral selection.** Selected items get a raised surface and a neutral marker, never cyan.
- **Mono only for technical values:** addresses, ports, sizes, timecode, keys, hex colors.
- **No shadows, no gradients.** Depth comes from surface steps; borders are `inset` lines. The
  preview checkerboard stays the one functional pattern.
- **Server, outputs, automation and backup status** move out of the toolbars: into a bottom status
  bar in A (UI_DIRECTION 4.3), into a status card under the sidebar in B.
- **"Rundown"** is the run-of-show view of a schedule source (Sources page): times, length,
  NOW / UP NEXT / DONE / DELAYED, the operator's actions (End, Delay, Start now, Set next, Undo,
  Ripple delays), the item form, and where the source is used. Cues stay on Control.

## Direction A · Graphite

**Rationale.** An evolution of today's app, made calmer and more consistent. Kinetra already
reads as a professional tool. A keeps its density, its type and its layout, and tightens the
rules: one filled button, one accent use, status in one place, quieter chrome. An operator who
knows today's app recognizes every panel. It's also the cheaper path to build: mostly token and
CSS changes.

- **Layout:** icon rail on the left (as today, with Control second), panels flush with 1 px
  dividers, a bottom status bar. Control keeps the screens column on the left, Preview / Program in
  the middle with the transport under them and the selected layer's fields below, and layers,
  sources and cues on the right.
- **Fonts:** IBM Plex Sans 400 / 500 / 600 (UI) and IBM Plex Mono 400 / 500 (technical values),
  the fonts the app ships today. SIL OFL 1.1.
- **Type scale:** 11 (uppercase section labels, 0.06em) · 12 · 13 (body) · 15 · 18 · 22 (page
  titles) px.
- **Spacing:** 4 · 8 · 12 · 16 · 24 · 32 px. Rows 32 px, controls 28 px (small 22 px), top bar
  44 px, rail 52 px, status bar 26 px.
- **Radius:** 4 (chips, small controls) · 6 (controls) · 8 (cards, transport) px.

| Token | Dark | Light |
|---|---|---|
| Canvas | `#111214` | `#ECECEA` |
| Panel (surface 1) | `#17181B` | `#FFFFFF` |
| Surface 2 / 3 | `#1D1E22` / `#25272B` | `#F6F6F4` / `#EBEBE8` |
| Divider / field line | `#2D2F34` / `#6C7077` | `#DADAD6` / `#8A8C90` |
| Text / muted | `#ECECE9` / `#A3A6AC` | `#16171A` / `#595C62` |
| Brand fill (TAKE) / ink | `#0A9CC4` / `#06141A` | `#0A9CC4` / `#06141A` |
| Brand as text, focus | `#3CC3E8` | `#06779A` |
| Program (on air) | `#FF4545` | `#D92B2B` |
| Preview (cued) | `#2FD27A` | `#16834A` |
| Warning | `#F5B83D` | `#9A6200` |
| Danger (PANIC, delete) | `#F2676D` | `#C42B31` |

## Direction B · Air

**Rationale.** A softer, more modern look in the style of current design tools: more room, larger
type, rounded cards floating on a darker canvas, pill-shaped controls. Easier on the eyes for a
long show and friendlier for new users who start in Simple mode, while keeping the
broadcast-tool rules (tally colors, one TAKE, PANIC always visible). It changes more: the shell,
Control's layout and the type.

- **Layout:** a labeled sidebar (icon and name, item counts) with the status card at its foot;
  every panel is a card with a 10 px gap on the canvas. Control puts the screens in a tab strip at
  the top (replacing the screens column), gives Preview / Program the full width, shows cues as a
  grid of buttons and the bound source's rows below, and the layers with the selected layer's
  fields on the right.
- **Fonts:** Instrument Sans 400 / 500 / 600 / 700 (UI) and IBM Plex Mono 400 / 500 (technical
  values). Both SIL OFL 1.1, bundled as woff2 like today's fonts. (Instrument Sans would replace
  IBM Plex Sans in the UI only; template fonts don't change.)
- **Type scale:** 12 (labels, sentence case) · 12.5 · 14 (body) · 16 · 20 · 26 (page titles) px.
- **Spacing:** 4 · 8 · 12 · 16 · 20 · 28 · 40 px. Rows 36 px, controls 32 px (small 26 px), top bar
  52 px, sidebar 208 px, card gap 10 px.
- **Radius:** 6 (small) · 8 (controls, rows, inputs) · 14 (cards) px · pill (buttons, chips,
  segmented controls).

| Token | Dark | Light |
|---|---|---|
| Canvas | `#0C0F12` | `#E8EDF0` |
| Card (surface 1) | `#141A1F` | `#FFFFFF` |
| Surface 2 / 3 | `#1A2127` / `#222A31` | `#F3F6F8` / `#E9EEF1` |
| Divider / field line | `#28313A` / `#66727C` | `#D4DCE1` / `#86939B` |
| Text / muted | `#EEF2F5` / `#9CA8B1` | `#0E1417` / `#53616A` |
| Brand fill (TAKE) / ink | `#0A9CC4` / `#06141A` | `#0A9CC4` / `#06141A` |
| Brand as text, focus | `#4FCBEE` | `#06779A` |
| Program (on air) | `#FF4D4D` | `#D42A2A` |
| Preview (cued) | `#34D583` | `#13804A` |
| Warning | `#F6BD4A` | `#965F00` |
| Danger (PANIC, delete) | `#F47076` | `#BF2A30` |

## Contrast (WCAG 2.1 AA)

Output of `node docs/design-draft/contrast.mjs`. Every pair meets its target: 4.5:1 for text, 3:1
for large text and UI parts.

#### A · Graphite

| Pair | Dark | Light | Needs |
|---|---|---|---|
| Body text on panel | 15.00 | 17.92 | 4.5 |
| Body text on canvas | 15.83 | 15.15 | 4.5 |
| 12 px muted text on panel | 7.28 | 6.70 | 4.5 |
| 12 px muted text on raised | 6.13 | 5.61 | 4.5 |
| 12 px muted text on canvas | 7.68 | 5.67 | 4.5 |
| Link / focus text (brand text) on panel | 8.59 | 5.11 | 4.5 |
| TAKE label on brand fill | 5.85 | 5.85 | 4.5 |
| TAKE fill against its panel | 5.55 | 3.20 | 3 |
| On-air chip text on program fill | 5.72 | 4.85 | 4.5 |
| On-air chip fill against the top bar | 5.23 | 4.85 | 3 |
| Outlined PANIC text and border on panel | 5.86 | 5.62 | 4.5 |
| Filled PANIC label (on air) on danger fill | 6.41 | 5.62 | 4.5 |
| Preview tally against panel | 8.98 | 4.80 | 3 |
| Warning text on panel | 9.98 | 5.10 | 4.5 |
| Input border (field line) against panel | 3.57 | 3.37 | 3 |

#### B · Air

| Pair | Dark | Light | Needs |
|---|---|---|---|
| Body text on panel | 15.58 | 18.57 | 4.5 |
| Body text on canvas | 17.07 | 15.74 | 4.5 |
| 12 px muted text on panel | 7.22 | 6.39 | 4.5 |
| 12 px muted text on raised | 5.99 | 5.47 | 4.5 |
| 12 px muted text on canvas | 7.92 | 5.42 | 4.5 |
| Link / focus text (brand text) on panel | 9.28 | 5.11 | 4.5 |
| TAKE label on brand fill | 5.85 | 5.85 | 4.5 |
| TAKE fill against its panel | 5.48 | 3.20 | 3 |
| On-air chip text on program fill | 5.94 | 5.04 | 4.5 |
| On-air chip fill against the top bar | 5.36 | 5.04 | 3 |
| Outlined PANIC text and border on panel | 6.20 | 5.85 | 4.5 |
| Filled PANIC label (on air) on danger fill | 6.87 | 5.85 | 4.5 |
| Preview tally against panel | 9.18 | 4.98 | 3 |
| Warning text on panel | 10.27 | 5.34 | 4.5 |
| Input border (field line) against panel | 3.56 | 3.15 | 3 |

The brand fill as text: `#0A9CC4` on white is 3.20:1 (fails), `#06779A` on white 5.11:1.

## Effect on the `/control` bundle

After the trim PR (#30), `/control` is **26.70 of 29 KB** gz over the shell (92 %): 2.30 KB of
headroom. Colors, type, spacing and radius are CSS: they cost no JavaScript, and fonts are woff2
assets outside the JS budget. What counts is markup and logic that moves into Control's chunk.
These are estimates, to be measured when a direction is built:

| | Changes in Control's chunk | Estimate | `/control` after |
|---|---|---|---|
| A · Graphite | Token swap; the layer fields panel already exists; status bar is in the shell, not Control (it waits for the shell trim, per section 7) | +0.0 to +0.3 KB | ≤ 27.0 KB (93 %) |
| B · Air | Screen tab strip replacing the screens column (about even); cue button grid; the bound source's rows list (can be a lazy chunk); sidebar labels and status card are in the shell | +0.3 to +0.8 KB (rows list lazy: +0.3) | ≤ 27.5 KB (95 %) |

Both fit under 29 KB with headroom: about 2.0 KB with A, 1.5 to 2.0 KB with B. Both stay over the
90 % flag line, where `/control` already is after the trim. B's sidebar labels and the shell's
status card add a few hundred bytes to the shell (every route), which the shell trim that
section 7 plans would cover.

## What each would take

- **A:** new values for the tokens in `src/app.css`; a quieter top bar; the bottom status bar
  (after the shell trim); selection markers and buttons per the rules above; `tokens.test.ts`
  updated for the new pairs. Mostly CSS, page by page.
- **B:** everything in A, plus: the card layout in the shell and on every page (gaps instead of
  dividers), the labeled sidebar, Control's new layout (screen tabs, cue grid, rows list), pill
  controls, and Instrument Sans bundled (4 weights, about 17 KB woff2 each for latin, plus latin-ext) with its license
  in the licenses dialog. CLAUDE.md's design-system section would change with it ("panels flush
  with 1 px dividers", "IBM Plex Sans").

Nothing here is built. No implementation until a direction is picked.
