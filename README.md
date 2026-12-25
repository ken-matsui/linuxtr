# linuxtr

[MacTR](https://github.com/beret21/MacTR)'s dashboard for the Thermalright Trofeo
Vision 9.16 LCD (USB `0416:5408`, 1920 × 480), on a Linux machine without a
desktop. One Rust program reads the metrics, draws the frames and sends them to
the panel. It runs as a systemd user service, needs neither X11 nor Wayland, no
root and no network.

There are two layouts:

- `monitor` (the default) is the original MacTR 1.3.24 by beret21: CPU, GPU,
  memory, disk and system.
- `agents` is [m1ng-li's version](https://github.com/m1ng-li/mac-thermalright-ai-monitor):
  CPU, Claude Code and Codex, and memory.

[docs/visual-parity.md](docs/visual-parity.md) says how close the picture is to
the originals, and lists every known difference.

## Install

Needs a Rust toolchain, `curl` and `python3`.

    scripts/install.sh

This builds the program, downloads fonts and sprites, installs everything below
the home directory, and starts the service now and at every boot. The first time,
it prints a `sudo` command for the udev rule, which lets your user (and nobody
else) open this one USB device.

| Path | Content |
|---|---|
| `~/.local/bin/linuxtr` | the program |
| `~/.local/share/linuxtr/` | fonts and sprites |
| `~/.config/linuxtr/config.toml` | settings, see [config.example.toml](config.example.toml) |
| `~/.config/systemd/user/linuxtr.service` | the service; `linuxtr.service.d/` keeps it on the efficiency cores of a hybrid CPU |
| `/etc/udev/rules.d/60-linuxtr.rules` | access to the panel |

To uninstall, run `systemctl --user disable --now linuxtr` and remove these files.

## Use

    systemctl --user status linuxtr      # is it running?
    systemctl --user restart linuxtr     # after changing the settings
    journalctl --user -u linuxtr         # connections and problems

    linuxtr probe                        # identify the panel
    linuxtr test-pattern                 # borders, corners and fine lines
    linuxtr telemetry                    # one reading of all metrics
    linuxtr snapshot frame.png           # the current frame, without the panel
    linuxtr snapshot frame.png --demo    # with MacTR's demo data

Only one program can use the panel, so stop the service before `probe` and
`test-pattern`.

The service reconnects by itself when the panel is unplugged, resets or stops
answering. It tries every two seconds, and logs each problem once.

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

The agents layout reads the logs that Claude Code and Codex write below
`~/.claude` and `~/.codex`. It opens them for reading only, never touches
`auth.json` or other credentials, and sends nothing anywhere: the service may not
even open a network socket. As in the original, today's Claude tokens include
cached input, but not the logs of subagents.

## Overhead

Measured on a Core i9 with 32 threads while builds kept all of them busy. There
was no quiet moment to measure without load.

| | `monitor` | `agents`, animated |
|---|---|---|
| CPU | 3.5 to 3.7 % of one efficiency core | about 28 % of one efficiency core |
| Memory of the service | 13 MiB | 19 MiB at most |
| Disk | nothing written | nothing written |
| USB | two frames of about 210 kB per second | up to 15 frames per second |

## Code

| File | Content |
|---|---|
| `src/main.rs` | commands and the loop of the service |
| `src/system.rs`, `gpu.rs`, `storage.rs`, `agents.rs` | read the metrics into a `Snapshot` (`snapshot.rs`) |
| `src/render.rs`, `render/monitor.rs`, `render/agents.rs` | draw a `Snapshot`; the same input always gives the same frame |
| `src/canvas.rs`, `color.rs` | shapes, images and blending as CoreGraphics does them |
| `src/text.rs`, `tuning.rs` | text in Inter and Noto Sans CJK, fitted to San Francisco and PingFang |
| `src/output.rs`, `usb.rs` | brightness, rotation, JPEG, and the panel's protocol |

The tests compare frames with the original images, which are downloaded first:

    scripts/fetch-assets.sh --reference
    cargo test --release

`examples/calibrate.rs` fits the fonts to the text in those images.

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

- [Inter](https://github.com/rsms/inter) 4.1 and
  [Noto Sans CJK](https://github.com/notofonts/noto-cjk) 2.004, both under the SIL
  Open Font License 1.1. Apple licenses San Francisco and PingFang only for
  software on its own systems.
- Pikachu (© Nintendo, Creatures, GAME FREAK) and Bongo Cat, which m1ng-li's
  version contains. They are for private use; do not redistribute them.
- The reference images of both versions of MacTR, for the tests.
