# UI direction

Status: direction agreed 2026-12-07 (decisions in section 7); the first three PRs are in section 6.

Goal: Kinetra should feel like a broadcast tool (vMix, Bitfocus Companion, grandMA, Ross
DashBoard), not a SaaS dashboard. The operator should see at a glance what is on air, what is
ready and what needs attention, and find the one action that matters on each page.

Source material: fresh harness screenshots (`pnpm shots:ui`, 1440×900, dark theme, 2026-12-07;
`review/kinetra-m7/`), Studio mode from `review/route-switch/` (2026-11-14), and a count of the
style values in `src/**/*.svelte` and `src/**/*.css` (225 files with styles, 18,605 style lines).
The light theme was not reviewed separately.

## 1. What works today

Keep these. The direction builds on them rather than replacing them.

- **Neutral greys and a clear surface scale.** `--bg` < `--surface-1/2/3` with 1 px lines, no
  shadows or gradients.
- **Tally rules.** Red means Program, green means Preview, and every tally has text next to it.
- **Disciplined tokens** (section 3): font sizes, radii and spacing almost all go through tokens.
- **Dense, row-based views where they exist.** The Sources sheet, the Flows list and Control's
  layer rows are close to the target density.
- **A PANIC that is always on the first toolbar line** and a toolbar that never wraps.

## 2. Findings by page

### Shell (every page)

- **Header pills.** On the right of the top bar sit "3 connected" (remote control), "Last backup
  Oct 15, 2:02 PM" (cloud), and a green dot with the LAN URL, its copy button, Pop out and the
  theme toggle. At 1024 px these take a third of the bar (`dark-94-control-1024`). They are status
  information shaped like buttons.
- **No on-air state outside Control.** On Templates, Sources or Flows nothing tells the operator
  that two layers are on air. That is the most important fact in the app while a show runs.
- **Control is the last sidebar item** (Ctrl+7), after Dashboard, Templates, Sources, Screens,
  Flows and Polls. In a show, Control is the page that matters most.
- **Green means two things.** On Dashboard and Screens, every screen that isn't on air has a green
  dot labeled "Ready" (the server is running). In Studio mode, green means Preview. Five green dots
  on the Dashboard say nothing an operator acts on.

### Dashboard (`dark-1-dashboard-empty`, `dark-2-dashboard-screens`)

- **The server status is shown twice.** The top bar shows the server URL, and the Output server
  panel shows Status, Local, LAN and Port again, taking a full column (320 px).
- **"Recent templates: No templates yet" is shown in a project that has 4 screens.** An empty panel
  with a link.
- **The screen cards are the same cards as on the Screens page**, with a mono URL on each, at
  ~320 × 250 px per screen. Below the cards, about half the main column is empty.
- **The empty project** has two large "Create your first …" cards with icon-in-a-box and arrow
  circles. That's fine as a first-run page, but it's the only thing on a 1440 px page.

### Templates (`dark-10-templates-list`)

- **Two creation actions in different styles.** A small outlined "Generate template" sits in the
  middle of the header, and a primary "New template" sits at the right.
- **Large cards** (~300 × 240 px, 3 per row next to a 370 px preview pane). Each repeats
  "From <preset>" and "N fields · N variables · N variants". Nine templates fill the screen. A
  project with 30 templates scrolls a lot.
- **The preview pane repeats the selected card's thumbnail** at a larger size, then shows uppercase
  "PREVIEW" and "FIELDS" labels and five buttons: Open editor (primary, full width), Duplicate,
  Rename, Delete.

### Screens (`dark-17-screens-list`)

- **The same card grid as the Dashboard.** Each card has a full mono URL and its own copy icon,
  then four icon buttons (pop out, duplicate, edit, delete) that look the same at rest.
- **The URL is the noisiest text on the card** (mono, full width), while the name is short.

### Sources (`dark-25-sources`)

- Close to the target: list + sheet, rows of 32 px.
- The column headers show the label and, below it, the key in mono (`name`, `title`). That's a
  developer detail on an operator page; Simple mode could hide it.
