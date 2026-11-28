import mygoose from "../build/toolkit";
import monitor from "../build/toolkit/apps/monitor";
import mygoose_graphics from "../build/toolkit/extras/graphics";
import mygoose_images from "../build/toolkit/extras/images";
import mygoose_charts from "../build/toolkit/extras/charts";
import mygoose_window from "../build/toolkit/extras/window";
import native from "../native";
import std;
import os;
import .state;
import .dashboard;
import .operations;
import .window;

fn save_preferences(s: App&) {
    let bits: i32 = (if s.light { 4 } else { 0 }) + (if s.slow { 2 } else { 0 }) + (if s.collapsed { 1 } else { 0 }) + (if s.fahrenheit { 8 } else { 0 }) + (if s.blue { 16 } else { 0 }) + (if s.system_theme { 32 } else { 0 }) + (if s.quiet { 64 } else { 0 }) + (if s.logging { 128 } else { 0 });
    s.prefs_error = tune::gt_save(bits) != 1;
}
fn attribute(c: mygoose::Context&, label: const u8[:], path: const u8[:]) {
    var buffer: u8[320] = [0; 320];
    let n = tune::gt_read(path, buffer);
    mygoose::row(c, mygoose::Box { gap: 12.0 }) {
        mygoose::text(c, label, mygoose::TextOptions { width: 180.0, color: c.theme.muted });
        if n > 0 { mygoose::text(c, buffer[..n]); } else { mygoose::text(c, "Unavailable"); }
    };
}
fn inventory(s: App&, c: mygoose::Context&, kind: i32, width: f32) {
    let count = tune::gt_count();
    if s.scanned != kind && count >= 0 {
        if tune::gt_scan(kind) { s.scanned = kind; s.offset = 0; s.filter = mygoose::TextInput {}; }
        else { mygoose::text(c, "Cannot start hardware scan"); }
        return;
    }
    if kind == 1 { mygoose::text(c, "Filter by vm., kernel.sched, net., fs., or a parameter name."); }
    if count < 0 { mygoose::text(c, "Reading Linux interfaces…"); return; }
    mygoose::row(c, mygoose::Box { gap: 10.0, align: 1 }) {
        if mygoose::text_input(c, s.filter, mygoose::InputOptions { placeholder: "Filter readings", width: min(280.0, width - 115.0), key: "inventory-search" }) { s.offset = 0; }
        if mygoose::button(c, "Refresh") { s.scanned = -1; }
    };
    var matches: i32 = 0;
    let label_width = width * 0.64;
    mygoose::column(c, mygoose::Box { width: width, gap: 1.0, background: c.theme.surface, radius: 12.0, clip: true }) {
        mygoose::row(c, mygoose::Box { padding: 12.0, gap: 12.0 }) {
            mygoose::text(c, if kind == 5 { "Service status" } else { "Interface" }, mygoose::TextOptions { bold: true, width: label_width });
            if kind != 5 { mygoose::text(c, "Reading", mygoose::TextOptions { bold: true }); }
        };
        for i: i32 in count {
            var bytes: u8[384] = [0; 384];
            let n = tune::gt_row(i, s.filter.bytes, bytes);
            if n > 0 {
                if matches >= s.offset && matches < s.offset + 12 {
                    var split: i64 = 0;
                    while split + 4 <= n && bytes[split..split + 4] != "    " { split += 1; }
                    let paired = kind != 5 && split + 4 <= n;
                    mygoose::row(c, mygoose::Box { width: width, padding: 12.0, gap: 12.0, clip: true, background: if matches % 2 == 0 { c.theme.hover } else { c.theme.surface } }) {
                        if paired {
                            mygoose::column(c, mygoose::Box { width: label_width, clip: true }) {
                                mygoose::text(c, bytes[..split], mygoose::TextOptions { size: 12.0, color: c.theme.muted });
                            };
                            mygoose::text(c, bytes[split + 4..n], mygoose::TextOptions { size: 13.0 });
                        } else { mygoose::text(c, bytes[..n]); }
                    };
                }
                matches += 1;
            }
        }
    };
    if matches == 0 { mygoose::text(c, "No matching interfaces"); }
    if tune::gt_truncated() { mygoose::text(c, "Showing the first 4096 attributes"); }
    if s.offset > 0 && mygoose::button(c, "Previous") { s.offset -= 12; }
    if matches > s.offset + 12 && mygoose::button(c, "Next") { s.offset += 12; }
}
fn view(s: App&, c: mygoose::Context&) {
    c.theme = mygoose::Theme { accent: 0xe4e4e7, accent_text: 0x18181b };
    if (s.system_theme && s.system_light) || (!s.system_theme && s.light) { c.theme = mygoose::light_theme(); c.theme.accent = 0x3f3f46; }
    if s.blue { c.theme.accent = if c.theme.background == 0xffffff { 0x34648c } else { 0x9bbede }; }
    if s.benchmarking { s.bench_len = tune::gt_bench_result(s.bench_text); s.benchmarking = s.bench_len == 0; }
    if s.job_state == 1 { s.job_state = tune::gt_command_poll(); if s.job_state < 0 { s.confirm_job = false; } if s.job_state != 1 && s.logging { s.log_error = tune::gt_log(2, s.job_state) != 1; } }
    if s.result == 1 { s.result = tune::gt_progress(); if s.result == 2 && !s.quiet { s.toast_until = mygoose::mg_clock_ns() + 4000000000; } if s.result != 1 && s.logging { s.log_error = tune::gt_log(1, s.result) != 1; } }
    var tooltip: i32 = -1;
    let sidebar = mygoose::animate(c, "sidebar-width", if s.collapsed { 64.0 } else { 198.0 });
    let width = max(290.0, c.width - sidebar - 32.0);
    let now = mygoose::mg_clock_ns();
    let sample = tune::gt_sampler_take();
    if sample == 1 {
        s.sampled = true;
        for i: i32 in 6 { s.readings[i] = tune::gt_live_sensor(i); }
        if s.game_active && mygoose::mon_history_count() > 0 { s.game_cpu += mygoose::mon_value(0); s.game_samples += 1; }
    }
    if sample < 0 { s.sample_error = true; }
    if s.last == 0 || now - s.last >= (if s.slow { 3000000000 } else { 1000000000 }) {
        if !tune::gt_sampler_request(s.monitor.page == 2) { s.sample_error = true; }

        s.last = now;
    }
    mygoose::row(c, mygoose::Box { fill: true, align: 3 }) {
        mygoose::column(c, mygoose::Box { width: sidebar, padding: 8.0, gap: 2.0, background: c.theme.surface }) {
            let inner = sidebar - 25.0;
            mygoose::row(c, mygoose::Box { width: inner, height: 40.0, padding: 5.0, align: 1 }) {
                if !s.collapsed { mygoose::text(c, "GooseTune", mygoose::TextOptions { size: 15.0, bold: true, width: inner - 40.0 }); }
                if mygoose::button(c, if s.collapsed { "»" } else { "«" }, mygoose::ButtonOptions { key: "collapse", width: 28.0, style: mygoose::ButtonStyle { flat: true, color: c.theme.muted } }) { s.collapsed = !s.collapsed; save_preferences(s); }
            };
            let navigation = mygoose::begin_scroll_area(c, s.navigation, mygoose::Box { width: sidebar - 16.0, height: max(80.0, c.height - 60.0) }, mygoose::ScrollAreaOptions { key: "navigation", gap: 2.0 });
            // Groups: Monitor 0-6, Tune 7-11, Inspect 12-18, Tools 19-21, then Settings. Only Monitor has distinct icons, so only it shows when collapsed.
            let order: i32[23] = [0,1,2,3,4,5,6, 9,19,18,22,20, 7,14,12,13,11,8,16, 15,17,21, 10];
            for index: i32 in 23 {
                if !s.collapsed || index < 7 {
                    if !s.collapsed && (index == 0 || index == 7 || index == 12 || index == 19) {
                        let heading = if index == 0 { "Monitor" } else if index == 7 { "Tune" } else if index == 12 { "Inspect" } else { "Tools" };
                        mygoose::row(c, mygoose::Box { width: inner, height: if index == 0 { 30.0 } else { 34.0 }, padding: 5.0, align: 2 }) { mygoose::text(c, heading, mygoose::TextOptions { size: 11.0, bold: true, color: c.theme.muted }); };
                    }
                    if !s.collapsed && index == 22 { mygoose::divider(c); }
                    let i = order[index];
                    let name = pages[i];
                    let selected = s.monitor.page == i;
                    let clicked = mygoose::button_content(c, mygoose::Box { width: inner, height: 30.0, padding: 5.0, clip: true }, mygoose::ButtonOptions { key: name, selected: selected, style: mygoose::ButtonStyle { flat: true, selected: c.theme.pressed, align: 0 } }) { node =>
                        if s.collapsed && (c.hot == c.nodes[node].id || c.focus == c.nodes[node].id) { tooltip = i; }
                        mygoose::row(c, mygoose::Box { gap: 10.0, align: 1 }) {
                            if index < 7 { mygoose::monitor_icon(c, i, if selected { c.theme.accent } else { c.theme.muted }, 17.0); }
                            if !s.collapsed { mygoose::text(c, name, mygoose::TextOptions { size: 13.0, bold: selected, color: if selected { c.theme.text } else { c.theme.muted } }); }
                        };
                    };
                    if clicked { s.monitor.page = i; s.confirm_job = false; s.confirm = -1; s.kernel_preview = false; }
                }
            }
            if s.collapsed {
                mygoose::divider(c);
                if mygoose::button(c, "⋯", mygoose::ButtonOptions { key: "expand-tools", width: inner, style: mygoose::ButtonStyle { flat: true, color: c.theme.muted } }) { s.collapsed = false; save_preferences(s); }
            }
            mygoose::end_scroll_area(c, s.navigation, navigation);
        };
        mygoose::column(c, mygoose::Box { width: width + 32.0, padding: 16.0, gap: 12.0 }) {
            mygoose::row(c, mygoose::Box { gap: 12.0, align: 1 }) {
                mygoose::text(c, pages[s.monitor.page], mygoose::TextOptions { size: 26.0, bold: true });
                if tooltip >= 0 {
                    mygoose::column(c, mygoose::Box { padding: 5.0, radius: 5.0, background: c.theme.hover }) { mygoose::text(c, pages[tooltip]); };
                }
                if now < s.toast_until {
                    mygoose::column(c, mygoose::Box { padding: 6.0, radius: 6.0, background: c.theme.surface }) { mygoose::text(c, "Change saved", mygoose::TextOptions { color: c.theme.accent }); };
                }
            };
            if (s.monitor.page == 9 || s.monitor.page == 18) && s.result < 0 {
                var error: u8[512] = [0; 512]; let length = tune::gt_error(error);
                if length > 0 { mygoose::text(c, error[..length]); }
            }
            if s.monitor.page <= 7 && (s.sample_error || !s.sampled) {
                mygoose::text(c, if s.sample_error { "System sampler unavailable" } else { "Reading system counters…" });
            } else { match s.monitor.page {
                0 => { overview(s, c, width); },
                1 => {
                    if s.monitor.selected > 0 && mygoose::mon_find_process(s.monitor.selected, s.monitor.selected_birth) >= 0 {
                        let priority = tune::gt_nice(s.monitor.selected);
                        if priority != -100 { mygoose::row(c, mygoose::Box { gap: 8.0 }) { mygoose::text(c, "Selected task nice value"); mygoose::monitor_number(c, priority); }; }
                    }
                    mygoose::monitor_search(s.monitor, c, 240.0); mygoose::monitor_processes(s.monitor, c, width); },
                2 => {
                    attribute(c, "CPU0 scaling driver", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver");
                    attribute(c, "Governor", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor");
                    attribute(c, "Available governors", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_available_governors");
                    mygoose::monitor_cpu(s.monitor, c, width);
                },
                3 => {
                    let labels: const u8[:][5] = ["Swap used", "Swap capacity", "Buffers", "Huge pages", "Free huge pages"];
                    mygoose::row(c, mygoose::Box { gap: 16.0 }) {
                        for i: i32 in 5 {
                            mygoose::column(c, mygoose::Box { gap: 4.0 }) {
                                mygoose::text(c, labels[i]);
                                if tune::gt_live_metric(i) >= 0.0 { mygoose::monitor_number(c, tune::gt_live_metric(i), if i < 3 { 1 } else { 0 }); }
                                else { mygoose::text(c, "Unavailable"); }
                            };
                        }
                    };
                    attribute(c, "Swappiness", "/proc/sys/vm/swappiness"); attribute(c, "Transparent huge pages", "/sys/kernel/mm/transparent_hugepage/enabled"); mygoose::monitor_memory(s.monitor, c, width); },
                4 => { inventory(s, c, 0, width); },
                5 => {
                    mygoose::row(c, mygoose::Box { gap: 8.0 }) { mygoose::text(c, "Busiest physical disk"); reading(c, tune::gt_live_rate(2), 3); };
                    mygoose::monitor_detail(s.monitor, c, width);
                },
                6 => { attribute(c, "TCP congestion control", "/proc/sys/net/ipv4/tcp_congestion_control"); mygoose::monitor_detail(s.monitor, c, width); },
                7 => {
                    mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) {
                        mygoose::text(c, "GooseTune 0.1.0", mygoose::TextOptions { bold: true });
                        mygoose::text(c, mygoose::mon_info(0)); mygoose::text(c, mygoose::mon_info(1)); mygoose::text(c, mygoose::mon_info(2));
                        if s.distro_len > 0 { mygoose::text(c, s.distro[..s.distro_len]); }
                        if s.desktop_len > 0 { mygoose::text(c, s.desktop[..s.desktop_len]); }
                        mygoose::text(c, "Uptime"); mygoose::monitor_number(c, mygoose::mon_value(17), 4);
                        attribute(c, "Platform profile", "/sys/firmware/acpi/platform_profile");
                    };
                },
                8 => {
                    mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) {
                        mygoose::text(c, "Resource pressure", mygoose::TextOptions { size: 18.0, bold: true });
                        mygoose::row(c, mygoose::Box { gap: 8.0 }) { mygoose::text(c, "Swap in"); reading(c, tune::gt_live_rate(0), 2); mygoose::text(c, "Swap out"); reading(c, tune::gt_live_rate(1), 2); };
                        attribute(c, "CPU0 throttle events", "/sys/devices/system/cpu/cpu0/thermal_throttle/core_throttle_count");
                        mygoose::text(c, "Percentage of time at least one task waited over 10, 60 and 300 seconds.");
                        if tune::gt_live_metric(5) > 0.0 { mygoose::text(c, "Runnable tasks waited for CPU. Inspect CPU-heavy processes before adjusting priorities."); }
                        if tune::gt_live_metric(6) > 0.0 { mygoose::text(c, "Tasks stalled on memory. Inspect large working sets. Closing applications can discard session state."); }
                        if tune::gt_live_metric(7) > 0.0 { mygoose::text(c, "Tasks waited for I/O. Consider moving bulk transfers outside latency-sensitive work."); }
                        attribute(c, "CPU", "/proc/pressure/cpu"); attribute(c, "Memory", "/proc/pressure/memory"); attribute(c, "Storage", "/proc/pressure/io");
                    };
                },
                9 => {
                    mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) {
                        mygoose::text(c, "Temporary CPU governor");
                        mygoose::text(c, "Changes scaling_governor on every policy offering the selected value.");
                        mygoose::text(c, "Performance favors higher clocks. Power saver behavior depends on the scaling driver.");
                        attribute(c, "CPU0 current governor", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor");
                        let actions: const u8[:][3] = ["Apply powersave", "Apply performance", "Restore last change"];
                        if s.nixos {
                            mygoose::text(c, "Declare a governor in your NixOS configuration.");
                            mygoose::text(c, "powerManagement.cpuFreqGovernor = \"powersave\";");
                            mygoose::text(c, "Use a value supported by the target CPU policies.");
                        } else if s.confirm >= 0 {
                            mygoose::text(c, actions[s.confirm], mygoose::TextOptions { bold: true });
                            if mygoose::button(c, "Confirm and authorize", mygoose::ButtonOptions { primary: true }) { s.result = tune::gt_apply(s.confirm); s.confirm = -1; }
                            if mygoose::button(c, "Cancel") { s.confirm = -1; }
                        } else if s.result != 1 {
                            for i: i32 in 3 { if mygoose::button(c, actions[i]) { s.confirm = i; } }
                        }
                        if s.result != 0 && (!s.quiet || s.result != 2) { mygoose::text(c, match s.result { 1 => "Waiting for authorization or completion…", 2 => "Change completed", -2 => "Authorization declined or unavailable", _ => "Change failed. Check helper installation and terminal diagnostics." }); }
                    };
                },
                19, 20, 21, 22 => { mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) { commands_page(s, c); }; },
                18 => {
                    mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) {
                        let keys: const u8[:][3] = ["vm.swappiness", "vm.vfs_cache_pressure", "Restore last kernel change"];
                        let paths: const u8[:][2] = ["/proc/sys/vm/swappiness", "/proc/sys/vm.vfs_cache_pressure"];
                        if !s.kernel_preview && s.result != 1 {
                            for i: i32 in 3 { if mygoose::button(c, keys[i], mygoose::ButtonOptions { selected: i == s.kernel_key }) { s.kernel_key = i; } }
                        }
                        if s.kernel_key < 2 {
                            attribute(c, keys[s.kernel_key], paths[s.kernel_key]);
                            mygoose::text(c, if s.kernel_key == 0 { "0–200. Higher values favor swapping. Costs depend on swap and filesystem latency." } else { "Editor range 0–100. Lower values retain filesystem metadata longer at the expense of other memory." });
                            if !s.kernel_preview {
                                mygoose::text_input(c, s.kernel_value, mygoose::InputOptions { placeholder: "New integer value", key: "sysctl-value", width: 170.0 });
                                if mygoose::button(c, if s.persistent { "Persistent configuration" } else { "Temporary until reboot" }) { s.persistent = !s.persistent; }
                            }
                        }
                        if s.kernel_preview {
                            mygoose::text(c, keys[s.kernel_key]);
                            if s.kernel_key < 2 { mygoose::text(c, "Proposed value"); mygoose::text(c, s.kernel_value.bytes); mygoose::text(c, if s.persistent { "Write a dedicated file in /etc/sysctl.d" } else { "Apply to the running kernel" }); }
                            if s.nixos && s.kernel_key < 2 {
                                var snippet: u8[..160] = []; snippet.append("boot.kernel.sysctl.\""); snippet.append(keys[s.kernel_key]); snippet.append("\" = "); snippet.append(s.kernel_value.bytes); snippet.append(";");
                                mygoose::text(c, snippet);
                                if mygoose::button(c, "Copy NixOS setting") { mygoose::mg_clipboard_set(snippet); }
                            } else if !s.nixos && mygoose::button(c, "Confirm and authorize", mygoose::ButtonOptions { primary: true }) { s.result = tune::gt_sysctl(s.kernel_key, s.kernel_value.bytes, s.persistent); s.kernel_preview = false; }
                            if mygoose::button(c, "Cancel") { s.kernel_preview = false; }
                        } else if !tune::gt_valid_sysctl(s.kernel_key, s.kernel_value.bytes) { mygoose::text(c, "Enter an integer within the displayed range"); } else if s.result != 1 && mygoose::button(c, "Preview change") { s.kernel_preview = true; }
                        if s.result != 0 && (!s.quiet || s.result != 2) { mygoose::text(c, match s.result { 1 => "Awaiting authorization or completion", 2 => "Change completed", -2 => "Authorization declined or unavailable", _ => "Change failed. Check value, helper installation and terminal diagnostics." }); }
                    };
                },
                16 => { inventory(s, c, 5, width); },
                17 => {
                    mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) {
                        mygoose::text(c, "Gaming session measurements", mygoose::TextOptions { bold: true });
                        mygoose::text(c, "Measures whole-system CPU load during your session, including other applications.");
                        if s.game_active {
                            if mygoose::button(c, "Finish session") { s.game_end = now; s.game_active = false; }
                        } else if mygoose::button(c, "Start session") {
                            if s.game_samples > 0 { s.previous_cpu = s.game_cpu / s.game_samples; }
                            s.game_active = true; s.game_start = now; s.game_end = now; s.game_cpu = 0.0; s.game_samples = 0;
                        }
                        if s.game_start > 0 {
                            mygoose::text(c, "Elapsed seconds");
                            mygoose::monitor_number(c, ((if s.game_active { now } else { s.game_end }) - s.game_start) / 1000000000);
                        }
                        if s.game_samples > 0 { mygoose::text(c, "Average CPU utilization"); mygoose::monitor_number(c, s.game_cpu / s.game_samples, 3); }
                        if s.previous_cpu >= 0.0 { mygoose::text(c, "Previous session average"); mygoose::monitor_number(c, s.previous_cpu, 3); }
                    };
                },
                15 => {
                    mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) {
                        let workloads: const u8[:][4] = ["Integer arithmetic", "Cached memory copy", "Temporary storage write", "Timer responsiveness"];
                        mygoose::text(c, "One worker. Up to 16 MiB of temporary storage. Compare runs under similar load.");
                        mygoose::text(c, "Storage includes a final sync. Timer delay measures scheduling jitter.");
                        if s.benchmarking {
                            mygoose::text(c, workloads[s.bench_kind]);
                            if mygoose::button(c, "Cancel benchmark") { tune::gt_cancel(); }
                        } else {
                            for i: i32 in 4 { if mygoose::button(c, workloads[i]) { s.bench_kind = i; s.benchmarking = tune::gt_bench(i) == 1; s.bench_len = if s.benchmarking { 0 } else { -1 }; } }
                            if s.bench_len > 0 { mygoose::text(c, workloads[s.bench_kind]); mygoose::text(c, s.bench_text[..s.bench_len]); }
                            if s.bench_len < 0 { mygoose::text(c, "Cannot start benchmark"); }
                        }
                    };
                },
                11, 12, 13, 14 => { inventory(s, c, s.monitor.page - 10, width); },
                _ => {
                    mygoose::column(c, mygoose::Box { width: width, gap: 12.0, padding: 20.0, background: c.theme.surface, radius: 14.0, clip: true }) {
                        if s.log_error { mygoose::text(c, "Cannot write the diagnostic log"); }
                        if s.prefs_error { mygoose::text(c, "Could not read or save preferences"); }
                        mygoose::text_input(c, s.settings_query, mygoose::InputOptions { placeholder: "Search settings", key: "settings-query" });
                        let labels: const u8[:][7] = ["Theme", "Refresh interval", "Temperature units", "Accent color", "Success notifications", "Sidebar", "Diagnostic logging"];
                        var found = false;
                        for i: i32 in 7 {
                            if tune::gt_matches(labels[i], s.settings_query.bytes) {
                                found = true;
                                mygoose::row(c, mygoose::Box { gap: 10.0 }) {
                                    mygoose::text(c, labels[i], mygoose::TextOptions { width: 160.0 });
                                    let value = match i { 0 => if s.system_theme { "System" } else if s.light { "Light" } else { "Dark" }, 1 => if s.slow { "3 seconds" } else { "1 second" }, 2 => if s.fahrenheit { "Fahrenheit" } else { "Celsius" }, 3 => if s.blue { "Blue" } else { "Neutral" }, 4 => if s.quiet { "Off" } else { "On" }, 5 => if s.collapsed { "Collapsed" } else { "Expanded" }, _ => if s.logging { "Enabled" } else { "Disabled" } };
                                    if mygoose::button(c, value, mygoose::ButtonOptions { key: labels[i] }) {
                                        match i {
                                            0 => { if s.system_theme { s.system_theme = false; s.light = false; } else if s.light { s.system_theme = true; } else { s.light = true; } },
                                            1 => { s.slow = !s.slow; }, 2 => { s.fahrenheit = !s.fahrenheit; }, 3 => { s.blue = !s.blue; }, 4 => { s.quiet = !s.quiet; }, 5 => { s.collapsed = !s.collapsed; }, _ => { s.logging = !s.logging; if s.logging { s.log_error = tune::gt_log(0, 0) != 1; } },
                                        }
                                        save_preferences(s);
                                    }
                                };
                            }
                        }
                        if !found { mygoose::text(c, "No matching settings"); }
                    };
                },
            } }
        };
    };
    mygoose::monitor_process_menu(s.monitor, c);
}
fn main() {
    if tune::gt_root() { print("Run GooseTune as an unprivileged user."); return; }
    var s = App {};
    s.sample_error = !tune::gt_sampler_open();
    if !s.sample_error { s.sample_error = !tune::gt_sampler_request(false); }
    s.distro_len = tune::gt_identity(0, s.distro); s.desktop_len = tune::gt_identity(1, s.desktop);
    let bits = tune::gt_load();
    s.nixos = tune::gt_nixos(); s.system_light = tune::gt_system_light();
    s.prefs_error = bits < 0;
    if bits >= 0 { s.collapsed = (bits & 1) != 0; s.slow = (bits & 2) != 0; s.light = (bits & 4) != 0; s.fahrenheit = (bits & 8) != 0; s.blue = (bits & 16) != 0; s.system_theme = (bits & 32) != 0; s.quiet = (bits & 64) != 0; s.logging = (bits & 128) != 0; }
    desktop(s);
    tune::gt_sampler_close(); tune::gt_bench_stop(); tune::gt_stop(); mygoose::mon_icons_close(); mygoose::mon_close();
}
