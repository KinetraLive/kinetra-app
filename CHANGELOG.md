# Changelog

Release notes for Kinetra, newest first, shown in Help › Check for updates. See docs/RELEASING.md.

- "Unreleased" is the next canary's notes: only what's new since the canary that is out. Write it
  before each canary; after it ships, move its paragraphs into "Next stable release" and leave
  "Unreleased" empty. (A nightly canary without new notes isn't built.)
- "Next stable release" collects everything since the last stable release. A stable release
  vX.Y.Z renames it to "X.Y.Z" (rewritten for it) and starts a new empty one.

Written for Kinetra's users (what they gain, not internal changes) and shown as plain text in the
update panel: one paragraph per line, no Markdown.

## Unreleased

Kinetra has a new look, starting with its type and colors: a clearer typeface, larger text and a calmer palette in both the dark and the light theme. On air is still red and Preview still green.

Kinetra no longer closes when a data source sends a broken reply: the source shows an error and your graphics stay on air.

Restoring a backup, from the cloud or from the project's own backups, is now more robust.

Updated the built-in updater.

When a new version is out, Kinetra tells you in a dialog with what's new in every version since yours. Choose Update now, or stay on your version and hear about it again only when a newer one comes out. It never appears while anything is on air. The notes of the version you run are in Preferences › About.

## Next stable release

You can now help improve Kinetra by sharing usage data, such as which features you use and whether the app ran into problems. It is off until you say yes, and never includes your templates, file names, text on your graphics, name or email. Kinetra asks once, and you can change it anytime in Preferences › Privacy.

Pop out any page into its own window, or just part of Control for one screen: its Program monitor, its layers, its cues or its sources. Put them on another monitor, then save the whole desk as a view (View › Views › Save view…). One click on a view brings every window back to its place, and a view can open by itself when Kinetra starts.

Kinetra's app icon now shows the same mark as its logo.

Animate your templates on a timeline: open Motion in the template editor and pick any part of the graphic in the preview to give it an entrance and an exit. Choose from Fade, Slide, Rise, Pop, Wipe and Spin, drag the bars to time them, stagger list rows, and add a gentle loop while the graphic is on air. Scrub and play it right in the preview. In Advanced mode, open each part into keyframe lanes for position, scale, rotation, opacity and clip: drag keyframes, set exact values in px or %, pick easing per keyframe (including spring and bounce), add markers, and drag the graphic in the preview to set its position at the playhead. Each look keeps its own timeline, and it plays the same in OBS, vMix and Kinetra's outputs.

Kinetra tells you when a browser source runs on a browser too old for its graphics: Control and the dashboard name the screen, so you know to update OBS (version 31 or newer) or pick the newest browser engine in vMix's Web Browser input. Older browsers can show graphics wrong.

Kinetra tells you when an update is out, in a dialog with what's new in every version since yours. Choose Update now, or stay on your version and hear about it again only when a newer one comes out. It never appears while anything is on air. Turn it off in Preferences › About › Check for updates automatically. The notes of the version you run are in Preferences › About.

New accounts start with a Pro trial, and Kinetra tells you when it begins, shortly before it ends, and when it has ended, with a way to upgrade. These messages never appear while anything is on air. Preferences › License shows how many days of the trial are left, and a second computer on the same account says where the trial is in use. AI templates count what is left of the trial, and cloud backup says when the trial's one project or its newest-backup-only history is the limit.

Templates you make with AI during the Pro trial keep working after it ends, with a small trial mark on air. Upgrade to Pro to edit them again and remove the mark.

Switching pages is calmer and quicker. Pages no longer slide in, and nothing jumps while a page fills in. Coming back to a page shows it as you left it straight away. Opening Control no longer replays the animations of graphics already on air in its previews, the auto-advance bar carries on where it was, and the menu bar no longer flickers when you go to or from Control.

The Templates page shows a picture of each template's look on its card. Rest the pointer on a card to see the graphic play in its own fonts.

The template editor, the layout editor and the Templates page open faster, and Kinetra stays responsive while it loads lists of looks, recipes and flow templates.

Copy token for the Control API works on Mac: it showed "Couldn't copy to the clipboard" there, so scripts and Companion couldn't get the token. Copy QR image on a poll works on Mac too.

Studio mode lets you check a graphic before it goes on air. Play in and Play out run its animation in Preview only, so you can see how it enters and leaves without touching Program. When you edit a graphic that is on air, Control says your changes wait in Preview, and Update on air sends just that graphic's fix straight to air (Kinetra asks the first time). The Preview tells you what a take will do ("1 in · 1 updated"), and TAKE stays off until there is something to take.

Taking in Studio mode is now Ctrl+Enter, and Ctrl+Shift+Enter cuts. Space and Enter no longer take, so a stray key press can't put anything on air. The transitions are called Cut, Auto and Crossfade.

In the screen layout editor, the Add layer menu now opens in full on top of everything, instead of being cut off at the edge of the Layers list. The Bind to source menu and the Link to data table panel in the Inspector open in full too, flipping upward when there's no room below.

Brand colors in Generate template take hex codes: type or paste #E50914, E50914 or a short code like #F00, and the swatch follows as you type. A code that isn't a color is marked before you generate.

Images from the web now show on air: put an image link (https://…) in an image or text field, or get it from a data source, and Kinetra downloads it and keeps a copy in the project. The show then runs from that copy, even offline, and the copies nothing uses any more are removed. Only images on the public internet are downloaded, never addresses on this computer or your local network. If an image field's link can't be downloaded, the field says so and Control shows the graphic as not loaded.

API and Live data (WebSocket) sources read JSON that arrives as text: when a feed packs its data into a text field (like a game sending its match as one string), the response tree opens it and you can map the players, teams and scores inside it like any other value.

New template fits on any screen: pick a look and its name is ready to type, with Create always in view, so Enter makes it. Double-click a look to create it straight away. Long rules keep Save in view too, and scrollbars are easier to spot in the dark theme.

Selecting text in a dialog and letting go outside it no longer closes the dialog. Dialogs also cover what's behind them from the moment they open: the red on-air line of a screen no longer shows through New cue or Add automation the first time you open them.

API sources: after a test, each column's field suggests the columns the response has (CSV header names or column numbers, JSON paths from the rows), and you can still type your own. A column the latest test doesn't have gets a clear warning.

Row numbers in flows now count from 1, like everywhere else; a flow that wires a fixed row number will now go to exactly that row (one earlier than before). Step source shows the row it goes to ("Go to row 75"), and an armed flow with changes you haven't deployed now says clearly that it still runs the old version, with Deploy now right there.

On Mac: MIDI controllers and display outputs now work like on Windows. Plug in a controller and map its buttons and faders, or send a screen full screen to a second display or projector. Displays stay awake while an output shows, on Mac and Windows. These are new on Mac and haven't been tested on real hardware yet, so please report anything that doesn't work.

Typing a license key by hand works again: type it with or without "KNTR-", in any case, with spaces or without dashes. Kinetra tidies it when you paste it or leave the field.

AI templates (Pro and Team) come with neatly formatted HTML and CSS, and a new Format HTML and CSS command (Alt+Shift+F) tidies your own code. The editor previews generated templates with realistic example text and numbers, while new layers start empty, so examples never go on air by accident.

WebSocket support, in Advanced mode: a Live data (WebSocket) source connects to a WebSocket feed on this computer or your network and maps its JSON to your graphics' fields. Graphics update live as the data changes, and the "API value changed" flow trigger works with these sources too.

Remote control (Pro and Team): run your show from a phone, tablet or another computer. Turn it on for a project, invite collaborators by their Kinetra account and choose what each person may do, from full operator to editing text or just watching.

Collaborators see a live picture of what's on air (and Preview in Studio mode), take and clear graphics, edit text, run cues, step through data sources, switch looks, start timers and take Preview. Build a button panel in Kinetra for one-tap actions on their screen. Graphics on air are never interrupted: the live picture is the first thing to pause when your computer is busy.

Send screens over NDI® (Windows, every plan): add an NDI® output in Preferences › Outputs and the screen shows up in vMix, OBS and other NDI® tools on your network, with transparency and tally. Setup, frame rates and known limits: docs.kinetra.live/ndi

NDI® is a registered trademark of Vizrt NDI AB.

Cloud backup (Pro and Team): your projects back up to the cloud while you work, and each backup is kept as a version you can go back to. Restore an older version into a new folder or over the project, or get a project onto another computer with In the cloud on the start screen. Backups never get in the way of a show: they pause while anything is on air (or go slowly, if you prefer), and every restored file is checked before it's used.

Control Kinetra from Bitfocus Companion and Stream Deck: the Kinetra module is now in Companion (search for "Kinetra" when you add a connection). Turn on Preferences › Network & API › Control API and copy the token into it. Buttons take and clear graphics, change their text, run cues, step sources and take Preview, and light up red on air and green in Preview. Scripts can use the same API, and a flow can start from an API call, for example to put a score on air from one button.

Signed for Windows: the installer and the app now show Rørvik Medieteknikk as the publisher.

The cue strip in Control marks the next cue: the one after the cue you ran last shows Next.

Live polls: run audience polls from the new Polls page and show them on screen. Viewers vote on their phones with a QR code or a short link, and the results update live on air. The Poll graphic comes in all nine styles, with looks for Live, Starting soon, Voting closed and Results, and the winner marked when voting ends.

Control fits smaller windows: when space runs out, the less-used toolbar options move into a ⋯ menu, so PANIC always stays in reach.

Clearer screen tiles: selected, Preview and Program now show as a simple line around each screen (grey, dashed green, solid red), always next to the on-air dot.

Clear screen: the button in Control's toolbar is now called Clear screen, because it clears the selected screen. Show › Clear all still clears every screen.

Better previews: the template gallery shows realistic sample text, and empty fields in the template editor show what belongs there, like [Name].

Your license, simpler: add a license key in Preferences › License, not only on the welcome screen. Your plan shows by its name, like Kinetra Team, and a backup computer is only offered when your plan includes one.

Your license now stays put: Kinetra keeps it with its own settings, so it works even when Windows Credential Manager won't store it, and your existing license moves over by itself. If Kinetra can't save it, Preferences › License says why. Check now shows the result, and adding a license key tells you whether this computer switched to it.

Help › Documentation now opens docs.kinetra.live.

Auto-out can be set up to 600 seconds.

Better on Mac: schedules and time-of-day automation follow your Mac's time zone, Pro can be activated on a Mac, Kinetra shows your Mac's name in your account, and secret API keys say they're kept in the macOS Keychain. Templates, screens and sources you edit in another program now update in Kinetra on a Mac too. MIDI controllers and display outputs work on Mac too.

Kinetra now needs Windows 10 or later, or macOS 11 or later.
