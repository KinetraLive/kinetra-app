# Kinetra Control API (protocol 1)

Kinetra's local Control API lets other programs on the show computer or the local network
control Kinetra: Bitfocus Companion (the `kinetra-graphics` module), Stream Deck setups and
scripts. It has two parts:

- a **WebSocket** (`/api/control`) that pushes Kinetra's state as it changes and takes commands:
  use it for anything with buttons, tally or feedback;
- **REST** routes for one-off commands from scripts (`curl`, a cron job).

`docs/control-api.fixture.json` is generated from the app's code: the protocol's constants and
a real example of every message and command. Test clients against it. Where it and this page
disagree, the fixture wins (and please report it).

## Switching it on

Preferences › Network & API › **Control API**: the switch (off by default, per computer), the
address to use, **Copy token** and the connected programs. The API is free (no Pro needed).

- **Address.** The Control API runs on Kinetra's output server: `127.0.0.1:7770` by default
  (canary builds `7771`; the port is a project setting). The server exists only while a
  project is open, so with no project open, connections are refused. To reach it from another
  computer, turn on "Allow access from other devices on the network" (Preferences › Server);
  Windows asks once to allow it through the firewall. There is no extra allowlist: the token
  protects it.
- **Token.** One per computer, for every project, kept in the OS keychain. It looks like
  `kt_` + 43 characters. **New token…** replaces it and disconnects every client.

## Every request

Requests go through these checks, in this order:

| Check | Answer |
|---|---|
| The request has an `Origin` header (every browser request does) | `403 {"code":"origin"}` |
| The Control API is off | `503 {"code":"disabled"}` |
| 10 wrong tokens from this IP in the last minute | `429 {"code":"rate_limited"}` until the minute is over |
| `Authorization: Bearer <token>` missing or wrong | `401 {"code":"token"}` |

Web pages can't use the API: browsers send `Origin` on every WebSocket and on cross-site
requests, and can't add the `Authorization` header to a WebSocket. Tokens in the query string
are never accepted.

Errors are `{"code": "…", "message": "…"}`. Match on `code`; `message` is a sentence for
operators and may change.

## WebSocket: `GET /api/control`

Send the token in `Authorization: Bearer <token>` and ask for the subprotocol
`kinetra-control-local.v1` (optional, but the server confirms it). All messages are JSON text
frames; a client message is at most 128 KB.

```
→ hello     {"t":"hello","protocol":1,"client":"companion-module-kinetra-graphics/1.0.0"}
← welcome   {"t":"welcome","protocol":1,"app":"Kinetra","version":"1.0.0","channel":"stable",
             "now":1792000000000,"project":{"name":"Nordlys Live","id":"01938f2a-6b1c-7d3e-8f40-5a6b7c8d9e0f"},
             "features":["studio_take","automation","timer","run_flow","as_run"],
             "run_id":"k7Q2mX0a1b","outputs":[…]}
← snapshot  {"t":"snapshot","seq":0,"state":{…}}
← diff      {"t":"diff","seq":1,"cause":"c1","ops":[{"op":"put","path":"/layers/s1main01ab.l1/on_air","value":true}]}
→ command   {"t":"command","corr":"c1","action":"take","args":{"layer":"s1main01ab.l1"}}
← result    {"t":"result","corr":"c1","ok":true}
← result    {"t":"result","corr":"c2","ok":false,"code":"not_found","message":"That graphic doesn't exist."}
→ resync    {"t":"resync"}
```

- **`hello`** must be the first message, within 5 s. `client` (≤ 64 characters) is how
  Preferences lists you; include your name and version.
