# linuxtr

[MacTR](https://github.com/beret21/MacTR)'s dashboard for the Thermalright Trofeo
Vision 9.16 LCD (USB `0416:5408`, 1920 × 480), on a Linux machine without a
desktop. One Rust program reads the metrics, draws the frames and sends them to
the panel. It runs as a systemd user service, needs neither X11 nor Wayland, no
root and no network.

It shows the five panels of MacTR 1.3.24 by beret21: CPU, GPU, memory, disk and
system. Any of them can make room for a panel that MacTR does not have: Claude
Code and Codex, with limits, tokens and cost.

[docs/visual-parity.md](docs/visual-parity.md) says how close the picture is to
the original, and lists every known difference.

This is an unofficial port, not affiliated with MacTR or Thermalright.

## Install

Needs a Rust toolchain, `curl` and `python3`.

    scripts/install.sh

This builds the program, downloads the font, installs everything below the home
directory, and starts the service now and at every boot. The first time, it prints
a `sudo` command for the udev rule, which lets your user (and nobody else) open
this one USB device.

| Path | Content |
|---|---|
| `~/.local/bin/linuxtr` | the program |
| `~/.local/share/linuxtr/` | the font |
| `~/.config/linuxtr/config.toml` | settings, see [config.example.toml](config.example.toml) |
| `~/.config/systemd/user/linuxtr.service` | the service; `linuxtr.service.d/` keeps it on the efficiency cores of a hybrid CPU |
| `~/.config/systemd/user/linuxtr-usage.*` | the timer that reads what Claude Code and Codex have used |
| `~/.local/state/linuxtr/usage.json` | what it read last |
| `/etc/udev/rules.d/60-linuxtr.rules` | access to the panel |

To uninstall, run `systemctl --user disable --now linuxtr linuxtr-usage.timer` and
remove these files.

## Use

    systemctl --user status linuxtr      # is it running?
    systemctl --user restart linuxtr     # after changing the settings
    journalctl --user -u linuxtr         # connections and problems

    linuxtr probe                        # identify the panel
    linuxtr test-pattern                 # borders, corners and fine lines
    linuxtr telemetry                    # one reading of all metrics
    linuxtr snapshot frame.png           # the current frame, without the panel
    linuxtr snapshot frame.png --demo    # with MacTR's demo data
    linuxtr usage                        # update the limits, tokens and cost

Only one program can use the panel, so stop the service before `probe` and
`test-pattern`.

The service reconnects by itself when the panel is unplugged, resets or stops
answering. It tries every two seconds, and logs each problem once.

## Claude Code and Codex

Choose the panels in `config.toml`, from left to right:

    panels = ["cpu", "memory", "disk", "claude", "codex"]

Both panels show what [ClaudeBar](https://github.com/tddworks/ClaudeBar) shows on
a Mac:

| | Claude Code | Codex |
|---|---|---|
| Gauge | what is left of the first limit, with a white mark where even use would be by now | the same |
| Beside it | time until the reset, pace and forecast | the same |
| Rows | what is left of two more limits, or how many sessions work and wait | the same, or credits and saved limit resets |
| Figures | today's cost, tokens and working time | tokens of today, yesterday and the last 7 days |
| Chart | cost per day, 30 days | tokens per day, 30 days |

The pace is *running hot* if more than 5 points above even use, and *room to
spare* if more than 5 below. The plan's name makes room for the age of the limits
when they are more than an hour old.

- **Limits** come from the official programs, `claude -p /usage` and `codex
  app-server`. They must be installed and signed in. They use their own
  credentials; linuxtr reads none. This starts no conversation and uses no tokens.
- **Cost** is what the same requests would have cost at the prices of the
  [Claude API](https://platform.claude.com/docs/en/about-claude/pricing), not what
  you pay for a plan. The prices are in `src/usage.rs`; an unknown model counts as
  the newest of its family.
- **Tokens and working time** of Claude Code come from its logs in
  `~/.claude/projects`, including those of subagents. A pause of more than 30
  minutes is not working time. The logs are only read. Codex counts its tokens
  itself, for the whole account.

`linuxtr-usage.timer` does this every 15 minutes in a process of its own, and
only for the panels that are shown. To do it now, run
`systemctl --user start linuxtr-usage`.

## Metrics

Everything comes from `/proc` and `/sys`. CPU and memory are read every 0.5 s,
the rest every 2 s. Units are those of MacTR: GB of memory are 2³⁰ bytes, GB of
disk space and all rates are decimal.

| MacTR | Here |
|---|---|
| P and E cores | performance and efficiency threads (`/sys/devices/cpu_core`); without a hybrid CPU all are P |
| CPU load | time not spent idle or waiting for I/O; the gauge shows the mean of all threads |
| Temperature | package sensor of the CPU |
| Active | `Active` |
| Wired | what cannot be swapped or dropped: `Unevictable`, `SUnreclaim`, `KernelStack`, `PageTables`, `SecPageTables`, `Percpu` |
| Compressed | size of the zswap pool |
| Available | `MemAvailable` |
| Memory pressure (color) | orange: tasks waited for memory in 10 % of the last 10 s, or less than 10 % is available; red: all tasks waited that long, or less than 5 % is available |
| Swap size, in and out | swap on disk without what is still in the zswap pool; `pswpin` and `pswpout` |
| GPU Device | share of time in which an Intel GPU is not asleep (RC6) |
| GPU Renderer | time on the render engine, of the user's own programs |
| GPU Tiler | always 0: only Apple GPUs have one |
| GPU memory | resident and allocated memory of the user's own programs; buffers that two programs share count twice |
| GPU cores | hidden, as in MacTR when the number is unknown |
| Disk used and free | file system `/`; free is what users may fill, used is the rest |
| Disk I/O | all physical drives |
| Network | all physical interfaces, so that bridges and tunnels do not count twice |
| Battery | hidden without one, as in MacTR |
| "MacTR Process Load" | this program: CPU time, share of all CPU time in use, and memory of its own |

Nothing leaves the machine: the service may not even open a network socket. Only
the two programs that read the limits of Claude Code and Codex use the network,
if you show these panels.

## Overhead

Measured on a Core i9 with 32 threads while builds kept all of them busy. There
was no quiet moment to measure without load.

| | |
|---|---|
| CPU | 3.5 to 3.7 % of one efficiency core |
| Memory of the service | 13 MiB |
| Disk | nothing written |
| USB | two frames of about 210 kB per second |

The Claude Code and Codex panels cost the service nothing extra. What fills them
runs for about 4 seconds every 15 minutes and takes as much CPU time, most of it
for the two official programs. The first time it reads the logs of 30 days, which
took 10 seconds for 6 GB.

## Code

| File | Content |
|---|---|
| `src/main.rs` | commands and the loop of the service |
| `src/system.rs`, `gpu.rs`, `storage.rs` | read the metrics into a `Snapshot` (`snapshot.rs`) |
| `src/usage.rs` | reads what Claude Code and Codex have used |
| `src/render.rs`, `render/*.rs` | draw a `Snapshot`; the same input always gives the same frame |
| `src/canvas.rs`, `color.rs` | shapes, images and blending as CoreGraphics does them |
| `src/text.rs`, `tuning.rs` | text in Inter, fitted to San Francisco |
| `src/output.rs`, `usb.rs` | brightness, rotation, JPEG, and the panel's protocol |

The tests compare a frame with an image of the original, which is downloaded first:

    scripts/fetch-assets.sh --reference
    cargo test --release

## License

MIT, like MacTR; see [LICENSE](LICENSE). The layout, colors and sizes come from
MacTR's source code.

What the panel's protocol looks like is known from
[thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux),
[Open-Trofeo-LCD](https://github.com/Abigor-DIY/Open-Trofeo-LCD) and
[omarchy-trofeo](https://github.com/thedarkcr0w/omarchy-trofeo). These are under
the GPL 3; no code of theirs is in here.

Nothing below is part of this repository. `scripts/fetch-assets.sh` downloads it
from its publishers and checks it:

- [Inter](https://github.com/rsms/inter) 4.1, under the SIL Open Font License 1.1.
  Apple licenses San Francisco only for software on its own systems.
- The reference image of MacTR, for the tests.
