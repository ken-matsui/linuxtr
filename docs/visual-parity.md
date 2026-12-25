# How close the picture is to MacTR

## What it is compared with

| Layout | Source code | Reference image |
|---|---|---|
| `monitor` | [beret21/MacTR](https://github.com/beret21/MacTR) 1.3.24 (`fa71116`) | `img/monitor-final.png`, drawn by version 1.3.0 |
| `agents` | [m1ng-li/mac-thermalright-ai-monitor](https://github.com/m1ng-li/mac-thermalright-ai-monitor) (`18679ed`) | `img/dashboard-demo.png` and `img/dashboard.gif` |

Version 1.3.24 is the newest, and MacTR updates itself every day, so that is what
an installed MacTR shows. No Mac was available, so there are no frames of 1.3.24
itself.

The images were drawn from fixed or random demo data. `src/demo.rs` holds the
same data; the random part (core loads, chart bars, time) was read off the image.
The tests in `tests/visual.rs` draw frames from it and compare them.

| | `monitor` | `agents` |
|---|---|---|
| Comparable part of the frame | 74.5 % | 100 % |
| Pixels that are identical | 87.5 % | 87.8 % |
| Pixels within 2 of 255 levels | 96.3 % | 95.0 % |
| Pixels off by more than 64 levels | 0.4 % | 0.6 % |
| Structural similarity (1 is identical) | 0.991 | 0.984 |
| The same at half size | 0.994 | 0.990 |

Everything except text is in the right place to the pixel: panels, gauges, bars,
charts and dividers have the exact colors, and differ by at most 32 levels where
the edges of curves are antialiased. The animation of `agents` matches all 48
frames of the GIF; showing any of them 0.2 s earlier or later fits worse.

The other 25.5 % of `monitor` changed between 1.3.0 and 1.3.24: core bars, GPU
memory, the place of the network chart, the swap chart, right-aligned values and
"MacTR Process Load". These follow the source code and use the same drawing
functions, but no image confirms them. `CHANGED` in `tests/visual.rs` lists the
areas.

## On the panel

Checked by eye on 2026-12-25 with `linuxtr test-pattern`, on a panel that reports
model 65, revision 5: the top and bottom rows are visible, so the panel shows all
480 rows, not 462 as some projects assume for this model. The rightmost column is
not visible, although it is in the frame. MacTR draws nothing but background
within 14 pixels of the edges. The dashboard looked the same as on the Mac that
showed it before.

## Known differences

Both layouts:

- **Fonts.** MacTR uses San Francisco and PingFang, which Apple licenses only for
  software on its own systems. Here it is Inter and Noto Sans CJK. Size, weight,
  letter spacing and thickness are fitted to the reference images for each text
  style, so that text starts, ends and weighs the same to within about a pixel.
  The shapes of some characters still differ slightly, for example `1`, `%`, `C`
  and `G`. This causes nearly all the differences in the table.
- **Styles without a sample.** The text sizes 11, 12, 17 semibold, 19 medium and
  semibold, 22 regular and 24 regular appear in no reference image. They are
  derived from the nearest fitted style and Apple's table of letter spacing.
- **Background.** The gradient is dithered by ±1 level in another pattern.
- **Brightness.** MacTR brightens the finished frame with a Core Image filter,
  which works in linear light. This does the same calculation, but no reference
  shows its result.
- **JPEG.** Frames are at most 450 kB instead of 650 kB, because the panel drops
  larger ones, and keep full color resolution, because the panel shows fringes
  otherwise. Both come from the experience of other projects. Normal frames are
  about 210 kB, so quality stays at MacTR's 90 %.
- **Settings.** A configuration file replaces the menu, the settings window and
  the updater.

`monitor`:

- **Tiler** is always 0 %, and the number of GPU cores is missing. Intel GPUs have
  no such unit and Linux does not tell the number. MacTR shows the same when it
  gets no value.
- **Many cores.** With 32 threads the rows are 10 pixels apart and the text almost
  touches. MacTR's formula gives this for 32 cores.
- **Refresh.** Uptime, number of processes and the dashboard's own load are read
  every 2 s instead of 0.5 s, temperature every 2 s instead of 5 s, and free disk
  space every 2 s instead of 60 s. Frames are drawn every second and sent every
  half second, as in MacTR.
- **Name of the first drive.** It only appears next to a second one, and is always
  "Storage", MacTR's text for a drive without a name.

`agents`:

- **Codex quota** comes from Codex's local logs. The original asks chatgpt.com with
  the login from `~/.codex/auth.json`; here nothing reads credentials or uses the
  network.
- **Cursor** cannot be chosen for a column.
- **Night.** Turning the panel black at night is off by default.
- **Refresh.** While nothing moves, there is a frame every second instead of every
  half second. Set `interval = 0.5` for the original's rate.
