# Playing screens out of a DeckLink card

Kinetra can play any screen out of a **Blackmagic Design DeckLink** card's SDI or HDMI output, as
fill only, as fill + key for a vision mixer's downstream keyer, or keyed by the card itself over
the video on its SDI input. DeckLink output is part of every plan, Free included, and while it's
experimental it doesn't count toward the outputs a plan runs at once (Kinetra Free runs 1, paid
plans 8; see [NDI®](NDI.md)).

> **Experimental, Kinetra Canary only.** DeckLink output is only in **Kinetra Canary**, the
> early-access build that installs next to Kinetra. Kinetra itself (the stable build) doesn't show
> it. We haven't tested it with every card yet, so it's marked **Experimental** in Preferences ›
> Outputs. Try it before a show, and [tell us how it went](#tell-us-how-it-went).

DeckLink output works on **Windows 10 and later**, and on a **Mac with Apple silicon and macOS 14
or later**. On a Mac it hasn't been tested with a real card yet. On an Intel Mac or an older
macOS, Kinetra Canary says so in Preferences › Outputs and doesn't offer DeckLink outputs
([Kinetra on macOS](MACOS.md)).

## What you need

- **Kinetra Canary** on Windows, or on a Mac with Apple silicon and macOS 14 or later.
- **On a Mac: Screen Recording permission** for Kinetra (System Settings › Privacy & Security ›
  Screen Recording), as for NDI® output: Kinetra captures its own graphics to send them to the
  card. macOS asks again after each Kinetra update. If it's off, the output says "Screen
  Recording is off for Kinetra" with a link to System Settings.
- A Blackmagic Design card or box with a **playback output** that Desktop Video drives through its
  DeckLink API. That covers the **DeckLink** cards (for example DeckLink Mini Monitor, Mini Monitor
  4K, Duo 2, Quad 2, 8K Pro, 4K Extreme 12G, SDI 4K and Studio 4K), the **UltraStudio** boxes with
  an output (for example UltraStudio Mini Monitor, HD Mini and 4K Mini) and the **Intensity**
  cards with an output (Intensity Pro 4K, Intensity Shuttle). Capture-only models such as DeckLink
  Mini Recorder, Micro Recorder or UltraStudio Recorder have nothing to play to, so Kinetra doesn't
  list them.
- **Keying needs a card with a keyer.** Kinetra asks the card what it can do and only offers what
  it supports: internal key, external key (on cards with a fill and key connector pair), and the
  video modes the keyer runs in. If your card shows only Fill only, it has no keyer Kinetra can
  use.
- **Blackmagic Desktop Video 12.0 or later**, the free driver for DeckLink cards. Kinetra doesn't
  include it. Get it from
  [Blackmagic's support page](https://www.blackmagicdesign.com/support/family/capture-and-playback)
  (Kinetra's **Download** link in Preferences › Outputs goes there). Kinetra finds it when you come
  back to Preferences › Outputs; if it doesn't, restart Kinetra.

Kinetra starts and works as before on computers without Desktop Video or without a card.

## Set up a DeckLink output

1. Open a project, then **Preferences › Outputs › Add DeckLink output**. The **DeckLink** section
   below lists the cards Kinetra found; press **Refresh** after plugging one in.
2. Pick the **Screen**, the **Device** (a card, or one connector of a card with several) and the
   **Video mode** your production runs in, e.g. 1080i50.
3. Pick the **Keying** (see below).
4. Turn the output on. Its status reads **Playing**, with the video mode, the reference and the
   frame counts.

Turn **Auto-start** on to start the output whenever Kinetra starts. It's off by default: after a
restart, outputs stay stopped until you turn them on.

You can have up to 4 DeckLink outputs, one per device. They're set up per computer, like the other
outputs: they aren't saved in the project.

## Video modes

Kinetra offers only the modes your card plays: 720p50, 720p59.94, 720p60, 1080i50, 1080i59.94,
1080i60, 1080p25, 1080p29.97, 1080p30, 1080p50, 1080p59.94, 1080p60, and 2160p25 to 2160p60 on cards
that play UHD. With a keyer on, the list can be shorter.

The screen is drawn at the mode's size and frame rate. Interlaced modes (1080i) are drawn at the
field rate, 50 or 59.94 times a second, so motion stays as smooth as on any interlaced source.

**Use a screen with the same shape as the mode** (16:9 for every mode above). When the shapes
differ, the screen plays letterboxed and Kinetra says so under the output.

## Keying

| Keying | What comes out | Use it for |
|---|---|---|
| **Fill only** | The graphics on black, on one connector. | A monitor, a recorder, or a mixer input you key with a luma key. |
| **External key** | The fill on one connector and the key (the graphics' transparency as white on black) on the paired connector. | A vision mixer's downstream or linear keyer (e.g. an ATEM's DSK with fill and key inputs). |
| **Internal key** | The card's own keyer puts the graphics over the video on its SDI input and plays the result. | Graphics over a program feed without a mixer. |

**Key level** (internal key) sets how strongly the graphics show over the input: 255 is fully on,
0 is off.

### Fill alpha: straight or premultiplied

With a keyer on, **Fill alpha** says how the fill relates to the key:

- **Straight** (unshaped, the default): the fill's colors are full strength right up to the edge,
  and the key alone shapes them. Kinetra's NDI® outputs send the same by default.
- **Premultiplied** (shaped): the fill is already faded towards black where the graphics are
  transparent.

Set it to what your keyer expects:

- **External key into a mixer:** match the mixer's setting. On an ATEM, **Pre multiplied key** on
  means Premultiplied, off means Straight.
- **Internal key:** start with Straight. If soft edges and shadows look darker than in Kinetra's
  preview, try Premultiplied.

The wrong choice shows as dark fringes around text and soft edges (or too bright edges in the
other direction); solid graphics look the same either way. **Fill only** always plays the graphics
composited on black, so the setting isn't shown there.

## Status

While an output plays, it shows:

- **Reference**: **locked** when the card is locked to a reference signal (genlock / tri-level
  sync) on its reference input, **not locked** when a reference is connected but the card can't
  lock to it, **none** when nothing is connected. Without a reference the card runs on its own
  clock, which is fine for most setups; your mixer may need it to be locked.
- **Late** and **dropped** frames since the output started. Both should stay at 0. A few late
  frames right after starting are normal; a count that keeps growing means the computer can't keep
  up (try a lower frame rate or fewer outputs).

When Kinetra has no new picture in time, the card shows the last one again, so the output never
goes black or freezes on a show.

A running DeckLink output always counts as on air: Kinetra asks before you quit, and doesn't
offer updates while it plays.

## Tell us how it went

DeckLink output is experimental: your reports decide when it leaves Kinetra Canary. Post one on
the [feedback board](https://feedback.kinetra.live/suggestions/new) (Preferences › Outputs ›
DeckLink › **Send feedback**), in the **Output hardware** category, with:

- your **card model** (as Kinetra lists it) and your **Desktop Video version**;
- the **video mode** you played (for example 1080i50);
- the **keying**: Fill only, External key (and the mixer you keyed on) or Internal key;
- whether the **fill alpha** looked right, and which setting you used: **Straight** or
  **Premultiplied** (dark or bright fringes around soft edges mean the other one is right);
- the **Reference** status, and the **late** and **dropped** counts after a while of playing.

If everything worked, tell us that too.

## Known limitations

- **Experimental:** in Kinetra Canary only, and not tested with every card yet.

- **No audio.** DeckLink outputs carry video only.
- **No test patterns** on DeckLink outputs yet.
- **On a Mac: not tested with a real card yet**, and only with Apple silicon and macOS 14 or
  later. Screen Recording permission is asked again after each update. 2160p on a Mac hasn't
  been measured: if it drops frames, use 1080 or 720.

DeckLink is a trademark of Blackmagic Design Pty. Ltd. Kinetra isn't affiliated with Blackmagic
Design.