- **`welcome`**: `protocol` (refuse to work with a higher one than you know), the app's
  version and channel, `now` (the server's clock, epoch ms: use it to correct for clock skew
  when you show media remaining), `features` (optional commands this version has), `project`
  (the open project's name and id), and `run_id` and `outputs` (see "As-run stream").
- **`snapshot`**: the whole state (below), on connect and whenever a diff would be too big
  (more than 256 ops), or after you fell behind.
- **`diff`**: what changed since the previous `seq`, as JSON Pointer ops: `put` (set or
  replace the value at `path`) and `del` (remove it). Objects are diffed key by key; arrays and
  plain values are replaced whole. Keys are escaped per RFC 6901 (`~0` for `~`, `~1` for `/`).
  Apply them in order; `seq` goes up by one each time. The first change after a quiet moment is
  sent at once, then at most one diff per 50 ms (several changes become one diff). `cause` is
  the `corr` of the command whose change this diff carries, when there is one.
- **`command`** / **`result`**: `corr` (1–64 characters, yours) comes back in the result.
  Commands run one at a time in the order sent. Up to 16 may wait (`busy` beyond), at most 50
  per second (`rate_limited` beyond). Nothing is queued across reconnects or replayed.
- **`resync`**: asks for a snapshot (at most one per second; a second request waits for its
  slot).
- At most 8 clients connect at once (`503 {"code":"busy"}` before the upgrade beyond that).
- The server pings every 20 s. Answer pings (every WebSocket library does).

### Close codes

| Code | Why | What to do |
|---|---|---|
| 1001 | The server is stopping, or another project opened | Reconnect with backoff |
| 4400 | Not JSON, an unknown message type or stream, a binary frame, or no `hello` in time | Fix the client |
| 4401 | The token was regenerated | Ask the user for the new token |
| 4403 | Disconnected from Preferences | Don't reconnect at once |
| 4408 | 8 clients are connected | Retry later |
| 4409 | The Control API was turned off | Show "Turn on Control API in Kinetra" |

A refused connection (no server, wrong port) means Kinetra isn't running or has no project
open. Reconnect with backoff, e.g. 0.5, 1, 2, 4, 8 s with jitter, and reset after a minute
connected.

## State

The state is one JSON tree. Layer keys are `<screen id>.<layer id>`: they stay the same when
things are renamed (ids are `[A-Za-z0-9_-]`, so the `.` is unambiguous). Store these ids in
buttons, not names.

```jsonc
{
  "screens": { "<screen>": { "name": "Main", "layers": ["<screen>.<layer>", …] } },  // layers top first
  "screen_order": ["<screen>", …],
  "templates": {
    "<template>": {
      "name": "Lower third",
      "fields": [ { "key": "name", "label": "Name", "type": "text" }, … ],  // + columns (list), format (clock)
      "variants": [ { "id": "default", "name": "Default" }, … ],
      "ranges": [ { "key": "radius", "label": "Corner radius", "min": 0, "max": 40, "step": 1 }, … ]
    }
  },
  "layers": {
    "<screen>.<layer>": {
      "kind": "template",
      "screen": "<screen>",
      "name": "Guest lower third",
      "template": "<template>",
      "on_air": false,                  // from take until clear (not until the animation ends)
      "values": { "name": "Ingrid Vale", … },   // every field but clocks, as text
      "bound": ["title"],               // fields fed by a data source: set_fields refuses them
      "pending": false,                 // changes staged for the next take ("On take" live edit)
      "variant": "default",
      "opacity": 100,                   // 0–100
      "ready": { "loaded": 2, "total": 3 } | null   // media in the layer preloaded on the outputs
    },
    "<screen>.<media layer>": {
      "kind": "media",
      "screen": "<screen>", "name": "Intro", "on_air": false, "opacity": 100,
      "media": {
        "type": "video",                // image | video | audio
        "name": "intro.mp4",
        "playback": { "state": "playing", "pos_ms": 0, "at": 1792000000000,
                      "in_ms": 0, "out_ms": null, "duration_ms": 31000 }
      },
      "ready": { "loaded": 1, "total": 1 } | null
    }
  },
  "cue_lists": {
    "cues": {
      "name": "Cues",
      "cues": { "<flow>": { "name": "Open", "note": "", "running": false } },
      "order": ["<flow>", …],
      "current": "<flow>" | null,        // the last cue run (from anywhere)
      "next": "<flow>" | null            // what go_next runs
    }
  },
  "cue_list_order": ["cues"],
  "api_flows": { "<flow>": { "name": "Goal", "armed": true } },   // flows with an API call trigger
  "sources": { "<source>": { "name": "Guests", "kind": "text", "index": 0, "count": 12, "label": "Ingrid Vale" } },
  "source_order": ["<source>", …],      // by name
  "automation_off": false,
  "studio_mode": false,
  "preview": { "<screen>": ["<screen>.<layer>", …] },   // Studio mode: what's cued in Preview
  "assets": [ { "path": "/assets/ingrid.png", "name": "ingrid.png", "kind": "image" } ]
}
```

- **`values`**: the value of every field the template has (its default when the layer has
  none), as text: `list` and `timer` values are compact JSON strings, `clock` fields are left
  out. In Studio mode they are Preview's values (what the next take shows), as in Kinetra's
  Control page.
- **Media position**: while `playback.state` is `playing`, the position at server time `t` is
  `pos_ms + (t - at)`, clamped to the out point (or the duration). Use `welcome.now` to correct
  for your clock.
- **Timers** don't tick in the state: a timer value is `{"run", "at", "base", "dir", "end"}`
  (running since server time `at` from `base` ms, counting `up` or `down`). Compute the display
  yourself.
- **`label`** of a source: the first column of its current row (schedules: the NOW item).
- **`assets`**: what an image or video field may be set to.

## Commands

`layer` is a layer key (`<screen>.<layer>`). Commands go through the same paths as Kinetra's
own buttons, MIDI and OSC: in Studio mode `take`, `clear` and `toggle` cue into Preview, and
"On take" live edit stages edits of on-air layers.

| `action` | `args` | Does |
|---|---|---|
| `take` | `layer` | On air (Studio mode: cue into Preview). |
| `clear` | `layer` | Off air, animated (Studio mode: cue out). |
| `toggle` | `layer` | Take when off air, clear when on. |
| `update` | `layer` | Apply staged changes to an on-air layer (Studio mode: take the screen's Preview). |
| `set_fields` | `layer`, `values` (1–64 keys → text; numbers and booleans are written as text), `take?` | Sets the fields, all or nothing, then takes the layer if `take`. Refused: unknown keys, bound fields (`bound`), clocks and timers (`read_only`, use `timer`), image / video values that aren't `""` or a path from `assets`, `html` with markup Kinetra doesn't allow. |
| `run_cue` | `cue` (a flow id from `cue_lists`) | Runs the cue, as its GO button does (also while Automation is off). |
| `go_next` | – | Runs `cue_lists.cues.next`. `not_found` after the last cue. |
| `clear_screen` | `screen` | Every on-air layer of the screen off air. |
| `clear_all` | – | Clear every screen: every layer of every screen off air, with its out-animation. |
| `panic` | – | Clear all (called PANIC before; the id stays): everything off air at once, no animation. Shift+Esc in the app. |
| `source_step` | `source`, `dir`: `next` \| `prev` | Steps the source's current row. |
| `media` | `layer` (media), `op`: `play` \| `pause` \| `stop` \| `restart` \| `seek`, `sec` (seek) | Transport, on Program at once (also in Studio mode). |
| `set_level` | `layer`, `target`: `opacity` \| `var:<key>` (a range variable), `value` 0–1 | A fader: opacity 0–100 %, or the variable from min to max (snapped to its step). Paced to 30 per second per target, the latest value wins. |
| `studio_take` | `screen`, `transition?`: `cut` \| `auto` (the project's) | Takes the screen's Preview to Program. `not_studio` outside Studio mode. |
| `timer` | `layer`, `field` (a timer field's key), `op`: `start` \| `pause` \| `reset` | Controls a timer. |
| `automation` | `off`: `true` \| `false` \| `"toggle"` | Automation off (the switch in Control's toolbar): nothing goes on air by itself. |
| `run_flow` | `flow` (an id from `api_flows`), `value?` (text, ≤ 16 KB) | Fires the flow's **API call** trigger with `value`. Runs while Automation is off (like a cue). `disarmed` when the flow is disarmed. |

Refusal codes: `invalid` (bad arguments), `not_found`, `bound`, `read_only`, `not_studio`,
`disarmed`, `rate_limited`, `busy`, `disabled`, `failed` (anything else, with a sentence).

## REST

Same token, same checks. A command answers `200 {"ok": true}` or its refusal as
`{"code", "message"}` with this status: `invalid` 400, `not_found` 404, `bound` /
`read_only` / `not_studio` / `disarmed` 409, `rate_limited` 429, `busy` / `disabled` 503,
`failed` 500. At most 50 commands per second per IP. Bodies are JSON objects (an empty body
counts as `{}`).

```
GET    /api/state                                   → {"state": {…}}  (the tree above)
POST   /api/command                                 {"action": "…", "args": {…}}  (any command)
POST   /api/layers/{screen}/{layer}/take            (also clear, toggle, update)
PATCH  /api/layers/{screen}/{layer}/fields          {"values": {"name": "Ingrid Vale"}, "take": true}
POST   /api/cues/{flow}/run
POST   /api/cues/next
POST   /api/screens/{screen}/clear
POST   /api/clear-all                               Clear every screen (animated)
POST   /api/panic                                   Clear all (at once, no animation)
POST   /api/sources/{source}/next                   (or prev)
POST   /api/flows/{flow}/run                        {"value": "Home 2–1"}  (optional)
```

```sh
TOKEN=kt_…   # Preferences › Network & API › Control API › Copy token
curl -X POST -H "Authorization: Bearer $TOKEN" http://127.0.0.1:7770/api/layers/s1main01ab/l1/take
curl -X PATCH -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"values":{"name":"Ingrid Vale","title":"Host"},"take":true}' \
  http://127.0.0.1:7770/api/layers/s1main01ab/l1/fields
```

## As-run stream

What went on and off **Program**, when, and with which values: for recording a show (Kinetra
Edit puts every graphic on its own lane in the edit) and other logs. Opt-in and read-only, on
the same WebSocket; `features` lists `as_run`. A client that never subscribes gets nothing new.

```
→ subscribe   {"t":"subscribe","stream":"as_run","since":{"run_id":"k7Q2mX0a1b","seq":1041}}
← subscribed  {"t":"subscribed","stream":"as_run","next":1042,"gap":false,
               "project":{"name":"Nordlys Live","id":"01938f2a-…"},"run_id":"k7Q2mX0a1b",
               "outputs":[…],"on_air":[…]}
← as_run      {"t":"as_run","seq":1042,"at_us":1792000000123456,"mono_us":81234567890,"kind":"in",
               "screen":"s1main01ab","layer":"s1main01ab.l1","layer_name":"Guest lower third",
               "template":"lowerthird","template_rev":"9f2c41e07ab35d1c","variant":"default",
               "values":{"name":"Ingrid Vale","title":"Host"},"opacity":100,"anim_ms":null,
               "cause":"operator"}
← outputs     {"t":"outputs","at_us":1792000000123456,"outputs":[…]}
→ clock       {"t":"clock","corr":"k1"}
← clock       {"t":"clock","corr":"k1","at_us":1792000000123456,"mono_us":81234567890}
```

- **Recording** runs while the Control API is on, whether or not a client is connected, so a
  client that reconnects gets what it missed. Turning the API off forgets the buffer.
- **`run_id`**: new every time Kinetra starts (6 to 16 characters `[A-Za-z0-9_-]`). **`seq`**
  goes up by one per event and is only unique within one `run_id`.
- **`since`**: `null` for "from now", or the `run_id` and the last `seq` you have. With this
  run's id and events Kinetra still holds (the last 10 minutes, at most 10,000 messages, in
  memory only), the missed messages come right after `subscribed`, in order, then live ones.
  Otherwise (another run, or too old) `subscribed` has `"gap":true`. `next` is the `seq` the
  next new event gets. Subscribing again replaces the subscription.
- **`on_air`**: every layer on Program now, as `in` entries with the time and `seq` they went
  on (`seq` 0: it was already on air when the Control API was turned on, and the time is that
  moment).
- **Events** are sent at once, one message per change, in the order Kinetra made them (never
  throttled or merged, unlike diffs):
  - `in`: on Program (the take, the start of its in-animation). `update`: values, variant,
    opacity or the template revision changed while on air (live edits, a data source ticking
    over, Studio's Update on air); the full `values`, not a diff. `out`: off Program (the
    start of its out-animation; also when the project closes). `gone`: the layer or its
    screen was deleted while on air. `out` and `gone` repeat the last values.
  - **Program only.** In Studio mode a cue into Preview sends nothing; the take sends `in`.
  - `at_us` (epoch µs, Kinetra's wall clock) and `mono_us` (Kinetra's monotonic clock, µs
    since an arbitrary start) are when Kinetra applied the change, before the picture leaves
    any output (see `outputs`).
  - `values`: every field on Program except clocks (their value is a display format).
  - `template_rev` (16 hex characters) identifies everything that decides the picture: the
    template's markup, CSS, timeline, fields and design size, the variable values it resolves to
    on that screen (styles, brand kit, the layer's own), and the files of the fonts it uses. It
    changes when any of them changes, and only then.
  - Kinetra keeps a copy of every revision that goes on air while the stream records, in the
    project folder: `as-run/templates/<template>/<template_rev>/` (`template.html`,
    `template.css`, `motion.css` with a timeline, the template's `template.json` and
    `aired.json`: fields, design size, the resolved variables, the font files' hashes, and when it
    first and last aired). A few KB each, written once per revision, off the live path. It is
    part of the project (cloud backup carries it), so a later render uses the look that aired
    even after the template was edited. Copies last aired more than 90 days ago that no layer
    uses now are removed when the project opens.
  - `anim_ms` is `null` for now (Kinetra doesn't know a CSS animation's length).
  - Media layers send `"media":{"name","type":"image|video|audio","pos_ms"}` instead of
    `template` / `values`.
  - `cause`: `operator` (the app, hotkeys, MIDI, OSC, remote control), `api` (a Control API
    command), `cue` (a cue flow), `automation` (timers, auto-out, auto-advance, data sources,
    automatic flow triggers), `clear_all` (Clear all, the `panic` command: everything off at
    once) or `other` (a file changed on disk, a project opened or closed). The animated
    `clear_all` command keeps the sender's cause.
- **`outputs`**: the running outputs, in `welcome`, `subscribed` and, to subscribers, as an
  `outputs` message (ordered with the events) whenever one starts, stops or changes mode.
  `{id, name, kind: ndi|decklink|display|browser, screen, delay_us}`: `delay_us` is the fixed
  delay from `at_us` to the frame leaving that output, as far as Kinetra knows it:

  | Kind | `delay_us` | |
  |---|---|---|
  | `decklink` | 4 frames of pre-roll (80 000 at 50p) | measured: the sender queues 4 frames |
  | `ndi` | one frame at the output's rate | estimate |
  | `display` | one refresh of its display | estimate |
  | `browser` | `null` (OBS and vMix render the pages themselves) | listed while a project is open |

  Add your own offset on top for what Kinetra can't see (the switcher, cabling).
- **`clock`**: answered at once with Kinetra's clocks. Ping a few times and take the fastest
  round trip to map `mono_us` onto your own clock.
- **`project.id`**: the project's id (the same as cloud backup's project id). Every project
  gets one the first time it opens; a copied folder gets its own, a moved one keeps it.

## Render jobs

An editing tool renders the graphics that aired, as video with alpha, from the as-run events it
logged: one job is one graphic's time on air (or one part of it). Kinetra draws each frame in a
render page of its own and streams it as a PNG; it writes no frames to disk. Only where
`features` lists `render` (Windows, and macOS 14 or later: checked on a GitHub Mac runner, not yet on a tester's Mac);
elsewhere every route answers `501 unsupported`.

- **This computer only:** the routes answer `403 remote` to any other address, even with
  "Allow access from other devices" on. Same token and `Origin` check as every request.
- **The show comes first:** a render runs below the outputs' priority, in its own WebView2
  environment with no connection to the live state, and pauses while an NDI output drops frames
  or a DeckLink card reports late or dropped frames, until they have been steady for 3 seconds.
  It changes nothing in the project, on any screen or output, or in the as-run stream.

```
POST   /api/render                → 202 {job, client_job, state: "queued", frames_done}
GET    /api/render                → {"jobs": [...]}         newest first, this Kinetra run only
GET    /api/render/{job}          → {job, client_job, state, frames_done, frames?, error?}
DELETE /api/render/{job}          → the job, cancelled (a rendering job stops; its stream ends)
GET    /api/render/{job}/frames   WebSocket: the frames (one stream per job)
```

**The job** names the project the show ran in (`project.id` from `welcome`; a copied project
also accepts the ids it was copied from), the `screen` and `layer` (`<screen>.<layer>` or the
layer id), the `template` and `template_rev` from the `in` event, the edit's `rate` (one of 25,
29.97, 30, 50, 59.94, 60: `{num, den}`), the picture `size` (the screen's shape, an even width
from 128, at most 3840×2160), `first_frame_us` (frame 0's time after the `in`, less than one
frame), `start_at_us` (the `in`'s wall clock, for clocks and timers), the layer's `events`
(times relative to the `in`: `in` at 0, `update`s with full `values`, `out` last), and optionally
`frames {from, to}` (a part) and `hold_us` (how long a graphic with no `out` stays, default
10 s). The full example is in `docs/control-api.fixture.json` (`render.messages.job`).

- Frame `k` is at `first_frame_us + k × den/num` s after the `in`, computed exactly. A job runs
  until the out-animation after `out` has ended and the layer shows nothing.
- The look is the copy of `template_rev` kept when it aired (see the as-run stream), with the
  layer's position and sizing from the screen. A font whose files changed since the show is a
  `warning`.
- Every frame shows the graphic exactly at its time: Kinetra waits for the fonts, images and
  renderer code the graphic needs before it draws a frame. One that hasn't loaded 8 s into a
  frame is left out for the rest of the job, as on air (a fallback font, no image), with a
  `warning` naming it. A file that fails to load (a missing image) counts as loaded.
- Not yet: media layers (`invalid`), sound, and a change of look (variant) inside one graphic
  (`invalid`: its events name another variant than the revision).

**The frame stream.** The job starts when its stream opens; one job renders at a time, the
others wait in the order their streams opened. Closing the stream before the last message
fails the job (`stream`).

```
← binary                        a PNG (RGBA, 8 bits, sRGB, straight alpha): the next frame
← {"t":"hold","until":250}      the frames from the next one up to 249 repeat the last picture
← {"t":"warning","frame":112,"message":"…"}
← {"t":"end","frames":250,"rate":{…},"size":{…},"alpha":"straight","template":"…","template_rev":"…","kinetra":"…"}
← {"t":"error","code":"disk_full","message":"…"}
→ {"t":"ack","frame":17}        every frame up to 17 is taken
```

- Frames arrive in order from `frames.from`; the first message is always a PNG. Nothing is sent
  for frames that can't change (between events, between clock ticks): a hold covers them, and
  they aren't rendered. A frame identical to the one before grows the hold too.
- **Back-pressure:** at most 16 frames are in flight (sent or held, not yet acknowledged; a
  hold counts as one). Then Kinetra stops rendering until an `ack`.
- **Acks:** `{"t":"ack","frame":n}` takes every frame up to `n`. Ack whenever it suits you,
  also in the middle of a hold (e.g. frame 500 of a hold up to 15000 every 30 seconds): the hold
  stays one frame in flight until an ack reaches its last frame (`until - 1`). Acks for frames
  already taken, or after `end`, change nothing. There is no time limit while Kinetra waits for
  acks, however long a hold takes to encode; Kinetra's own limits (20 s for the render page to
  start, 15 s to draw one frame) count only its own work, never your wait.
- **Closing:** after the last message (`end` or `error`) Kinetra keeps the stream open and goes
  on reading, so acks that are still on their way never reset the connection before you have
  read everything. Close the stream once you have read the last message. Kinetra closes it
  itself (`1000 idle`) after 15 minutes without a text or binary message from you (each one
  starts the 15 minutes again; pongs don't count), and when the server stops (`1001`). A
  cancelled job's stream gets `1000 cancelled` at once. The next job doesn't wait for a stream
  that is still open after its last message.
- **Disk:** a job is refused with `507 disk_full` when the render page's drive has less than
  1 GB free, and a running one ends with `disk_full` (checked every 10 seconds).
- A failed job's `error.code` is `stream`, `disk_full`, `invalid` or `failed`. To as-run
  subscribers, each change of a job's state also arrives as `{"t":"render", …the job}`;
  polling `GET /api/render/{job}` about once a second is enough.

| Code | Status | When |
|---|---|---|
| `invalid` | 400 | Bad JSON or values, another shape than the screen, a part outside the graphic, a media layer. |
| `not_found` | 404 | Another project is open, or the screen, layer or template doesn't exist in it. |
| `template_rev` | 409 | No copy of that revision is kept (cleaned up, or a show from before copies). |
| `disk_full` | 507 | Less than 1 GB free for the render page. |
| `busy` | 503 | 200 jobs wait already, or the job's stream is open already. |
| `unsupported` | 501 | No frame capture on this computer (Linux today). |
| `remote` | 403 | The request didn't come from this computer. |

## Flows: the API call trigger

A flow whose trigger is **API call** (Flows › add a trigger › API call) runs when a client sends
`run_flow` or `POST /api/flows/{id}/run`. The request's `value` comes out of the trigger's
● value, so one button can, for example, put a score into a graphic and take it. The flow
editor shows the exact request to send, with a Copy button. A flow has at most one API call
trigger; it fires at most 10 times per second.

## Versioning

`protocol` is 1. Additions that old clients can ignore (new state keys, new optional
arguments, new commands listed in `features`) don't change it; anything else does. Clients
should ignore state keys they don't know and refuse a higher protocol.
