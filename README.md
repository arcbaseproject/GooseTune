<p align="center"><img src="assets/goosetune.svg" width="96" alt="GooseTune icon"></p>

<h1 align="center">GooseTune</h1>

<p align="center">A native Linux performance monitor with CPU governor controls you can undo.</p>

GooseTune shows what your machine is doing and lets you change CPU governors, kernel settings and device attributes for a while, then put them back. Version 0.1.0 is a development build. It runs on Void Linux x86-64 under X11. MyGoose draws with X11, so a Wayland session needs XWayland.

- [Build and run](#build-and-run)
- [Pages](#pages)
- [Governor controls](#governor-controls)
- [Custom profiles](#custom-profiles)
- [Kernel settings and diagnostics](#kernel-settings-and-diagnostics)
- [Device settings and history](#device-settings-and-history)
- [Settings](#settings)
- [Tests and measurements](#tests-and-measurements)
- [Packaging](#packaging)
- [Status](#status)
- [License](#license)

## Build and run

You need Goose Lang v2026.4 (the compiler from aardappel/goose), a C compiler, CMake, pkg-config, and development headers for X11, Pango and Cairo. The build links MyGoose and its activity-monitor components.

```sh
git clone https://github.com/akeit0/mygoose "$HOME/mygoose"
git -C "$HOME/mygoose" checkout 1a2e0c858ce6e5634b6f2c33733d134f00ebd00a
make
./build/goosetune
make test
```

Set `MYGOOSE_DIR` to point at another MyGoose checkout. The build reads local source and an offline Goose package cache. Start `./goosetune` from the checkout or run the binary in `build/`.

## Pages

| Page | What it shows |
|---|---|
| Overview, Processor, Memory, Storage, Network | Sampled counters with bounded histories. Overview samples the first DRM adapter. |
| Processes | Search, sort and inspect. The upstream sampler handles up to 4,096 processes and 128 logical CPUs. |
| Sensors, Graphics, Interfaces, Block devices, Kernel | Searchable snapshots of discovered attributes. Press refresh to update them. |
| Diagnostics | Kernel pressure averages. |
| Services | Status from systemd or OpenRC, through a bounded external command. Runit status is not supported. |
| Gaming | Average system CPU use between start and finish, next to your previous session. |
| Benchmarks | Integer throughput, cached memory copies, one temporary-file write with sync, and timer wake-up delay. |

Kernel values keep the units their files use: kHz for `scaling_cur_freq`, millidegrees Celsius for hwmon temperature inputs, microwatts for power averages. GPU readings depend on which DRM attributes your driver exports. Graphics lists every matching attribute for all devices.

Session comparisons last until you close the app. Benchmark results persist across launches. Background load, cache state, the temporary filesystem and scheduling all move the numbers. A slow filesystem sync can delay cancelling a benchmark.

An unprivileged child process samples core counters, processes, swap activity, storage rates and sensors. It passes bounded snapshots to the GUI over shared memory, and the GUI polls without blocking. Background workers handle inventory, services and benchmarks. Closing the window stops the sampler.

## Governor controls

Install Python 3, pkexec and a graphical Polkit authentication agent. After building, install the app, policy and helper:

```sh
sudo make install                              # system install
make DESTDIR="$PWD/build/stage" install        # staged install for packaging
sudo make uninstall                            # remove program files
```

Uninstall keeps your preferences and the system change history.

The GUI refuses to run as root. On the Governor page, you confirm before GooseTune runs a fixed pkexec command. The helper accepts `restore` or one of five allowlisted governor names. It finds each kernel cpufreq policy, checks which governors it offers, skips policies that lack the requested one, and records the original values before it writes anything.

The helper serializes transactions with `flock` and writes its journal atomically to `/var/lib/goosetune/history.json`. Restore works until the next reboot. If something outside GooseTune changed a governor in the meantime, restore stops and leaves the journal for you to inspect.

Process actions come from MyGoose. They run with your own permissions and stay out of the governor journal.

On NixOS the helper declines imperative governor writes. Set a declarative option such as `powerManagement.cpuFreqGovernor = "powersave";` when every target policy supports that governor. The flake installs the desktop monitor.

## Custom profiles

`goosetune-profile` manages named governor profiles without root. `list` shows the built-ins and your own:

| Built-in | Governor |
|---|---|
| Power Saver | powersave |
| Balanced | schedutil |
| Gaming | performance |
| Performance | performance |

A profile applies only to policies that offer its governor. GooseTune stores profiles as JSON in its config directory. The helper receives a validated governor name and never sees an imported filename.

```sh
goosetune-profile duplicate Balanced Capture
goosetune-profile edit Capture performance
goosetune-profile preview Capture
goosetune-profile export Capture capture.json
goosetune-profile apply Capture
```

`create NAME GOVERNOR` makes a new profile. `import FILE` imports one under the name stored in the file. `export` refuses to overwrite an existing file. `restore-policy policy0` restores a single governor. The Governor page restores the last applied transaction.

## Kernel settings and diagnostics

Kernel tuning previews temporary or persistent changes to `vm.swappiness` and `vm.vfs_cache_pressure`. A persistent change writes one ownership-marked file per key under `/etc/sysctl.d`. Before reverting, restore checks both the live value and the file contents. The editor caps cache pressure at 100 and declines a transaction when the current value is higher. The kernel journal lives in `/var/lib/goosetune/kernel/`.

`goosetune-diagnostics providers` lists the optional tools it found. The other subcommands:

| Subcommand | Purpose |
|---|---|
| `startup` | Per-service boot time (systemd) or the boot service list (OpenRC) |
| `trim` | Discard support per disk and the `fstrim.timer` schedule |
| `connections` | Socket summary from `ss -s` |
| `filesystems` | Mounts with size, used and free space |
| `health DEVICE` | SMART health (needs device permissions) |
| `graphics` | NVIDIA name, driver, use, memory, temperature, clock and power |
| `latency HOST` | Four pings to HOST |
| `gamemode` | Feral GameMode status |
| `play [--nice N] -- GAME [ARGS...]` | Launch a game through GameMode, with an optional extra nice value |

Service and diagnostic queries run without root.

## Device settings and history

`goosetune-device inspect SETTING DEVICE` shows a live value, the values you can pick and their trade-offs. Supported settings: `epp policy0`, `scheduler DISK`, `thp system`, `congestion system`.

```sh
goosetune-device apply SETTING DEVICE VALUE   # asks before authorization, changes one attribute
goosetune-device restore                      # reverts the last device transaction this boot
goosetune-device history                      # prints all three journals
goosetune-device backup NEW_FILE              # exports original values, targets and timestamps
```

`backup` writes a new private JSON file. The Profiles, History, System tools and Device tuning pages run these commands with previews and an output viewer.

## Settings

GooseTune saves the refresh interval, sidebar state, theme, accent color, temperature units and notification choice in `$XDG_CONFIG_HOME/goosetune/preferences` (default `~/.config/goosetune`). Benchmark comparisons keep the previous good result under `$XDG_STATE_HOME/goosetune`.

```sh
goosetune-settings export NEW_FILE
goosetune-settings import FILE
```

The System theme reads `GTK_THEME` or `COLORFGBG` at launch and falls back to dark. Some upstream charts and cards keep a fixed dark style. Diagnostic logging is off until you turn it on, and its size is bounded.

## Tests and measurements

`scripts/test` runs fixture-backed transaction and preference tests and renders all 23 pages headless. The tests never change host tuning.

`scripts/measure` reports idle CPU and RSS from an X11 session. Results from one development host:

| Measurement | Result |
|---|---|
| Hidden X11 window, 10 s, sampler included | 0.80% of one core |
| Proportional memory, both processes | 20,154 KiB |
| GUI RSS / sampler RSS (shared pages included) | 30,752 KiB / 3,616 KiB |
| Headless launch, dashboard image dump, exit | 49.2 ms, 19,488 KiB peak RSS |

Expect different numbers on your machine.

## Packaging

`scripts/dist` builds a source archive with the pinned MyGoose tree from local Git objects. Draft recipes for Arch, Void, Debian and Fedora expect the Goose compiler on `PATH`. The Nix flake builds the compiler from source.

On Void, `scripts/package-void` builds a native XBPS archive from a staged install. The maintainer built and indexed that archive on the development host. The xbps-src template and the other recipes still need their own build runs.

## Status

Tested on Void: the make build, staged install and headless tests. Not certified yet: distribution package builds, other architectures, native Wayland, and root authorization on an installed desktop.

Still to do: full desktop theme integration, priority changes for any running process, better workload recommendations, more GPU providers and a full accessibility review. [TODO.md](TODO.md) tracks the details.

## License

MIT. See [LICENSE](LICENSE).
