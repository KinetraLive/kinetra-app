# Changelog

Release notes for Kinetra, newest first, shown in the update dialog and Preferences › About. See
docs/RELEASING.md.

- "Unreleased" is the next canary's notes: only what's new since the canary that is out. Write it
  before each canary; after it ships, move its items into "Next stable release" and leave
  "Unreleased" empty. (A canary run without new notes stops before building.)
- "Next stable release" collects everything since the last stable release. A stable release
  vX.Y.Z renames it to "X.Y.Z" (rewritten for it) and starts a new empty one.

How to write them (short and clean; the app shows them as written):

- Group items under `### New`, `### Changed` and `### Fixed`, in that order. Leave out empty groups.
- `### Major` is optional and always first: the one or two biggest things, only the news itself.
  Requests ("tell us how it went") and requirements (permissions, versions) go under New.
- One `- ` line per item, at most about 15 words. Say what the user gets, not how it works.
- No edge cases or explanations. Only when something could break for the user, one short line.
- A renamed thing: the new name in **bold**, the old name once ("PANIC is now **Clear all**").
- Keyboard shortcuts only when they're new or changed.
- Nothing internal: no PR numbers, refactors, tests or dependency updates.
- `**bold**` is the only formatting, and web addresses (https://…, kinetra.live) become links in
  the update dialog. No other Markdown.
- A stable release shows only the highlights: about 15–20 lines in all across New, Changed and
  Fixed, picked for what users notice most, then one plain line (no `- `): "Full changelog:
  kinetra.live/changelog". Below that, a line `<!-- full list -->` and the full list, again in
  New, Changed and Fixed. The release script puts only what is above the marker into the update
  dialog; the full list stays here. The dialog's 4,000-character cap (`MAX_NOTES`) stays.

## Unreleased

### Major
- **DeckLink output (experimental; Windows, and Macs with Apple silicon and macOS 14+):** play any screen out over SDI or HDMI, with fill and key.
- **NDI® output on Mac (Beta, Apple silicon, macOS 14+):** send any screen as an NDI® source.

### New
- New, cleaner look: quieter screens, tighter corners, and the main action on each page in Kinetra blue.
- Help hints behind a small ? next to headings and settings. Turn them on or off under Preferences › General › Show hints.
- Sidebar status card showing server, outputs and automation at a glance.
- Redesigned Control: pick a screen in the toolbar, with cues and data rows right under Program.
- Cues in Control take only the room they need; drag to resize them, or collapse them.
- Edit, duplicate or delete a cue right in Control: the pencil on its row, or right-click.
- Dashboard greets you and shows a pre-show check: server, screens, outputs, data and controllers.
- Larger screen cards on the Dashboard, with what's on air, connected browser sources and Clear.
- Getting started checklist on the Dashboard until your first graphic is on air.
- News from kinetra.live on the Dashboard. Turn it off under Preferences › General › Show news on Dashboard.
- Control API: an as-run log of every graphic on and off air, for recording tools.
- Control API: render graphics as they aired, frame by frame, for editing tools (Windows; Mac in beta).
- New template: click a style name on a card to pick that style before you create.
- Fold the sidebar to icons at any window size (Ctrl+B); names show on hover.
- Fold away the Dashboard's right column for more room.
- Hold Esc for 5 seconds to turn off an output covering Kinetra.
- Have a DeckLink card? Please test it and tell us how it went at feedback.kinetra.live.
- NDI® on Mac hasn't been tested on a real Mac yet. If you have one, please try it and tell us how it went.
- NDI® on Mac needs Screen Recording permission, and macOS asks again after each update.
- DeckLink and NDI® outputs carry video only, no sound.

### Changed
- PANIC is now **Clear all** (Shift+Esc still works). The soft clear is now **Clear every screen**.
- The switch next to Clear screen is now **Automation**. Your setting is kept.
- Control moved under Dashboard. Shortcuts: Ctrl+2 Control, Ctrl+3 Templates, Ctrl+4 Sources, Ctrl+5 Screens, Ctrl+6 Flows, Ctrl+7 Polls.
- Grid view: every screen now has its own Preview and TAKE in Studio mode.
- Motion panel: smoother previews, an eye to hide parts, and Space and M work anywhere in the template editor while it's open.
- Kinetra Free runs 1 output at a time; Pro runs up to 8.

### Fixed
- Menus in Control, the flow editor and the data source settings no longer get cut off at the edge.
- NDI and DeckLink outputs send correct colors on wide-gamut monitors.
- A page that fails to load shows Reload page instead of an empty window.
- An output on Kinetra's own display no longer starts by itself and hides the app.

## Next stable release

### New
- Pop out any page, or part of Control, into its own window, and save your desk as a view.
- Motion timeline: give each part of a template an entrance, an exit and a loop; keyframes in Advanced mode.
- Studio mode: Play in and Play out in Preview, and Update on air for one graphic.
- An update dialog with what's new in every version since yours, never while you're on air.
- A warning when OBS or vMix runs a browser too old for your graphics.
- Pro trial for new accounts, with reminders and the days left in Preferences › License.
- Templates made with AI during the trial need Pro to edit, and show a trial mark on air.
- Images from the web show on air, downloaded once and kept with the project.
- Template cards show each look; point at one to see it play.
- Remote control (Pro and Team): run your show from a phone, tablet or another computer, with collaborators.
- Cloud backup (Pro and Team): versions of your projects you can restore, paused while you're on air.
- NDI® output on Windows, with transparency and tally.
- NDI® is a registered trademark of Vizrt NDI AB.
- Control Kinetra from Bitfocus Companion and Stream Deck with the new Control API.
- Live polls: viewers vote by QR code or short link, and results update on air.
- Live data (WebSocket) sources in Advanced mode, for live JSON feeds on your network.
- API and Live data sources read JSON that arrives packed in a text field.
- API sources suggest the response's columns after a test.
- Format HTML and CSS in the template editor (Alt+Shift+F).
- Brand colors in Generate template take hex codes, like #E50914.
- Share usage data to help improve Kinetra: off until you say yes, never your content.
- The cue strip marks the next cue.
- Add a license key in Preferences › License.
- Mac: MIDI controllers and display outputs, not yet tested on real hardware.

### Changed
- New look: a clearer typeface, larger text and calmer colors in both themes.
- Studio mode: TAKE is now Ctrl+Enter and CUT Ctrl+Shift+Enter. Space and Enter no longer take.
- Studio mode's transition Play out & in is now **Auto**.
- The toolbar's Clear all button is now **Clear screen**, because it clears the selected screen.
- Screen tiles show selected, Preview and Program as a grey, dashed green or red line.
- Control's toolbar fits smaller windows: less-used options move into a ⋯ menu.
- Calmer, quicker page switching: no sliding, no jumps, and previews don't replay on-air graphics.
- The template editor, the layout editor and the Templates page open faster.
- Row numbers in flows now count from 1. Check flows that go to a fixed row.
- A flow with changes you haven't deployed says it still runs the old version.
- AI templates come with tidy HTML and CSS, and new layers start empty.
- The template gallery shows realistic sample text; empty fields show what belongs there.
- New template fits any screen; double-click a look to create it.
- Your license is kept with Kinetra's settings, so it stays even when Credential Manager won't store it.
- Your plan shows by its name, and a backup computer is offered only when your plan has one.
- Displays stay awake while an output shows.
- Auto-out can be up to 600 seconds.
- Help › Documentation opens docs.kinetra.live.
- Better on Mac: time zone, Pro activation, your Mac's name, the Keychain and edits made in other programs.
- The installer and app show Rørvik Medieteknikk as the publisher.
- The app icon matches the logo.
- Kinetra now needs Windows 10 or later, or macOS 11 or later.

### Fixed
- Kinetra no longer closes when a data source sends a broken reply.
- Restoring a backup, from the cloud or the project's own backups, is more robust.
- Copy token (Control API) and Copy QR image (polls) work on Mac.
- Typing a license key by hand works again, with or without dashes.
- The layout editor's Add layer, Bind to source and Link to data table menus no longer get cut off.
- Letting go of a text selection outside a dialog no longer closes it.
- The on-air line no longer shows through dialogs as they open.
- Scrollbars are easier to see in the dark theme.