- Toolbar buttons mix outlined (Add row, Add column) and plain (Paste) with no clear reason.

### Flows (`dark-50-flows-list`, `dark-56-flows-empty`)

- **Rows are good, but each has three icon buttons** (edit, duplicate, delete) at full strength.
- **Warnings look like errors.** "⚠ 1 warning" and "● Not deployed: runs the old version" are amber
  and orange text with icons, in the same color as "Port 7770 is in use" (a real problem). A step
  aimed at a deleted layer reads "take a missing layer" and the step is skipped. That is worth a
  quiet note and a Fix link, not an alarm.
- **Uppercase group labels** ("PROJECT 7", "MAIN STAGE · RECIPE 2") with a mid-dot.
- **The empty page offers three buttons** (Create your first flow, Start from a template, Add
  recipe) under an icon-in-a-box. Two of them also exist in the header once flows exist.

### Polls (`dark-110-polls-open`)

- **"New poll" twice when empty:** in the header and in the empty state (`polls/+page.svelte:56`
  and `:80`).
- **Many button styles on one page:** "Close poll" (primary), "Copy link" and "Copy QR image" (small
  outlined), "Add to screen" (small primary), "Use in a source", "Duplicate" and "Reset votes"
  (outlined), "Delete" (danger). Four sizes and three styles.
- **The Edit card stacks uppercase labels** EDIT, QUESTION and ANSWERS. The action card on the right
  has two rows of buttons and ~250 px of empty space under them.

### Control (`dark-22-control-grid`, `dark-27-control-automation`, `dark-94-control-1024`, Studio)

- **PANIC is the loudest element at all times:** a filled red button with a mono key, even when
  nothing is on air. TAKE is a small (24 px) cyan button per layer row, the same size as Clear.
- **Primary-white buttons compete.** "Clear screen" (toolbar), "Run" on every cue and "Auto" on the
  source strip are all filled light buttons. In a dark UI they are brighter than TAKE.
- **"Take" shows the same on an on-air layer as on an off-air one**, so the row doesn't say what
  pressing it will do.
- **Duplicated actions in the right panel:**
  - Cues: "Show all cues" and "New cue" in the header, and again inside the empty block "No cues
    for this screen" (`CuesStrip.svelte:49-50` and `:64-65`).
  - Automation: "Add automation…" in the header and again in the empty block "Nothing runs on its
    own here" (`Automation.svelte:316` and `:349`).
- **The toolbar mixes modes, settings and actions on one line:**
  - view: Grid / Single, Columns, Screens;
  - mode: Studio mode, Live edit On take / Immediate, and a hint sentence;
  - actions: Clear screen with its menu, Automation off, PANIC.
- **Four uppercase section labels** (LAYERS, SOURCES, CUES, AUTOMATION) plus uppercase VARIANT,
  OPACITY and HOTKEY inside a layer. Field labels inside the same panel are sentence case.
- **Studio mode** (`studio-control-2`): Preview and Program are ~390 px wide, centered vertically in
  a 1000 px column, with about 260 px empty above and below. TAKE is cyan and ~120 × 48 px.
  "Program changed since cue" is orange text in the layer list.

### Preferences (`dark-5-preferences-*`)

- **12 sections for about 16 groups.** General has two settings; Network & API holds Server, OSC,
  remote control and the Control API in one long scroll.
- **Each pane repeats its nav name as an uppercase heading** (GENERAL, SERVER).
- OSC addresses are shown as a table of mono paths. That's right for that pane, which is technical
  by nature.

### Across pages

- **Identical page shells.** Dashboard, Templates and Screens are all a title, a primary button and
  a grid of cards. Sources and Polls are list + detail. Nothing tells the operator "this page is
  for building" or "this page is for running the show".
- **Icon-in-a-box empty states** (`EmptyState.svelte`: a 40 px box with a border around a 20 px
  icon) on Flows, Polls and Control.
