# How close the picture is to MacTR

## What it is compared with

The source code is that of [beret21/MacTR](https://github.com/beret21/MacTR)
1.3.24 (`fa71116`). The reference image is its `img/monitor-final.png`, drawn by
version 1.3.0.

Version 1.3.24 is the newest, and MacTR updates itself every day, so that is what
an installed MacTR shows. No Mac was available, so there are no frames of 1.3.24
itself.

The Claude Code and Codex panels are not part of this comparison, because MacTR has
none. They use its colors, type and shapes. Without them, or in any other order,
the original panels stay as they are.

The image was drawn from demo data, some of it random. `src/demo.rs` holds the
same data; the random part (core loads, chart bars, time) was read off the image.
The tests in `tests/visual.rs` draw a frame from it and compare them.

| | |
|---|---|
| Comparable part of the frame | 74.5 % |
| Pixels that are identical | 87.5 % |
| Pixels within 2 of 255 levels | 96.3 % |
| Pixels off by more than 64 levels | 0.4 % |
| Structural similarity (1 is identical) | 0.991 |
| The same at half size | 0.994 |

Everything except text is in the right place to the pixel: panels, gauges, bars,
charts and dividers have the exact colors, and differ by at most 32 levels where
the edges of curves are antialiased.

The other 25.5 % changed between 1.3.0 and 1.3.24: core bars, GPU memory, the
place of the network chart, the swap chart, right-aligned values and "MacTR
Process Load". These follow the source code and use the same drawing functions,
but no image confirms them. `CHANGED` in `tests/visual.rs` lists the areas.

## On the panel

Checked by eye on 2026-12-25 with `linuxtr test-pattern`, on a panel that reports
model 65, revision 5: the top and bottom rows are visible, so the panel shows all
480 rows, not 462 as some projects assume for this model. The rightmost column is
not visible, although it is in the frame. MacTR draws nothing but background
within 14 pixels of the edges. The dashboard looked the same as on the Mac that
showed it before.

## Known differences

- **Fonts.** MacTR uses San Francisco, which Apple licenses only for software on
  its own systems. Here it is Inter. Size, weight, letter spacing and thickness
  are fitted for each text style to the reference image and to one of m1ng-li's
  version of MacTR, so that text starts, ends and weighs the same to within about
  a pixel. The shapes of some characters still differ slightly, for example `1`,
  `%`, `C` and `G`. This causes nearly all the differences in the table.
- **Styles without a sample.** The text sizes 11, 12, 17 semibold, 19 medium and
  semibold, 22 regular and 24 regular appear in neither image. They are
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
- **Other scripts.** Inter has Latin, Greek and Cyrillic letters. Others, for
  example in the name of a second drive, show as boxes.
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
