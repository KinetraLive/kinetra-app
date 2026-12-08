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
| [`states.html`](states.html) | Control with nothing on air and on air, side by side (`?dir=a` or `b`, `&theme=dark` or `light`) |
| [`shoot.mjs`](shoot.mjs) | Takes the screenshots (headless installed Edge) and checks the monitors and the transition column at 1280, 1440 and 1920 px (exits 1 if anything is off): `node docs/design-draft/shoot.mjs <folder>` |
| `fonts/` | The woff2 files the mockups use, with their licenses (SIL OFL 1.1) |

Open a file in a browser. The black bar at the top switches between the screens (Control, Template
editor, Rundown, Preferences), the theme (dark, light) and the on-air state (On air, Nothing on
air, T-bar at 40 %; they always show Control, since that is what the state is about). The same views open from the URL, for example
`direction-b-air.html?screen=rundown&theme=light&air=off&chrome=0` (`chrome=0` hides the bar;
`tbar=40` shows the T-bar mid-transition, `pop=1` opens the transition popover).

The mockups use realistic content from the app: the "Evening News" project, its screens (Main
program, Lower thirds, Opener, Confidence, Sports), layers, the Guests source and cues. The
"kinetra" text in the top bar stands in for the real wordmark image, which the app keeps using.

## What both directions share

These follow from UI_DIRECTION.md section 4 and the owner's decisions.

- **One meaning per color.** Brand blue `#0A9CC4` = the primary action: it fills **TAKE** (with
  dark ink `#06141A` on it, 5.85:1) and the logo's short top bar, nothing else. Red = on air and
  PANIC. Green = Preview / cued and healthy status (server running, outputs, automation on).
  Amber = a problem that needs attention (an item running late or delayed, the firewall notice);
  when Automation off is switched on it uses that same warning style. Everything else (selection,
  "Next" markers, "changes on next take", the design box, timeline clips) is neutral.
- **Brand as text or focus ring** (no longer used as text in the mockups): `#0A9CC4` fails AA on
  light backgrounds (3.20:1 on white), so a focus ring uses **`#06779A`** in the light theme
  (5.11:1 on white) and a lighter cyan in the dark theme (`#3CC3E8` / `#4FCBEE`).
- **TAKE is the only filled button.** CUT is a neutral button next to it.
- **PANIC** follows #28: a full-strength danger-red outline while nothing is on air, a filled
  danger-red button (dark label in the dark theme, white in the light theme) once anything is on
  air. Only the paint changes, never the size. [`states.html`](states.html) shows both states side
  by side.
- **The on-air chip** sits in the top bar: a red "ON AIR · 2 layers" while something is in
  Program, a quiet "Nothing on air" otherwise. Clicking it goes to Control. It counts Program
  layers on every screen, so the mock data keeps everything on air on Main program: the chip, the
  screen tab or list, the Layers panel ("2 on air · 1 cued"), Preview / Program and TAKE's tooltip
  ("1 in · 1 updated") all show the same 2 layers on air and 1 cued. With nothing on air they all
  read 0 on air, 3 cued, "3 in". Each count is shown once: the chip and the Layers panel; nothing
  repeats it under the monitors.
- **Screen markers:** a screen (B's tabs, A's list) shows a red dot and a count only when it has
  layers on air ("Main program ● 2", read out as "2 layers on air"); otherwise nothing.
- **Monitors and the transition column:** one row, Preview | transition column | Program, as in
  the app's Studio mode (`control/studio/StudioStage.svelte`). A fixed-height header row (Play in /
  Play out on Preview, the name only on Program), then the two monitors, exactly 16:9 with the same
  width, height and top and bottom edges, and between them a 128 px column centered with equal
  gaps that spans exactly the monitors' height (it takes no height of its own, so the monitors set
  the row). The tally line is drawn inside the monitor so it doesn't move the edges. Nothing sits
  under the monitors.