- **Monospace everywhere:** 235 uses in 115 files. Most are correct (URLs, ports, hotkeys,
  resolutions), but URLs and paths sit in the main reading line of cards and headers.

## 3. Design tokens: what is used

Counted from the style blocks and `style=` attributes of every `.svelte` and `.css` file under
`src/`. `app.css` defines the tokens.

| Kind | Tokens | Values in use | Inconsistencies |
|---|---|---|---|
| Colors | 33 per theme (+ 3 tally, 3 checker) | 104 tokens referenced; raw colors outside `app.css`: 9, all in `PanelEditor.svelte` (the button panel's color choices, which is data) | `--accent` (87) + `--accent-text` (75) + `--accent-soft` (20) = 182 uses: the accent marks selection, links, toggles, TAKE, "Open" poll status, vote bars and "Changes on next take" at the same strength. `--danger` 111 uses, `--warning` 78. |
| Font sizes | 7 (`--fs-label` 11, `--fs-xs` 11, `--fs-sm` 12, `--fs-md` 13, `--fs-lg` 15, `--fs-xl` 18, `--fs-title` 22) | 12 | `--fs-label` and `--fs-xs` are both 11 px. Raw: `10px` ×3, `28px` ×2, `40px` ×1, `0.95em` ×1. 437 of 528 declarations are 11 or 12 px: the hierarchy lives in weight and color, not size. |
| Font weights | none | 3 (400 ×12, 500 ×55, 600 ×109) | Fine. |
| Radii | 3 (`--r-control` 6, `--r-panel` 10, `--r-full`) | 20 | Raw `1px`, `2px`, `3px`, `4px` in 13 files, `50%` ×7, `999px` ×1 (= `--r-full`), and several `calc()` forms. |
| Spacing | 8 (`--s-1` 4 … `--s-8` 48) | tokens almost everywhere | Raw literals: `2px` ×81 in 58 files (a half step with no token), then `3px` ×7, `14px` ×5, `-5px` ×4, `18px`, `13px` and `6px`. |
| Letter spacing | 1 (`--tracking-label`) | 6 | `0.08em` ×3, `0.04em` ×2, `0.01em`, `-0.005em`. |
| Uppercase | `.section-label` | 60 files use `.section-label`, 7 more rules set `uppercase` themselves | Uppercase is the default heading style for every panel and group. |
| Monospace | `.mono`, `--font-mono` | 235 uses in 115 files | Mostly correct values, but often in the primary reading line (see section 2). |

In short, the token system is sound. The problems are what the tokens are used for:
- accent, warning and danger carry too many meanings;
- 11 and 12 px carry almost all text;
- uppercase labels are the default heading.

The stray values are few and easy to clean up.

## 4. Direction

### 4.1 Color is for status

- **Four meanings, one color each:**
  - **On air:** red, `--tally-program`;
  - **Preview / cued:** green, `--tally-preview`; only in Studio mode and Preview contexts;
  - **Needs attention:** amber, `--warning`;
  - **Brand / selection:** one accent, cyan.
- **Destructive actions keep `--danger`**, but only on the action itself, never as a status.
- **"Ready" is not a color.** A screen that is reachable but not on air shows no dot, or a neutral
  grey one. Green appears only where Preview exists.
- **Warnings come in two levels:**
  - **Affects output now** (server stopped, port in use, output disconnected, a cue that will fail):
    amber, with an icon, in the status bar or at the top of the page.
  - **Will be skipped** (a deleted layer in a flow step, an unused field, not deployed): neutral
    text with the item's name struck through or marked "(removed)", plus a Fix link. No icon, no
    amber.
- **The cyan accent is TAKE's color** (as `CLAUDE.md` says: "`accent` is TAKE only"). For TAKE to
  stand out, the other 180-odd uses move to neutral or status colors:

  | Today in cyan | Proposed |
  |---|---|
  | Links ("Manage in Flows →", "Browse styles…", "Server preferences", "Create a template") | `--text` with an underline on hover; in running text always underlined |
  | Toggles and switches when on | `--primary` (light on dark, dark on light) track, `--bg` thumb |
  | Selected list items and cards (1 px accent border) | `--selected-line` (neutral, already used by screen tiles) on `--selected-bg` |
  | Segmented controls' active option, pressed buttons | `--surface-3` fill + `--text`, as the Grid / Single switch already does |
  | Active nav item (accent text + dot) | `--text` semibold + the dot in `--text` |
  | Statuses: "Open" (poll), "Running" (cue), "Changes on next take", "Changes in preview" | Text weight and a neutral dot. A running cue is a live state: `--text` semibold with the word "Running". |
  | Vote bars, progress bars | `--text-muted`; the leading answer in `--text` |
  | "Next" badge (cue strip), the remote chip's states | Neutral badge (`--surface-3`, `--text`) |
  | Keyboard focus ring | **Stays cyan** (`--focus`): it must be visible everywhere, and only one element has focus at a time |

  After this, cyan on screen means "press this to take" (or "this has keyboard focus").

### 4.2 Hierarchy on Control

- **TAKE is the strongest element while something is ready to go.** It stays cyan (owner
  2026-12-07), filled, with `--accent-ink` text.
  - Studio mode: one large, high-contrast TAKE (at least 160 × 64 px, cyan fill, 18 px semibold
    `--accent-ink` text), next to Program. CUT and the transition sit under it, smaller and
    neutral.
  - Per layer (outside Studio): TAKE becomes a 32 px row-height button. On an on-air layer it reads
    "Update" when changes are staged and is quiet otherwise. Clear stays a secondary button.
- **Superseded (owner 2026-12-08): PANIC is now "Clear all", the last item of the Clear screen
  menu** (destructive, with its Shift+Esc hint); there is no PANIC button in the toolbar. Shift+Esc
  and what it does are unchanged. The proposal below is kept for the record.
- **PANIC is always visible, but only loud when it matters:**
  - **Nothing on air:** an outlined red button (red text, 1 px red border, no fill), same place and
    size.
  - **Something on air:** solid red fill.

  The switch is a style change only: no layout shift, and the key hint stays.
- **One filled button per area.** Run (cues), Auto (sources) and Clear screen become secondary
  (outlined or ghost). The filled style is for TAKE and the page's primary action.
- **Studio mode uses the full height.** Preview and Program sit at the top at the largest size that
  fits, with TAKE between them; nothing is centered vertically.
- **The toolbar groups by kind.** View (Grid / Single, Columns, Screens), then mode (Studio, Live
  edit), then actions (Clear screen, Automation off, PANIC). The hint sentence moves into the mode
  control's tooltip.

### 4.3 A bottom status bar

A 28 px bar along the bottom of the main window, on every app page, replaces the header pills and
the Dashboard's server panel. Left to right:

| Slot | Shows | States |
|---|---|---|
| On air | `ON AIR · 2 layers on 1 screen` | **Red** fill while anything is on air in Program. Otherwise neutral text: `Nothing on air`. Includes display / NDI outputs showing. Click: go to Control. |
| Output server | `127.0.0.1:7770` / `LAN 192.168.1.42:7770` | Neutral while running. Amber "Port 7770 is in use" or "Server stopped". Click: copy URL; menu: Preferences › Server. |
| Outputs | `2 outputs` | Only when outputs are configured. Amber when one is disconnected or crashed. |
| Cloud backup | `Backed up 2:02 PM` | Neutral; amber on a problem; progress while backing up. Click: the existing cloud panel. |
| Remote | `3 connected` | Only while remote control is on. Click: the existing remote panel. |
| Automation | `Automation off` | Only while it is off **and** the project has at least one automation or flow (an installed recipe, a rule or a cue flow): then amber, because the show relies on it. Hidden otherwise, also while off. |
| Renderers | `1 browser out of date` | Only while the list isn't empty (`OutdatedBrowsers`). |

- **The top bar keeps** the logo, project switcher, Pop out and the theme toggle, so it calms down
  at once.
- **The status bar has no animation at rest.** It reads stores that already exist (the live mirror,
  server status, cloud view, remote view) and adds no polling.
- **Budget:** the bar lives in the shell, which every app route loads. Its small parts can be eager
  (~1 KB gz). Panels stay lazy, as today. **It waits for a trim pass first** (owner 2026-12-07).

### 4.4 Density and views

- **List or table where cards waste space:**
  - **Templates:** a list view (thumbnail 64 × 36, name, preset, fields, last changed) next to the
    grid, with the choice remembered per project. The preview pane stays.
  - **Screens:** a list view (status, name, size, layers, URL as a copy button, actions on hover).
  - **Dashboard:** the screens as a compact table with live thumbnails only for screens on air.
- **Row actions appear on hover and focus.** Edit, duplicate and delete show on hover / focus,
  with the overflow menu always available. Delete moves into the menu.
- **URLs and paths leave the reading line.** Cards show the name and size; the URL is a copy button
  with the URL in its tooltip. The project path becomes a "Show in folder" action.

### 4.5 Type and labels

- **Section labels become sentence case:** 12 px semibold in `--text-muted` instead of 11 px
  uppercase with tracking. That's one change in `app.css` `.section-label`, which 60 files share.
- **Pane headings that repeat the nav name go** (Preferences: "GENERAL" under "General").
- **Size carries hierarchy again:** page title 18 px, panel title 15 px, body 13 px, secondary
  12 px. 11 px is for captions and badges only.
- **Monospace only for values the operator copies or compares:** URLs, ports, hotkeys,
  resolutions, timecode. A screen's URL on a card becomes a copy button (see 4.4).

### 4.6 One primary action per page

| Page | Primary | Everything else |
|---|---|---|
| Dashboard | None: the page shows status | New screen, New template in an "Add" menu |
| Templates | New template | Generate template becomes an item of a split button next to it |
| Screens | New screen | Nothing else |
| Sources | New source | Duplicate, Delete in the source's menu |
| Flows | New flow | Add recipe and Start from a template in its menu |
| Polls | New poll (hidden while the empty state shows it) | Close poll is the detail's primary |
| Control | TAKE | Clear screen secondary; Clear all (was PANIC) in its menu |

### 4.7 Empty states that do something

- **No icon-in-a-box.** One sentence that says what the page is for, one primary action, and when
  possible a real example (a sample row, the template gallery's first three looks, a cue already
  filled in).
- **Never the same action in the header and the empty state.** When the empty state shows, the
  header button hides.

## 5. Changes ranked by impact and effort

Impact: how much the change moves the app toward a broadcast tool, for an operator during a show.
Effort: S ≤ 1 day, M 2–4 days, L a week or more.

| # | Change | Impact | Effort | Notes |
|---|---|---|---|---|
| 1 | On-air indicator, everywhere (status bar slot, or a top-bar chip first) | High | S | Reads the live mirror; no backend change. |
| 2 | PANIC outlined until something is on air; solid while it is | High | S | Done (#28); superseded 2026-12-08: Clear all moved into the Clear screen menu. |
| 3 | Remove duplicated actions (Polls, Cues, Automation, Flows empty) | Medium | S | Markup only. |
| 4 | Bottom status bar; header pills and Dashboard server panel removed | High | M | Decided: yes. Waits for a trim pass of the shell first. |
| 5 | Control hierarchy: TAKE rows, one filled button per area, toolbar groups | High | M | `/control` is at +26.50 / 29 KB (91 %). Step 1 (PR 2) may use the remaining headroom (owner 2026-12-07). |
| 6 | Studio mode layout: full height, large high-contrast cyan TAKE | High | M | Studio chunk is lazy. |
| 7 | Section labels in sentence case | Medium | S | One rule in `app.css` + screenshot baselines. |
| 8 | Two warning levels (affects output vs will be skipped) | Medium | S–M | Flows list, Control's automation strip, the flow editor. |
| 9 | "Ready" loses the green dot | Medium | S | Dashboard and Screens cards. |
| 10 | List views for Templates and Screens; hover row actions | Medium | M | Per-project view choice in `ui-state.json`. |
| 11 | Dashboard rebuilt as a status page (screens table, no server panel) | Medium | M | After #4. |
| 12 | Sidebar: Control directly under Dashboard | Medium | S | Decided: Control becomes Ctrl+2, Templates … Polls move down one (Ctrl+3 … Ctrl+7). The PR notes the shortcut change in the Unreleased CHANGELOG. |
| 13 | Empty states without icon boxes, with examples | Low–Medium | S per page | |
| 14 | Token cleanup: merge `--fs-label` into `--fs-xs`, a `--s-half` 2 px token, raw radii to tokens | Low | S | `tokens.test.ts` can enforce it afterwards. |
| 15 | Preferences: fewer sections, no repeated headings | Low | M | |
| 16 | Cyan only for TAKE (and focus): links, toggles, selection and statuses neutral (4.1) | High | M | Many components, few tokens; `tokens.test.ts` can then check where the accent is used. |
| 17 | Templates: Generate template in a split button with New template; Flows: Add recipe in New flow's menu | Low–Medium | S | One primary action per page (4.6). |

## 6. Three small first PRs

Every PR in this direction includes before / after screenshots in **both dark and light** themes,
and notes the WCAG AA contrast of any color it changes, in both themes (text ≥ 4.5:1, or ≥ 3:1
for 18 px+ / 14 px+ bold text and for UI component outlines).

1. **Remove duplicated actions.**
   - Polls: the header's "New poll" hides while the empty state shows it.
   - Control's cue strip: the empty block "No cues for this screen" no longer repeats the header's
     "New cue" / "Show all cues".
   - Control's Automation strip: the empty block no longer repeats the header's "Add automation…".
   - Flows: the empty page has one primary action ("Create your first flow"); the header shows no
     second "New flow" while it's empty (already true today) and the other two choices stay
     secondary.

   Markup only, no new state.
2. **Control hierarchy, step 1.**
   - PANIC outlined (red text, 1 px red border) until anything is on air in Program, solid red while
     it is; same size and place, the key hint stays.
   - Run (cues), Auto (sources) and Clear screen become secondary, so only TAKE is filled in the
     panel and toolbar.

   Contrast to check: the outlined PANIC's text and border on the toolbar in both themes.
3. **An on-air chip in the top bar.**
   - First in the top bar's right-hand group: a red "ON AIR · N layers" while any layer is on air in
     Program, neutral "Nothing on air" otherwise. Clicking it opens Control. Outputs showing get
     their own status-bar slot.
   - The first slot of the status bar (#4): the bar takes it over later, together with the server,
     cloud and remote chips, and the Dashboard's server panel goes then.

   Contrast to check: the chip's text on its red fill and the neutral state, plus 12 px
   `--text-muted` on the top bar, in both themes.

After these three: Control in the sidebar (#12), cyan only for TAKE (#16), then the status bar (#4)
after a trim pass, and the rest of the Control hierarchy (#5–#6).

## 7. Decisions (owner, 2026-12-07)

- **Bottom status bar:** yes. It waits for a trim pass of the shell first.
- **Sidebar:** Control moves directly under Dashboard, and the Ctrl+N shortcuts follow the new
  order (Dashboard Ctrl+1, Control Ctrl+2, Templates Ctrl+3, Sources Ctrl+4, Screens Ctrl+5, Flows
  Ctrl+6, Polls Ctrl+7). The change is noted in the Unreleased CHANGELOG.
- **TAKE stays cyan**, per `CLAUDE.md`: filled, large and high-contrast. Other uses of the cyan
  accent (links, toggles, selection, statuses) move to neutral or status colors (4.1), so TAKE
  stands out.
- **Budget:** PR 2 may use the remaining `/control` headroom. The status bar waits for a trim pass.
- **Automation off** in the status bar is amber only when the project has at least one automation
  or flow, and hidden otherwise.
- **Every PR** includes dark and light screenshots and the WCAG AA contrast results for what it
  changes.
