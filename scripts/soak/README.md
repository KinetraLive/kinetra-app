# Soak tests

Long runs of a release build that look for leaks, slowdowns, drift and crashes before a stable
release. Tools only: nothing here ships in the app.

| Run | Length | What runs |
|---|---|---|
| S0 | 1 h | Idle: the picker for 10 min, then a project open with nothing on air. |
| S1 | 8 h (overnight) | Show day: the soak project on air in OBS (3 browser sources) and vMix (1 browser input), a display output and an NDI output, driven by `driver.mjs --run S1`. |
| S2 | 4 h | S1 plus 8 Control API clients sending ~10 commands a second (`driver.mjs --run S2`). |
| S3 | 2 h | Disruptions, with someone at the PC (see below). |
| S4 | 12–24 h (overnight) | Idle with the soak project open: covers the 30-minute update checks and the 12-hour license refresh. |

## The build

A release build installed next to Kinetra and Kinetra Canary, with its own identifier
(`no.rorvikmedieteknikk.kinetra.soak`), so its settings, license file and logs are its own:

```powershell
pnpm install
pnpm tauri build --config scripts/soak/tauri.soak.conf.json --bundles nsis
# install per user, silently:
& "src-tauri\target\release\bundle\nsis\Kinetra Soak_<version>_x64-setup.exe" /S
```

It is a stable-channel build: port 7770 and the keychain service `Kinetra` (shared with
`pnpm tauri dev` runs without `KINETRA_DEV_PROFILE`). The first start asks to sign in.
Uninstall it from Windows Settings › Apps when the soak is over.

## The show project (S1, S2)

Built with Kinetra's own code through the fixture server, then copied out:

```powershell
# The fixture server needs debug assertions; a separate target folder keeps the app's release
# build untouched (delete it afterwards).
$env:CARGO_TARGET_DIR = "$env:TEMP\kinetra-fx"
$env:CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS = "true"
$env:CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS = "false"
cargo build --release --example fixture_server --manifest-path src-tauri/Cargo.toml -j 8
node scripts/soak/make-project.mjs --fixture "$env:TEMP\kinetra-fx\release\examples\fixture_server.exe" --out "$HOME\Documents\Kinetra Soak Show"
```

Five screens (ids fixed, `driver.mjs` uses them): **Soak Main** (corner bug, a lower third taken
and cleared every 20 s by the cue "Soak lower third loop"), **Soak News** (ticker, a 10-hour
countdown), **Soak Sport** (scoreboard fed by an API source polling the driver's mock every 5 s,
a running clock), **Soak Sponsors** (slideshow, auto-advance every 6 s), **Soak Studio** (a
full-screen title the driver cues and takes every minute). Studio mode is on.

## Setup in Kinetra Soak (once)

1. Sign in. Open the soak project.
2. Preferences › Network & API › Control API: on.
3. Preferences › Outputs: a display output showing Soak Main, an NDI output showing Soak News.
4. OBS: browser sources `http://127.0.0.1:7770/screen/soakmain`, `/screen/soaknews` and
   `/screen/soaksport` (1920×1080). vMix: a browser input `/screen/soakspons`.
5. NDI Studio Monitor watching the NDI output (an output with no receiver sends nothing).
6. Leave Control open. (The plan's switch to the Dashboard every 30 minutes isn't automated:
   the Control API can't change pages.)

## Running

Two windows, both started together and stopped together (Ctrl+C):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\soak\record.ps1 -Out C:\soak\S1 -Hours 8
node scripts/soak/driver.mjs --run S1 --hours 8 --out C:\soak\S1 --obs
```

- `record.ps1` samples every 30 s into `samples.csv`: private memory, handles, threads and CPU
  of the app and of every process under it (WebView2), OBS and vMix, the system commit, and the
  count of `WARN` / `ERROR` lines in the soak build's log (copied to `log-issues.txt`), of
  "page failed" lines (an output page recreated), of NDI outputs starting to drop frames, and of
  app restarts. Read-only.
- `driver.mjs` logs to `driver.jsonl`: every Studio take's latency (the command until the first
  message on a renderer socket of that screen), a 5-minute check that the persistent graphics
  are still on air and the cue still runs, OBS's stats every minute (`--obs`; obs-websocket's
  password is read from OBS's config into memory), refusals, and at the end Clear all and a check
  that nothing is left on air (`--no-final` skips it). The Control API token is read from the
  Windows Credential Manager (or `KINETRA_TOKEN`) and never printed or written.
- S0 and S4 run `record.ps1` alone.
- In S2 the Studio take latency includes the load (the load clients cue and take Soak Studio
  too); judge latency from S1.

Then:

```powershell
node scripts/soak/report.mjs --dir C:\soak\S1 --run S1
```

writes `report.md`: pass / fail per criterion and the distinct log warnings and errors.

## Pass criteria

- Memory (app + WebView2) grows < 20 MB per 8 h after a 1-hour warm-up (S0: 10 minutes);
  handles < 200 and threads < 10 per 8 h. Measured as the least-squares slope.
- Idle runs (S0, S4) average < 0.5 % CPU (of all cores). S1 / S2: the last hour's average is at
  most the first hour's × 1.1 + 0.2 points.
- No app restart or missing sample; no output page recreated; NDI never started dropping frames.
- The median Studio take latency in the last hour is ≤ 50 ms and within 10 % (or 3 ms) of the
  first hour's.
- OBS skipped no frames; the persistent graphics stayed on air; Clear all leaves nothing on air.
- Every log warning and error is explained (listed for review, not judged automatically).

## S3: disruptions (someone at the PC)

With S1 running, one at a time, waiting until everything has recovered (≤ 10 s, or a clear
message in Kinetra):

1. Close OBS, start it again. Hide and show one browser source.
2. Change the output server's port (Preferences › Network & API), then change it back. Update
   the OBS / vMix URLs while it's on the other port.
3. Turn LAN access on, then off.
4. Unplug the display output's monitor for 30 s, plug it back.
5. Close NDI Studio Monitor, open it again.
6. Put the PC to sleep for 2 minutes, wake it.
7. Pull the network (or turn Wi-Fi off) for 2 minutes.

Note the time of each step; `report.mjs` and the log show what happened around it.

