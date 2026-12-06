# Usage data (telemetry)

Kinetra can share usage data with us, Rørvik Medieteknikk, to help improve the app. It is
**off until you say yes**, and you can turn it off at any time in Preferences › Privacy.

## What is sent

Only the events below, with only the details listed. The app sends them to our server
(api.kinetra.live). The server checks every event against the same list, drops anything else,
and passes the rest to PostHog, our analytics service in the EU (Frankfurt). The app never
talks to PostHog, so PostHog doesn't see your IP address.

| Event | When | Details |
| --- | --- | --- |
| app_installed | right after you turn sharing on | none |
| app_started | each start | how long the app took to be ready |
| first_graphic_created | the first graphic you make | what kind (lower third, ticker, full screen, bug, scoreboard, countdown, other) and how it was made (preset, AI, blank, duplicate) |
| first_output_live | the first time an output shows graphics | the output type (NDI, browser source, window) |
| feature_used | when you use a feature, counted per session | which feature (AI generate, AI tweak, cloud backup, cloud restore, polls, remote control, data source, timers, variants, button panel, preview) and how many times |
| app_error | when something goes wrong | the kind of problem (crash, panic, output failed, update, license) and whether the app had to stop. No error messages, logs or file paths |
| update_installed | after an update | the version you came from |

Every event also includes the app version, operating system and version, processor type
(x86_64 or aarch64), release channel, UI language, which version of the consent text you
accepted, a random install ID, and the time.

The exact list is in the source code:
[src-tauri/src/core/telemetry.rs](src-tauri/src/core/telemetry.rs) (`Event`, `Feature`,
`ErrorKind`).

Nothing is sent while anything is on air (a graphic on air, an output showing, or a browser
source showing Program); it waits until the show is over.

## What is never sent

Your templates or projects, file names or paths, text on your graphics, data sources, names,
email addresses, computer names, license keys, IP addresses, screenshots or recordings.

## How it's identified

- The app makes a random install ID when you turn sharing on. Our server replaces it with a
  keyed code before storing or sending it, and doesn't keep the original.
- If you're signed in, events are linked to your Kinetra account through a keyed code, never
  your name or email. You can exclude your account on account.kinetra.live (Privacy and data),
  or delete the account. That also deletes the data in PostHog.
- Turning sharing off deletes the install ID and anything not yet sent. If you turn it on
  again, you get a new ID that can't be tied to the old one.

## How long it's kept

Up to 24 months in PostHog. Events not yet sent are kept on your computer for at most 7 days.

Details: [kinetra.live/legal/privacy](https://kinetra.live/legal/privacy#app-usage-data)
