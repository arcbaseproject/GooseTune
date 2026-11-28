# Implementation and validation

- [x] Inspect the installed Goose compiler, MyGoose sources, examples, build manifests and Linux backend.
- [x] Build native dashboard, scrollable/collapsible navigation, searchable snapshots, process inspector and bounded graphs.
- [x] Implement CPU, memory, swap, block, network and DRM monitoring. Show unknown sensor values explicitly.
- [x] Add pressure and swap diagnostics, service queries, gaming session comparisons and four cancellable benchmarks.
- [x] Add confirmed governor and device controls, temporary/persistent kernel controls, transaction recovery and private journals.
- [x] Add governor profiles, individual policy restoration, history export and XDG settings interchange.
- [x] Add optional providers for NVIDIA, GameMode, TRIM capabilities, SMART, startup analysis and network diagnostics.
- [x] Test fixtures, UI rendering, provider failures, native sampler behavior, benchmark execution and serialization.
- [x] Build from an unpacked source archive, stage installation, validate desktop entry, build and index Void XBPS archive.
- [x] Move upstream sampling off the GUI thread and measure the dashboard and sampler together.
- [ ] Validate input latency on machines with thousands of processes.
- [ ] Add arbitrary running-process priority adjustment with stable identity guarantees. Current priority adjustment applies to game launch.
- [ ] Extend sysctl metadata beyond the curated tunables and add more platform-specific sensors.
- [ ] Validate native theme integration, assistive technology and installed authorization flows across desktops.
- [ ] Validate Arch, Fedora, Debian/Ubuntu, Gentoo and NixOS; test xbps-src independently of the native XBPS archive.