- **The column** shows only what is used every take: **TAKE** (brand fill, with a small
  "Ctrl+Enter" inside), the **transition control** under it, **CUT** (neutral), and the **T-bar**
  beside them at full height.
  - The transition control reads the current transition ("Crossfade / 500 ms", "Auto", "Cut") and
    opens a small popover with the type (**Cut / Auto / Crossfade**) and the **duration** in ms (the
    app's 100 to 5000 ms field, used by Crossfade). Escape or a click outside closes it.
  - The T-bar: a visible track with a border, a fill from the bottom showing how far Preview has
    gone to Program, a large neutral handle with grip lines (wider than the track, 26 px tall), and
    the percentage under it. Bottom is Program (0 %), top is the take done (100 %), as
    `TBar.svelte` works today: releasing at the top commits, anywhere else goes back. The T-bar
    40 % state shows Program mid-mix: the new graphics at 40 %, the old ones fading out.
  - Shortcuts are in tooltips: TAKE "Take to Program · Ctrl+Enter" plus what the take does ("1 in ·
    1 updated", "3 in"), CUT "Cut to Program · Ctrl+Shift+Enter", the T-bar "Drag up to take".
- **Fit**, measured by `shoot.mjs` (Control, dark, both monitors identical in every case), before
  (round 4: 152 px column, panel 280 to 372 / 380 px, 16 px gaps) and now:

  | Width | A before | A now | B before | B now |
  |---|---|---|---|---|
  | 1280 px | 365 × 205 | **390 × 219** | 342 × 192 | **367 × 206** |
  | 1440 px | 428 × 240 | **458 × 258** | 405 × 228 | **435 × 245** |
  | 1920 px | 640 × 360 | **672 × 378** | 545 × 307 | **581 × 327** |

  The room comes from the narrower column (128 px), 12 px gaps, and the side panel (264 to 340
  px), which one-line layers allow. A hides the screens column in Studio mode in favor of a screen
  picker above the monitors (the app does the same), and B's sidebar folds to icons below 1600 px.
  The column's contents fit at every width (80 px spare at 1280 in B, the tightest case).
- **Layers: one line per layer**: the dot (red on air, green cued), the name, the F-key and one
  action (Clear on air, Uncue when cued). A second line only for an unusual state ("Changes on next
  take"). The other actions (Cue in Preview, Assign MIDI, Set hotkey) stay in the row's right-click menu,
  as in the app today.
- **One surface per region.** Rows, cues, sources and run-of-show items have no box of their own:
  spacing, a hover background and a subtle selected background (the selected layer, the NEXT cue,
  the current guest, the Now item). Keys and badges are outlined, not filled. A's layer fields
  sit flush under the monitors instead of in a card.
- **Sidebar sections** are the app's sections today (`NAV_ITEMS` in
  `src/lib/components/shell/nav.ts`): Dashboard (`routes/(app)/dashboard`), Control, Templates,
  Sources, Screens, Flows (`routes/(app)/flows`, shown in Advanced mode only) and Polls, with
  Preferences at the bottom. Control is second, per the owner's decision in UI_DIRECTION section 7
  (today it's last).
- **Status is a dot with text**, never color alone. No decoration in red or green.
- **Small text meets AA with margin:** secondary text is at least 6.8:1 on every surface, key hints
  (Ctrl+Enter, Shift+Esc, F1…) are at full strength and 10.5–11.5 px.
- **Neutral selection.** Selected items get a raised surface and a neutral marker, never cyan.
- **Mono only for technical values:** addresses, ports, sizes, timecode, keys, hex colors.
- **No shadows, no gradients.** Depth comes from surface steps; borders are `inset` lines. The
  preview checkerboard stays the one functional pattern.
- **Server, outputs, automation and backup status** move out of the toolbars: into a bottom status
  bar in A (UI_DIRECTION 4.3), into a status card under the sidebar in B.
- **"Rundown"** is where the run of show is operated in the app today: Kinetra has no rundown
  section or route. A schedule automation's live panel sits in **Control's side panel, under
  Automation** (`recipes/Automation.svelte` expands the automation into
  `recipes/SchedulePanel.svelte`): the clock, Undo, the Up next card with Start now and +5 min,
  what is Now with End, and the run of show with each item's status. The items themselves are
  edited on **Sources** (the schedule source, `sources/schedule/ScheduleEditor.svelte`). So the
  Rundown mockup is Control with Layers collapsed and the Automation section open, and Control
  marked in the sidebar.
- **Automation** reads the same everywhere: the switch is named for what it controls
  ("Automation", on = running), and the status says "Automation on" (green, healthy). Switched off,
  both say "Automation off" in the warning style. (The app's switch today is labeled "Automation
  off" and is off while automation runs, a double negative this replaces.)

## Direction A · Graphite

**Rationale.** An evolution of today's app, made calmer and more consistent. Kinetra already
reads as a professional tool. A keeps its density, its type and its layout, and tightens the
rules: one filled button, one accent use, status in one place, quieter chrome. An operator who
knows today's app recognizes every panel. It's also the cheaper path to build: mostly token and
CSS changes.

- **Layout:** icon rail on the left (as today, with Control second), panels flush with 1 px
  dividers, a bottom status bar. Control (Studio mode) has a screen picker above Preview / transition column / Program,
  the selected layer's fields below, and layers, sources and cues on the right; outside Studio
  mode the screens column comes back on the left, as today.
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

- **Layout:** a labeled sidebar (icon and name) with the status card at its foot, folded to icons
  below 1600 px wide so Control's monitors keep their size;
  every panel is a card with a 10 px gap on the canvas. Control puts the screens in a tab strip at
  the top (replacing the screens column), gives Preview / Program the full width, shows cues as a
  grid of buttons and the bound source's rows below, and the layers with the selected layer's
  fields on the right.
- **Fonts:** Instrument Sans 400 / 500 / 600 / 700 (UI) and IBM Plex Mono 400 / 500 (technical
  values). Both SIL OFL 1.1, bundled as woff2 like today's fonts. (Instrument Sans would replace
  IBM Plex Sans in the UI only; template fonts don't change.)
- **Type scale:** 12 (labels, sentence case) · 12.5 · 14 (body) · 16 · 20 · 26 (page titles) px.
- **Spacing:** 4 · 8 · 12 · 16 · 20 · 28 · 40 px. Rows 36 px, controls 32 px (small 26 px), top bar
  52 px, sidebar 208 px (72 px folded), card gap 10 px.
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
| 12 px muted text on panel | 8.92 | 8.34 | 4.5 |
| 12 px muted text on raised | 7.52 | 6.99 | 4.5 |
| 12 px muted text on canvas | 9.42 | 7.05 | 4.5 |
| Secondary text in layer and cue rows (surface 2) | 8.37 | 7.71 | 4.5 |
| Link / focus text (brand text) on panel | 8.59 | 5.11 | 4.5 |
| TAKE label and its Ctrl+Enter hint on brand fill | 5.85 | 5.85 | 4.5 |
| TAKE fill against its panel | 5.55 | 3.20 | 3 |
| On-air chip text on program fill | 5.72 | 4.85 | 4.5 |
| On-air chip fill against the top bar | 5.23 | 4.85 | 3 |
| Outlined PANIC text, Shift+Esc hint and border on panel | 5.86 | 5.62 | 4.5 |
| Filled PANIC label and hint (on air) on danger fill | 6.41 | 5.62 | 4.5 |
| Preview tally against panel | 8.98 | 4.80 | 3 |
| Warning text on panel | 9.98 | 5.10 | 4.5 |
| Input border (field line) against panel | 3.57 | 3.37 | 3 |
| T-bar track border against panel | 3.57 | 3.37 | 3 |
| T-bar fill against its track (dark: brand, light: brand text) | 4.68 | 4.27 | 3 |
| T-bar handle against its track | 12.64 | 15.01 | 3 |
| T-bar % on panel | 15.00 | 17.92 | 4.5 |
| Tooltip text (panel color on body-text fill) | 15.00 | 17.92 | 4.5 |
| Transition control and popover borders against panel | 3.57 | 3.37 | 3 |

#### B · Air

| Pair | Dark | Light | Needs |
|---|---|---|---|
| Body text on panel | 15.58 | 18.57 | 4.5 |
| Body text on canvas | 17.07 | 15.74 | 4.5 |
| 12 px muted text on panel | 9.27 | 8.05 | 4.5 |
| 12 px muted text on raised | 7.69 | 6.89 | 4.5 |
| 12 px muted text on canvas | 10.16 | 6.83 | 4.5 |
| Secondary text in layer and cue rows (surface 2) | 8.60 | 7.42 | 4.5 |
| Link / focus text (brand text) on panel | 9.28 | 5.11 | 4.5 |
| TAKE label and its Ctrl+Enter hint on brand fill | 5.85 | 5.85 | 4.5 |
| TAKE fill against its panel | 5.48 | 3.20 | 3 |
| On-air chip text on program fill | 5.94 | 5.04 | 4.5 |
| On-air chip fill against the top bar | 5.36 | 5.04 | 3 |
| Outlined PANIC text, Shift+Esc hint and border on panel | 6.20 | 5.85 | 4.5 |
| Filled PANIC label and hint (on air) on danger fill | 6.87 | 5.85 | 4.5 |
| Preview tally against panel | 9.18 | 4.98 | 3 |
| Warning text on panel | 10.27 | 5.34 | 4.5 |
| Input border (field line) against panel | 3.56 | 3.15 | 3 |
| T-bar track border against panel | 3.56 | 3.15 | 3 |
| T-bar fill against its track (dark: brand, light: brand text) | 4.55 | 4.37 | 3 |
| T-bar handle against its track | 12.92 | 15.88 | 3 |
| T-bar % on panel | 15.58 | 18.57 | 4.5 |
| Tooltip text (panel color on body-text fill) | 15.58 | 18.57 | 4.5 |
| Transition control and popover borders against panel | 3.56 | 3.15 | 3 |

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

**The T-bar and the transition column add nothing to `/control`.** Both already exist in the app
(`TBar.svelte`, `StudioStage.svelte`, in Control's lazy Studio chunk); the redesign is CSS. Moving
the transition type and duration into a popover adds a toggle and the popover's markup to that
lazy chunk (about 0.1 to 0.2 KB, less if the app's existing menu component is reused), not to
`/control`'s static size. One-line layer rows and the outlined keys are less markup, not more.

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
