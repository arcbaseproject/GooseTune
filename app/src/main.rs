mod input;
mod jobs;
mod monitor;
mod sampler;
mod system;
mod ui;

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Application, Bounds, ClickEvent, ClipboardItem, Context, Entity, FocusHandle,
    KeyBinding, SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div,
    prelude::*, px, rgb, size,
};

use input::TextInput;
use jobs::{Bench, Commands, Privileged, Scan};
use monitor::Monitor;
use sampler::{History, Sampler, Snapshot};
use ui::{Theme, Tone, attribute, bold, button, card, col, reading, row, text};

actions!(goosetune, [FocusNext, FocusPrevious]);

const PAGES: [&str; 23] = [
    "Overview", "Processes", "Processor", "Memory", "Graphics", "Storage", "Network", "System", "Diagnostics",
    "Governor", "Settings", "Kernel", "Block devices", "Interfaces", "Sensors", "Benchmarks", "Services", "Gaming",
    "Kernel tuning", "Profiles", "History", "System tools", "Device tuning",
];
// Sidebar entries; each groups one or more pages, shown as tabs.
// NAV_PAGES[NAV_STARTS[e]..NAV_STARTS[e + 1]] belong to entry e.
const NAV_NAMES: [&str; 11] =
    ["Overview", "Processes", "Processor", "Memory", "Graphics", "Storage", "Network", "System", "Tuning", "Tools", "Settings"];
const NAV_SHORT: [&str; 11] = ["OV", "PS", "CPU", "MEM", "GPU", "DSK", "NET", "SYS", "TUN", "TLS", "SET"];
const NAV_PAGES: [usize; 23] = [0, 1, 2, 3, 4, 5, 12, 6, 13, 7, 14, 11, 16, 8, 9, 19, 18, 22, 20, 15, 17, 21, 10];
const NAV_STARTS: [usize; 12] = [0, 1, 2, 3, 4, 5, 7, 9, 14, 19, 22, 23];
// Sidebar group headings by purpose, at the first entry of each group; Settings sits apart at the bottom.
const NAV_GROUPS: [(usize, &str); 2] = [(0, "Monitor"), (8, "Control")];

fn nav_entry(page: usize) -> usize {
    let k = NAV_PAGES.iter().position(|&p| p == page).unwrap_or(0);
    (0..11).find(|&e| k < NAV_STARTS[e + 1]).unwrap_or(0)
}

/// Inventory scan kind shown on a page.
fn inventory_kind(page: usize) -> Option<usize> {
    match page {
        4 => Some(0),
        11..=14 => Some(page - 10),
        16 => Some(5),
        _ => None,
    }
}

/// A click handler that runs `f` on the app state and repaints.
pub fn click(
    cx: &mut Context<GooseTune>,
    f: impl Fn(&mut GooseTune, &mut Window, &mut Context<GooseTune>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &ClickEvent, window, cx| {
        f(this, window, cx);
        cx.notify();
    })
}

pub struct GooseTune {
    focus: FocusHandle,
    pub page: usize,
    hovered_nav: Option<usize>,
    distro: Option<String>,
    desktop: Option<String>,
    nixos: bool,
    system_light: bool,
    light: bool,
    slow: bool,
    collapsed: bool,
    fahrenheit: bool,
    blue: bool,
    system_theme: bool,
    quiet: bool,
    logging: bool,
    prefs_error: bool,
    log_error: bool,
    sampler: Sampler,
    pub snapshot: Snapshot,
    pub history: History,
    sampled: bool,
    sample_error: bool,
    last_request: Option<Instant>,
    pub epoch: u64,
    privileged: Privileged,
    result: i32,
    confirm: Option<usize>,
    kernel_key: usize,
    kernel_value: Entity<TextInput>,
    persistent: bool,
    kernel_preview: bool,
    commands: Commands,
    operation: usize,
    job_state: i32,
    job_page: Option<usize>,
    report_page: usize,
    confirm_job: bool,
    argument: Entity<TextInput>,
    second: Entity<TextInput>,
    third: Entity<TextInput>,
    bench: Bench,
    bench_kind: usize,
    bench_text: Option<String>,
    bench_failed: bool,
    scan: Option<JoinHandle<Scan>>,
    scanned: Option<usize>,
    inventory: Scan,
    offset: usize,
    filter: Entity<TextInput>,
    last_filter: String,
    game_active: bool,
    game_start: Option<Instant>,
    game_end: Option<Instant>,
    game_cpu: f64,
    game_samples: u32,
    previous_cpu: Option<f64>,
    toast_until: Option<Instant>,
    settings_query: Entity<TextInput>,
    pub monitor: Monitor,
}

impl GooseTune {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let bits = system::load_preferences();
        let b = bits.unwrap_or(0);
        let mut sampler = Sampler::open();
        let sample_error = !sampler.request(false);
        let focus = cx.focus_handle();
        window.focus(&focus);
        window.set_window_title("GooseTune");
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if this.update(cx, |s, cx| s.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        GooseTune {
            focus,
            page: 0,
            hovered_nav: None,
            distro: system::distro(),
            desktop: system::desktop(),
            nixos: system::nixos(),
            system_light: system::system_light(),
            collapsed: b & 1 != 0,
            slow: b & 2 != 0,
            light: b & 4 != 0,
            fahrenheit: b & 8 != 0,
            blue: b & 16 != 0,
            system_theme: b & 32 != 0,
            quiet: b & 64 != 0,
            logging: b & 128 != 0,
            prefs_error: bits.is_none(),
            log_error: false,
            sampler,
            snapshot: Snapshot::default(),
            history: History::default(),
            sampled: false,
            sample_error,
            last_request: Some(Instant::now()),
            epoch: 0,
            privileged: Privileged::default(),
            result: 0,
            confirm: None,
            kernel_key: 0,
            kernel_value: TextInput::new("New integer value", cx),
            persistent: false,
            kernel_preview: false,
            commands: Commands::default(),
            operation: 0,
            job_state: 0,
            job_page: None,
            report_page: 0,
            confirm_job: false,
            argument: TextInput::new("", cx),
            second: TextInput::new("", cx),
            third: TextInput::new("", cx),
            bench: Bench::default(),
            bench_kind: 0,
            bench_text: None,
            bench_failed: false,
            scan: None,
            scanned: None,
            inventory: Scan::default(),
            offset: 0,
            filter: TextInput::new("Filter readings", cx),
            last_filter: String::new(),
            game_active: false,
            game_start: None,
            game_end: None,
            game_cpu: 0.0,
            game_samples: 0,
            previous_cpu: None,
            toast_until: None,
            settings_query: TextInput::new("Search settings", cx),
            monitor: Monitor::new(cx),
        }
    }

    fn save_preferences(&mut self) {
        let bits = [self.collapsed, self.slow, self.light, self.fahrenheit, self.blue, self.system_theme, self.quiet, self.logging]
            .iter()
            .enumerate()
            .fold(0u8, |bits, (i, &on)| bits | (on as u8) << i);
        self.prefs_error = !system::save_preferences(bits);
    }

    fn log(&mut self, event: i32, status: i32) {
        if self.logging {
            self.log_error = !system::log_event(event, status);
        }
    }

    pub fn go(&mut self, page: usize) {
        self.page = page;
        self.confirm_job = false;
        self.confirm = None;
        self.kernel_preview = false;
        if let Some(kind) = inventory_kind(page)
            && self.scanned != Some(kind)
        {
            self.start_scan(kind);
        }
    }

    fn start_scan(&mut self, kind: usize) {
        if self.scan.is_some() {
            return; // The page rescans when the running scan finishes.
        }
        self.scan = Some(jobs::scan(kind));
        self.scanned = Some(kind);
        self.offset = 0;
    }

    /// Polls background work ten times a second and repaints only when something changed.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if self.bench.running()
            && let Some(text) = self.bench.result()
        {
            self.bench_text = Some(text);
            changed = true;
        }
        if self.job_state == 1 {
            self.job_state = self.commands.poll();
            if self.job_state != 1 {
                if self.job_state < 0 {
                    self.confirm_job = false;
                }
                self.log(2, self.job_state);
                changed = true;
            }
        }
        if self.result == 1 {
            self.result = self.privileged.progress();
            if self.result != 1 {
                if self.result == 2 && !self.quiet {
                    self.toast_until = Some(Instant::now() + Duration::from_secs(4));
                }
                self.log(1, self.result);
                changed = true;
            }
        }
        if self.toast_until.is_some_and(|t| Instant::now() >= t) {
            self.toast_until = None;
            changed = true;
        }
        if self.scan.as_ref().is_some_and(|s| s.is_finished()) {
            self.inventory = self.scan.take().unwrap().join().unwrap_or_default();
            changed = true;
            if let Some(kind) = inventory_kind(self.page).filter(|&k| self.scanned != Some(k)) {
                self.start_scan(kind);
            }
        }
        match self.sampler.take() {
            Ok(Some(snapshot)) => {
                if snapshot.interval {
                    self.history.push(&snapshot);
                    if self.game_active {
                        self.game_cpu += snapshot.cpu;
                        self.game_samples += 1;
                    }
                }
                self.snapshot = snapshot;
                self.sampled = true;
                self.epoch += 1;
                self.refresh_selection();
                changed = true;
            }
            Ok(None) => {}
            Err(()) => {
                changed |= !self.sample_error;
                self.sample_error = true;
            }
        }
        let interval = Duration::from_secs(if self.slow { 3 } else { 1 });
        if self.last_request.is_none_or(|t| t.elapsed() >= interval) {
            if !self.sampler.request(self.page == 2) {
                self.sample_error = true;
            }
            self.last_request = Some(Instant::now());
        }
        if changed || self.game_active {
            cx.notify();
        }
    }

    fn theme(&self) -> Theme {
        Theme::new((self.system_theme && self.system_light) || (!self.system_theme && self.light), self.blue)
    }

    fn nav_item(&self, t: &Theme, e: usize, selected: bool, collapsed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let color = if selected { t.text } else { t.muted };
        let label = if collapsed { NAV_SHORT[e] } else { NAV_NAMES[e] };
        ui::flat_button(t, ("nav", e), selected)
            .relative()
            .h(px(30.))
            .px(px(10.))
            .flex()
            .items_center()
            .when(collapsed, |d| d.justify_center().px(px(0.)))
            .child(div().absolute().left(px(-1.)).top(px(7.)).w(px(3.)).h(px(14.)).rounded(px(2.)).when(selected, |d| d.bg(rgb(t.accent))))
            .child(text(label, if collapsed { 11. } else { 13. }, color).when(selected, |d| d.font_weight(gpui::FontWeight::SEMIBOLD)))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let entry = hovered.then_some(e);
                if this.hovered_nav != entry && (*hovered || this.hovered_nav == Some(e)) {
                    this.hovered_nav = entry;
                    cx.notify();
                }
            }))
            .on_click(click(cx, move |this, _, _| {
                if !selected {
                    this.go(NAV_PAGES[NAV_STARTS[e]]);
                }
            }))
    }

    /// `collapsed` is the saved preference, or forced on in narrow windows.
    fn sidebar(&self, t: &Theme, collapsed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let current = nav_entry(self.page);
        let mut nav = col().id("navigation").flex_1().min_h_0().gap(px(1.)).overflow_y_scroll();
        for e in 0..10 {
            if let Some(&(_, group)) = NAV_GROUPS.iter().find(|&&(start, _)| start == e) {
                nav = nav.child(if collapsed {
                    ui::divider(t).my(px(8.)).when(e == 0, |d| d.invisible())
                } else {
                    ui::label(t, group).px(px(10.)).pt(px(if e == 0 { 6. } else { 16. })).pb(px(4.))
                });
            }
            nav = nav.child(self.nav_item(t, e, current == e, collapsed, cx));
        }
        col()
            .w(px(if collapsed { 60. } else { 200. }))
            .flex_none()
            .h_full()
            .p(px(8.))
            .gap(px(4.))
            .bg(rgb(t.surface))
            .border_r_1()
            .border_color(rgb(t.divider))
            .child(
                row()
                    .h(px(36.))
                    .px(px(if collapsed { 0. } else { 10. }))
                    .when(collapsed, |d| d.justify_center())
                    .when(!collapsed, |d| d.justify_between().child(bold("GooseTune", 14., t.text)))
                    // A forced collapse follows the window width, so the toggle would do nothing.
                    .when(collapsed == self.collapsed, |d| {
                        d.child(
                            ui::flat_button(t, "collapse", false)
                                .size(px(26.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(text(if collapsed { "»" } else { "«" }, 14., t.muted))
                                .on_click(click(cx, |this, _, _| {
                                    this.collapsed = !this.collapsed;
                                    this.save_preferences();
                                })),
                        )
                    }),
            )
            .child(nav)
            .child(ui::divider(t))
            .child(self.nav_item(t, 10, current == 10, collapsed, cx))
    }

    fn header(&self, t: &Theme, collapsed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let entry = nav_entry(self.page);
        let group = NAV_GROUPS.iter().rev().find(|&&(start, _)| start <= entry).filter(|_| entry < 10).map_or("Preferences", |g| g.1);
        let mut header = col().flex_none().gap(px(10.)).child(
            row()
                .h(px(44.))
                .gap(px(12.))
                .child(col().child(ui::label(t, group)).child(bold(NAV_NAMES[entry], 20., t.text)))
                .child(div().flex_1())
                .when_some(self.hovered_nav.filter(|_| collapsed), |d, e| {
                    d.child(div().px(px(8.)).py(px(4.)).rounded(px(6.)).bg(rgb(t.hover)).child(text(NAV_NAMES[e], 12., t.text)))
                })
                .when(self.toast_until.is_some(), |d| d.child(ui::status(t, Tone::Ok, "Change saved"))),
        );
        if NAV_STARTS[entry + 1] - NAV_STARTS[entry] > 1 {
            let mut tabs = row().w_full().gap(px(2.)).flex_wrap().border_b_1().border_color(rgb(t.divider));
            for &page in &NAV_PAGES[NAV_STARTS[entry]..NAV_STARTS[entry + 1]] {
                let selected = page == self.page;
                tabs = tabs.child(
                    ui::flat_button(t, ("tab", page), false)
                        .relative()
                        .h(px(32.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .child(text(PAGES[page], 13., if selected { t.text } else { t.muted }).when(selected, |d| d.font_weight(gpui::FontWeight::SEMIBOLD)))
                        .child(div().absolute().bottom(px(-1.)).left(px(8.)).right(px(8.)).h(px(2.)).when(selected, |d| d.bg(rgb(t.accent))))
                        .on_click(click(cx, move |this, _, _| {
                            if this.page != page {
                                this.go(page);
                            }
                        })),
                );
            }
            header = header.child(tabs);
        }
        header
    }

    fn page_body(&mut self, t: &Theme, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.page <= 7 && (self.sample_error || !self.sampled) {
            return if self.sample_error {
                ui::status(t, Tone::Danger, "System sampler unavailable")
            } else {
                ui::status(t, Tone::Busy, "Reading system counters…")
            }
            .into_any_element();
        }
        match self.page {
            0 => self.overview(t, width).into_any_element(),
            1 => self.processes_page(t, width, window, cx),
            2 => col()
                .w(px(width))
                .gap(px(12.))
                .child(
                    card(t)
                        .gap(px(4.))
                        .child(ui::card_title(t, "Frequency scaling", Some("CPU0".into())))
                        .child(attribute(t, "Scaling driver", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver"))
                        .child(attribute(t, "Governor", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"))
                        .child(attribute(t, "Available governors", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_available_governors")),
                )
                .child(self.cpu_page(t, width, cx))
                .into_any_element(),
            3 => {
                let s = &self.snapshot;
                let metrics = [
                    ("Swap used", s.swap_used, 1),
                    ("Swap capacity", s.swap_total, 1),
                    ("Buffers", s.buffers, 1),
                    ("Huge pages", s.huge_total, 0),
                    ("Free huge pages", s.huge_free, 0),
                ];
                col()
                    .w(px(width))
                    .gap(px(12.))
                    .child(self.memory_page(t, width, cx))
                    .child(
                        card(t)
                            .gap(px(4.))
                            .child(ui::card_title(t, "Swap and kernel memory", None))
                            .children(metrics.map(|(label, value, style)| ui::field(t, label, reading(t, value, style, 12.))))
                            .child(attribute(t, "Swappiness", "/proc/sys/vm/swappiness"))
                            .child(attribute(t, "Transparent huge pages", "/sys/kernel/mm/transparent_hugepage/enabled")),
                    )
                    .into_any_element()
            }
            5 => col()
                .w(px(width))
                .gap(px(12.))
                .child(self.detail_page(t, true))
                .child(card(t).gap(px(4.)).child(ui::field(t, "Busiest physical disk", reading(t, self.snapshot.busiest_disk, 3, 12.))))
                .into_any_element(),
            6 => col()
                .w(px(width))
                .gap(px(12.))
                .child(self.detail_page(t, false))
                .child(card(t).gap(px(4.)).child(attribute(t, "TCP congestion control", "/proc/sys/net/ipv4/tcp_congestion_control")))
                .into_any_element(),
            7 => self.system_card(t, "GooseTune 0.1.0").into_any_element(),
            8 => self.diagnostics(t).into_any_element(),
            9 => self.governor(t, cx).into_any_element(),
            15 => self.benchmarks(t, cx).into_any_element(),
            17 => self.gaming(t, cx).into_any_element(),
            18 => self.kernel_tuning(t, cx).into_any_element(),
            19..=22 => card(t).children(self.commands_page(t, cx)).into_any_element(),
            10 => self.settings(t, cx).into_any_element(),
            page => self.inventory_page(t, inventory_kind(page).unwrap_or(0), width, cx).into_any_element(),
        }
    }

    fn system_card(&self, t: &Theme, title: &'static str) -> impl IntoElement {
        let s = &self.snapshot;
        let value = |v: Option<String>| match v.filter(|v| !v.is_empty()) {
            Some(v) => text(v, 12., t.text),
            None => text("Unavailable", 12., t.muted),
        };
        card(t)
            .gap(px(4.))
            .child(ui::card_title(t, title, None))
            .child(ui::field(t, "Host", value(Some(s.host.clone()))))
            .child(ui::field(t, "Processor", value(Some(s.chip.clone()))))
            .child(ui::field(t, "Kernel", value(Some(s.os.clone()))))
            .child(ui::field(t, "Distribution", value(self.distro.clone())))
            .child(ui::field(t, "Desktop", value(self.desktop.clone())))
            .child(attribute(t, "Platform profile", "/sys/firmware/acpi/platform_profile"))
            .child(ui::field(t, "Uptime", reading(t, Some(s.uptime), 4, 12.)))
    }

    fn overview_card(&self, t: &Theme, i: usize, width: f32) -> impl IntoElement {
        let names = ["Processor", "Memory", "Graphics", "Storage", "Network", "Swap"];
        let s = &self.snapshot;
        let ready = self.history.len() > 0;
        let temperature = |milli: f64| {
            let c = milli / 1000.;
            format!("{:.0} {}", if self.fahrenheit { c * 1.8 + 32. } else { c }, if self.fahrenheit { "°F" } else { "°C" })
        };
        // A label and value; missing values say so instead of disappearing.
        let pair = |label: &str, value: Option<String>| {
            row()
                .gap(px(6.))
                .child(text(label.to_string(), 12., t.muted))
                .child(match value {
                    Some(v) => text(v, 12., t.text),
                    None => text("Unavailable", 12., t.muted),
                })
        };
        let big = |value: Option<f64>, style: u8| reading(t, value, style, 24.).font_weight(gpui::FontWeight::MEDIUM).h(px(32.));
        let measuring = || text("Measuring…", 24., t.muted).h(px(32.));
        let bytes = |v: Option<f64>| v.filter(|v| *v >= 0.).map(|v| sampler::format(v, 1));
        let mut body = card(t).w(px(width)).h(px(184.)).p(px(14.)).gap(px(6.)).child(ui::card_title(t, names[i], None));
        let history = |series| (0..60).map(|b| self.history.bucket(series, b, 60, 60).map_or(-1., |v| v as f32)).collect();
        let chart_width = width - 30.;
        match i {
            0 => {
                body = body
                    .child(if ready { big(Some(s.cpu), 3) } else { measuring() })
                    .child(
                        row()
                            .gap(px(16.))
                            .child(pair("Clock", s.sensors[0].map(|khz| format!("{:.0} MHz", khz / 1000.))))
                            .child(pair("Temp", s.sensors[1].map(temperature))),
                    )
                    .child(div().flex_1())
                    .child(ui::line_chart(t, history(0), ui::BLUE, 48.))
                    .child(ui::chart_caption(t, "Last 60 s", "0–100%"));
            }
            1 => {
                body = body
                    .child(big(Some(s.mem_used), 1))
                    .child(row().gap(px(16.)).child(pair("Available", bytes(Some(s.mem_free)))).child(pair("Total", bytes(Some(s.mem_total)))))
                    .child(div().flex_1())
                    .child(ui::line_chart(t, history(1), ui::GREEN, 48.))
                    .child(ui::chart_caption(t, "Last 60 s", "0–100% in use"));
            }
            2 => {
                body = body
                    .child(big(s.sensors[2], 3))
                    .child(row().gap(px(16.)).child(pair("VRAM used", bytes(s.sensors[4]))).child(pair("Temp", s.sensors[3].map(temperature))))
                    .child(div().flex_1())
                    .child(ui::bar(t, s.sensors[2].unwrap_or(0.) / 100., ui::BLUE, 6.))
                    .child(ui::chart_caption(t, "First DRM adapter", "Current load"));
            }
            3 | 4 => {
                let disk = i == 3;
                let (first, second) = if disk { ("Read", "Write") } else { ("Download", "Upload") };
                if ready && if disk { s.disk_ok } else { s.net_ok } {
                    let series = if disk { 2 } else { 4 };
                    let values = ui::buckets(&self.history, series, Some(series + 1), chart_width, 60);
                    let peak = values.iter().map(|(a, b)| a.max(0.) + b.max(0.)).fold(0., f32::max);
                    let rate = |v: f64| text(sampler::format(v, 2), 18., t.text).font_weight(gpui::FontWeight::MEDIUM);
                    let legend = |name: &str, color: u32| row().gap(px(5.)).child(div().size(px(7.)).rounded(px(2.)).bg(rgb(color))).child(text(name.to_string(), 11., t.muted));
                    let color = if disk { ui::TEAL } else { ui::BLUE };
                    body = body
                        .child(
                            row()
                                .h(px(44.))
                                .child(col().flex_1().child(legend(first, color)).child(rate(if disk { s.disk_read } else { s.net_in })))
                                .child(col().flex_1().child(legend(second, ui::SECOND)).child(rate(if disk { s.disk_write } else { s.net_out }))),
                        )
                        .child(div().flex_1())
                        .child(ui::history_chart(t, values, None, color, 48.))
                        .child(ui::chart_caption(t, "Last 60 s · stacked", format!("Peak {}", sampler::format(peak as f64, 2))));
                } else if ready {
                    body = body
                        .child(text("Unavailable", 24., t.muted).h(px(32.)))
                        .child(text(if disk { "No physical disk counters were readable." } else { "No hardware network adapter counters were readable." }, 12., t.muted));
                } else {
                    body = body.child(measuring());
                }
            }
            _ => {
                let ratio = s.swap_used.zip(s.swap_total).filter(|&(_, total)| total > 0.).map(|(used, total)| used / total);
                body = body
                    .child(big(s.swap_used, 1))
                    .child(pair("Capacity", bytes(s.swap_total)))
                    .child(div().flex_1())
                    .child(ui::bar(t, ratio.unwrap_or(0.), ui::GREEN, 6.))
                    .child(ui::chart_caption(t, "Used of capacity", ratio.map_or("Unavailable".into(), |r| sampler::format(r * 100., 3))));
            }
        }
        body
    }

    fn overview(&self, t: &Theme, width: f32) -> impl IntoElement {
        let columns = if width >= 900. { 3 } else if width >= 520. { 2 } else { 1 };
        let card_width = (width - (columns - 1) as f32 * 12.) / columns as f32;
        let mut page = col().w(px(width)).gap(px(12.));
        for r in 0..6 / columns {
            page = page.child(row().gap(px(12.)).items_start().children((0..columns).map(|c| self.overview_card(t, r * columns + c, card_width))));
        }
        page.child(self.system_card(t, "System"))
    }

    fn diagnostics(&self, t: &Theme) -> impl IntoElement {
        let s = &self.snapshot;
        let advice = [
            "Runnable tasks waited for CPU. Inspect CPU-heavy processes before adjusting priorities.",
            "Tasks stalled on memory. Inspect large working sets. Closing applications can discard session state.",
            "Tasks waited for I/O. Consider moving bulk transfers outside latency-sensitive work.",
        ];
        let resources = [("CPU", "/proc/pressure/cpu"), ("Memory", "/proc/pressure/memory"), ("Storage", "/proc/pressure/io")];
        let table = col()
            .w_full()
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(t.divider))
            .overflow_hidden()
            .child(ui::table_header(t).child(ui::label(t, "Resource").w(px(90.)).flex_none()).child(ui::label(t, "Pressure (avg10, avg60, avg300, total µs)")))
            .children(resources.map(|(name, path)| {
                ui::table_row(t)
                    .child(text(name, 12., t.text).w(px(90.)).flex_none())
                    .child(match crate::system::read_line(path) {
                        Some(v) => text(v, 12., t.text).min_w_0(),
                        None => text("Unavailable", 12., t.muted),
                    })
            }));
        col()
            .gap(px(12.))
            .child(
                card(t)
                    .child(ui::card_title(t, "Resource pressure", Some("Pressure stall information".into())))
                    .child(text("Percentage of time at least one task waited over 10, 60 and 300 seconds.", 12., t.muted))
                    .child(table)
                    .children((0..3).filter(|&i| s.pressure[i].is_some_and(|p| p > 0.)).map(|i| ui::status(t, Tone::Info, advice[i]))),
            )
            .child(
                card(t)
                    .gap(px(4.))
                    .child(ui::card_title(t, "Swap and throttling", None))
                    .child(ui::field(t, "Swap in", reading(t, s.swap_in, 2, 12.)))
                    .child(ui::field(t, "Swap out", reading(t, s.swap_out, 2, 12.)))
                    .child(attribute(t, "CPU0 throttle events", "/sys/devices/system/cpu/cpu0/thermal_throttle/core_throttle_count")),
            )
    }

    /// The privileged helper's state as a status line, or `None` when idle.
    fn result_status(&self, t: &Theme, failure: &'static str) -> Option<gpui::Div> {
        (self.result != 0 && (!self.quiet || self.result != 2)).then(|| match self.result {
            1 => ui::status(t, Tone::Busy, "Waiting for authorization or completion…"),
            2 => ui::status(t, Tone::Ok, "Change completed"),
            -2 => ui::status(t, Tone::Warn, "Authorization declined or unavailable"),
            _ => ui::status(t, Tone::Danger, failure),
        })
    }

    fn error_detail(&self, t: &Theme) -> Option<impl IntoElement> {
        (self.result < 0 && !self.privileged.detail.is_empty()).then(|| text(self.privileged.detail.clone(), 12., t.danger))
    }

    /// The action row of a tuning page: buttons, then the status of the last change or the permission it needs.
    fn action_bar(&self, t: &Theme, buttons: Option<gpui::Div>, failure: &'static str) -> impl IntoElement {
        let note = || ui::status(t, Tone::Info, "Requires administrator authorization (Polkit)");
        row().w_full().min_h(px(28.)).gap(px(12.)).flex_wrap().children(buttons).child(self.result_status(t, failure).unwrap_or_else(note))
    }

    fn governor(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        const OPTIONS: [&str; 3] = ["powersave", "performance", "Restore last change"];
        const PENDING: [&str; 3] =
            ["Set every policy offering it to powersave", "Set every policy offering it to performance", "Restore governors from the last change"];
        let busy = self.result == 1;
        let mut page = card(t)
            .child(ui::card_title(t, "CPU governor", Some("Temporary until reboot".into())))
            .child(text(
                "Changes scaling_governor on every policy offering the selected value. Performance favors higher clocks. Power saver behavior depends on the scaling driver.",
                12.,
                t.muted,
            ))
            .child(ui::divider(t))
            .child(attribute(t, "Current (CPU0)", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"));
        if self.nixos {
            return page
                .child(ui::status(t, Tone::Warn, "NixOS manages governors declaratively. Declare one in your NixOS configuration."))
                .child(code_block(t, "powerManagement.cpuFreqGovernor = \"powersave\";"))
                .child(text("Use a value supported by the target CPU policies.", 12., t.muted));
        }
        page = page
            .child(ui::field(
                t,
                "Change to",
                row().gap(px(8.)).flex_wrap().children((0..3).map(|i| {
                    button(t, ("governor", i), OPTIONS[i], self.confirm == Some(i), false).when(busy, |d| d.opacity(0.5)).on_click(click(cx, move |this, _, _| {
                        if this.result != 1 {
                            this.confirm = Some(i);
                        }
                    }))
                })),
            ))
            .child(ui::field(
                t,
                "Pending",
                match self.confirm {
                    Some(action) => text(PENDING[action], 12., t.text),
                    None => text("No pending change", 12., t.muted),
                },
            ))
            .child(ui::divider(t));
        let buttons = self.confirm.filter(|_| !busy).map(|action| {
            row()
                .gap(px(8.))
                .child(button(t, "authorize", "Authorize and apply", false, true).on_click(click(cx, move |this, _, _| {
                    this.result = this.privileged.apply_governor(action);
                    this.confirm = None;
                })))
                .child(button(t, "cancel", "Cancel", false, false).on_click(click(cx, |this, _, _| this.confirm = None)))
        });
        page.child(self.action_bar(t, buttons, "Change failed. Check helper installation and terminal diagnostics.")).children(self.error_detail(t))
    }

    fn kernel_tuning(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        const KEYS: [&str; 3] = ["vm.swappiness", "vm.vfs_cache_pressure", "Restore last kernel change"];
        const PATHS: [&str; 2] = ["/proc/sys/vm/swappiness", "/proc/sys/vm/vfs_cache_pressure"];
        let key = self.kernel_key;
        let value = self.kernel_value.read(cx).text().to_string();
        let locked = self.kernel_preview || self.result == 1;
        let mut page = card(t)
            .child(ui::card_title(t, "Kernel settings", Some(if self.persistent { "Persistent" } else { "Temporary until reboot" }.into())))
            .child(ui::field(
                t,
                "Setting",
                row().gap(px(8.)).flex_wrap().children((0..3).map(|i| {
                    button(t, ("sysctl-key", i), KEYS[i], i == key, false).when(locked, |d| d.opacity(0.5)).on_click(click(cx, move |this, _, _| {
                        if !this.kernel_preview && this.result != 1 {
                            this.kernel_key = i;
                        }
                    }))
                })),
            ))
            .child(ui::divider(t));
        if key < 2 {
            page = page.child(attribute(t, "Current value", PATHS[key])).child(ui::field(
                t,
                "Range",
                text(
                    if key == 0 {
                        "0–200. Higher values favor swapping. Costs depend on swap and filesystem latency."
                    } else {
                        "Editor range 0–100. Lower values retain filesystem metadata longer at the expense of other memory."
                    },
                    12.,
                    t.muted,
                ),
            ));
        }
        if self.kernel_preview {
            let mut summary = col()
                .w_full()
                .p(px(12.))
                .gap(px(4.))
                .rounded(px(6.))
                .bg(rgb(t.accent_soft))
                .child(ui::label(t, "Pending change"))
                .child(ui::field(t, "Setting", text(KEYS[key], 12., t.text)));
            if key < 2 {
                summary = summary
                    .child(ui::field(t, "Proposed value", text(value.clone(), 12., t.text).font_weight(gpui::FontWeight::SEMIBOLD)))
                    .child(ui::field(
                        t,
                        "Scope",
                        text(if self.persistent { "Write a dedicated file in /etc/sysctl.d" } else { "Apply to the running kernel" }, 12., t.text),
                    ));
            }
            page = page.child(summary);
            let mut actions = row().gap(px(8.));
            if self.nixos && key < 2 {
                let snippet = format!("boot.kernel.sysctl.\"{}\" = {};", KEYS[key], value);
                page = page.child(ui::status(t, Tone::Warn, "NixOS manages sysctl declaratively. Add this to your configuration.")).child(code_block(t, snippet.clone()));
                actions = actions.child(button(t, "copy-nixos", "Copy NixOS setting", false, true).on_click(move |_, _, cx: &mut App| {
                    cx.write_to_clipboard(ClipboardItem::new_string(snippet.clone()))
                }));
            } else if !self.nixos {
                actions = actions.child(button(t, "authorize", "Authorize and apply", false, true).on_click(click(cx, |this, _, cx| {
                    let value = this.kernel_value.read(cx).text().to_string();
                    this.result = this.privileged.sysctl(this.kernel_key, &value, this.persistent);
                    this.kernel_preview = false;
                })));
            }
            actions = actions.child(button(t, "cancel", "Cancel", false, false).on_click(click(cx, |this, _, _| this.kernel_preview = false)));
            return page
                .child(self.action_bar(t, Some(actions), "Change failed. Check value, helper installation and terminal diagnostics."))
                .children(self.error_detail(t));
        }
        let valid = system::valid_sysctl(key, &value);
        if key < 2 {
            page = page
                .child(ui::field(
                    t,
                    "New value",
                    row()
                        .gap(px(10.))
                        .child(div().w(px(150.)).flex_none().child(self.kernel_value.clone()))
                        .when(!valid && !value.is_empty(), |d| d.child(ui::status(t, Tone::Warn, "Enter an integer within the range"))),
                ))
                .child(ui::field(
                    t,
                    "Scope",
                    row().gap(px(8.)).flex_wrap().children([(false, "Temporary until reboot"), (true, "Persistent (sysctl.d)")].map(|(persistent, label)| {
                        button(t, ("scope", persistent as usize), label, self.persistent == persistent, false)
                            .on_click(click(cx, move |this, _, _| this.persistent = persistent))
                    })),
                ));
        }
        let ready = valid && self.result != 1;
        let preview = button(t, "preview", "Preview change", false, true).when(!ready, |d| d.opacity(0.4)).on_click(click(cx, move |this, _, _| {
            if ready {
                this.kernel_preview = true;
            }
        }));
        page.child(ui::divider(t))
            .child(self.action_bar(t, Some(row().child(preview)), "Change failed. Check value, helper installation and terminal diagnostics."))
            .children(self.error_detail(t))
    }

    fn commands_page(&self, t: &Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        const LABELS: [&str; 22] = [
            "List profiles", "Preview profile", "Create profile", "Edit profile", "Duplicate profile", "Import profile",
            "Export profile", "Apply profile", "View history", "Export backup", "Startup analysis", "TRIM information",
            "Connections", "Filesystems", "SMART health", "NVIDIA telemetry", "Ping host", "GameMode status",
            "Dependency detection", "Inspect device setting", "Apply device setting", "Restore device setting",
        ];
        let (first, end) = match self.page {
            19 => (0, 8),
            20 => (8, 10),
            21 => (10, 19),
            _ => (19, 22),
        };
        let op = self.operation.clamp(first, end - 1);
        let locked = self.confirm_job || self.job_state == 1;
        let mut out: Vec<AnyElement> = vec![
            ui::field(
                t,
                "Operation",
                row().gap(px(6.)).flex_wrap().children((first..end).map(|i| {
                    button(t, ("command", i), LABELS[i], i == op, false).when(locked && i != op, |d| d.opacity(0.5)).on_click(click(cx, move |this, _, _| {
                        if !this.confirm_job && this.job_state != 1 {
                            this.operation = i;
                            this.job_page = None;
                        }
                    }))
                })),
            )
            .into_any_element(),
        ];
        let single = matches!(op, 1..=7 | 9 | 14 | 16 | 19 | 20);
        let double = matches!(op, 2 | 3 | 4 | 6 | 19 | 20);
        let mut field = |prompt: &str, input: &Entity<TextInput>| {
            out.push(
                ui::field(
                    t,
                    prompt.to_string(),
                    if self.confirm_job {
                        text(input.read(cx).text().to_string(), 12., t.text).font_weight(gpui::FontWeight::SEMIBOLD).into_any_element()
                    } else {
                        div().w(px(300.)).max_w_full().child(input.clone()).into_any_element()
                    },
                )
                .into_any_element(),
            );
        };
        if single {
            let prompt = match op {
                5 | 9 => "File path",
                14 => "Block device name",
                16 => "Host",
                19 | 20 => "Setting: epp, scheduler, thp or congestion",
                _ => "Profile name",
            };
            field(prompt, &self.argument);
        }
        if double {
            let prompt = match op {
                4 => "New profile name",
                6 => "New export file",
                19 | 20 => "CPU policy, disk name or system",
                _ => "Governor",
            };
            field(prompt, &self.second);
        }
        if op == 20 {
            field("Target value", &self.third);
        }
        out.push(ui::divider(t).into_any_element());
        let mut actions = row().gap(px(8.));
        if self.job_state != 1 {
            let label = if self.confirm_job { "Confirm" } else { LABELS[op] };
            actions = actions.child(button(t, "run-command", label, false, true).on_click(click(cx, move |this, _, cx| {
                let args = [&this.argument, &this.second, &this.third].map(|i| i.read(cx).text().to_string());
                let args = [args[0].as_str(), args[1].as_str(), args[2].as_str()];
                this.operation = op;
                if !this.confirm_job && matches!(op, 3 | 7 | 20 | 21) {
                    this.confirm_job = true;
                    // Apply runs report what would change before asking for confirmation.
                    if op == 7 || op == 20 {
                        this.job_state = this.commands.start(if op == 7 { 1 } else { 19 }, args);
                        this.job_page = Some(this.page);
                        this.report_page = 0;
                    }
                } else {
                    this.confirm_job = false;
                    this.job_page = Some(this.page);
                    this.report_page = 0;
                    this.job_state = this.commands.start(op, args);
                }
            })));
            if self.confirm_job {
                actions = actions.child(button(t, "cancel", "Cancel", false, false).on_click(click(cx, |this, _, _| this.confirm_job = false)));
            }
        }
        let shown = self.job_page == Some(self.page) && self.job_state != 0;
        let job_status = shown.then(|| match self.job_state {
            1 => ui::status(t, Tone::Busy, "Working…"),
            2 => ui::status(t, Tone::Ok, "Completed"),
            -1 => ui::status(t, Tone::Danger, "Cannot start operation. Check fields and installation."),
            _ => ui::status(t, Tone::Danger, "Operation failed"),
        });
        let pending = self.confirm_job.then(|| ui::status(t, Tone::Warn, format!("Review, then confirm: {}", LABELS[op])));
        out.push(row().w_full().min_h(px(28.)).gap(px(12.)).flex_wrap().child(actions).children(pending.or(job_status)).into_any_element());
        if shown && self.job_state != 1 {
            let report = self.commands.report();
            let start = self.report_page.min(report.len());
            let stop = (start + 10).min(report.len());
            out.push(
                col()
                    .w_full()
                    .p(px(10.))
                    .gap(px(2.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(t.divider))
                    .bg(rgb(t.background))
                    .child(ui::label(t, "Output"))
                    .children(report[start..stop].iter().map(|l| text(l.clone(), 12., t.text)))
                    .when(report.is_empty(), |d| d.child(text("No output", 12., t.muted)))
                    .into_any_element(),
            );
            if report.len() > 10 {
                let back = self.report_page > 0;
                let more = report.len() > self.report_page + 10;
                out.push(
                    row()
                        .gap(px(8.))
                        .child(text(format!("Lines {}–{} of {}", start + 1, stop, report.len()), 11., t.muted))
                        .child(div().flex_1())
                        .child(button(t, "previous-results", "Previous", false, false).when(!back, |d| d.opacity(0.4)).on_click(click(cx, move |this, _, _| {
                            if back {
                                this.report_page -= 10;
                            }
                        })))
                        .child(button(t, "more-results", "Next", false, false).when(!more, |d| d.opacity(0.4)).on_click(click(cx, move |this, _, _| {
                            if more {
                                this.report_page += 10;
                            }
                        })))
                        .into_any_element(),
                );
            }
        }
        out
    }

    fn gaming(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = card(t)
            .gap(px(4.))
            .child(ui::card_title(t, "Gaming session", Some(if self.game_active { "Recording" } else { "Idle" }.into())))
            .child(text("Measures whole-system CPU load during your session, including other applications.", 12., t.muted).pb(px(8.)));
        if let Some(start) = self.game_start {
            let end = if self.game_active { Instant::now() } else { self.game_end.unwrap_or(start) };
            page = page.child(ui::field(t, "Elapsed", reading(t, Some(end.duration_since(start).as_secs() as f64), 4, 12.)));
        }
        if self.game_samples > 0 {
            page = page.child(ui::field(t, "Average CPU", reading(t, Some(self.game_cpu / self.game_samples as f64), 3, 12.)));
        }
        page = page.children(self.previous_cpu.map(|cpu| ui::field(t, "Previous session", reading(t, Some(cpu), 3, 12.))));
        page.child(div().pt(px(8.)).child(if self.game_active {
            button(t, "finish", "Finish session", false, true).on_click(click(cx, |this, _, _| {
                this.game_end = Some(Instant::now());
                this.game_active = false;
            }))
        } else {
            button(t, "start", "Start session", false, true).on_click(click(cx, |this, _, _| {
                if this.game_samples > 0 {
                    this.previous_cpu = Some(this.game_cpu / this.game_samples as f64);
                }
                let now = Instant::now();
                (this.game_active, this.game_start, this.game_end, this.game_cpu, this.game_samples) = (true, Some(now), Some(now), 0.0, 0);
            }))
        }))
    }

    fn benchmarks(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.bench.running();
        let page = card(t)
            .child(ui::card_title(t, "Benchmarks", Some("One worker · up to 16 MiB temporary storage".into())))
            .child(text("Compare runs under similar load. Storage includes a final sync. Timer delay measures scheduling jitter.", 12., t.muted))
            .child(ui::field(
                t,
                "Workload",
                row().gap(px(8.)).flex_wrap().children((0..4).map(|i| {
                    let chosen = (running || self.bench_text.is_some()) && i == self.bench_kind;
                    button(t, ("bench", i), jobs::WORKLOADS[i], chosen, false).when(running, |d| d.opacity(0.5)).on_click(click(cx, move |this, _, _| {
                        if !this.bench.running() {
                            this.bench_kind = i;
                            this.bench_text = None;
                            this.bench_failed = !this.bench.start(i);
                        }
                    }))
                })),
            ))
            .child(ui::divider(t));
        if running {
            return page.child(
                row()
                    .gap(px(12.))
                    .child(button(t, "cancel-bench", "Cancel benchmark", false, false).on_click(click(cx, |this, _, _| this.bench.cancel())))
                    .child(ui::status(t, Tone::Busy, format!("Running {}…", jobs::WORKLOADS[self.bench_kind]))),
            );
        }
        page.children(self.bench_text.clone().map(|r| {
            col()
                .w_full()
                .p(px(12.))
                .gap(px(4.))
                .rounded(px(6.))
                .border_1()
                .border_color(rgb(t.divider))
                .bg(rgb(t.background))
                .child(ui::label(t, jobs::WORKLOADS[self.bench_kind]))
                .child(text(r, 12., t.text))
        }))
        .when(self.bench_failed, |d| d.child(ui::status(t, Tone::Danger, "Cannot start benchmark")))
        .when(self.bench_text.is_none() && !self.bench_failed, |d| d.child(ui::status(t, Tone::Info, "Choose a workload to run it")))
    }

    fn inventory_page(&mut self, t: &Theme, kind: usize, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        const ROWS: usize = 12;
        let filter = self.filter.read(cx).text().to_string();
        if filter != self.last_filter {
            self.last_filter = filter.clone();
            self.offset = 0;
        }
        let mut page = card(t);
        if self.scan.is_some() || self.scanned != Some(kind) {
            return page.child(ui::status(t, Tone::Busy, "Reading Linux interfaces…"));
        }
        let matching: Vec<&String> = self.inventory.rows.iter().filter(|r| r.contains(filter.as_str())).collect();
        page = page.child(
            row()
                .gap(px(10.))
                .child(div().w(px(280f32.min(width - 140.))).child(self.filter.clone()))
                .child(button(t, "refresh", "Refresh", false, false).on_click(click(cx, move |this, _, _| this.start_scan(kind))))
                .child(div().flex_1())
                .child(text(format!("{} of {}", matching.len(), self.inventory.rows.len()), 11., t.muted)),
        );
        if kind == 1 {
            page = page.child(text("Filter by vm., kernel.sched, net., fs., or a parameter name.", 12., t.muted));
        }
        let value_width = ((width - 32.) * 0.38).clamp(110., 360.);
        let mut table = col().w_full().rounded(px(6.)).border_1().border_color(rgb(t.divider)).overflow_hidden().child(
            ui::table_header(t)
                .child(ui::label(t, if kind == 5 { "Service status" } else { "Attribute" }).flex_1())
                .when(kind != 5, |d| d.child(ui::num_cell(value_width, ui::label(t, "Reading")))),
        );
        for line in matching.iter().skip(self.offset).take(ROWS) {
            let cells = ui::table_row(t).h(px(30.));
            table = table.child(match line.split_once("    ").filter(|_| kind != 5) {
                Some((label, value)) => cells
                    .child(div().flex_1().min_w_0().overflow_hidden().child(text(label.to_string(), 12., t.muted).whitespace_nowrap()))
                    .child(ui::num_cell(value_width, text(value.to_string(), 12., t.text).whitespace_nowrap().overflow_hidden())),
                None => cells.child(div().flex_1().min_w_0().overflow_hidden().child(text(line.to_string(), 12., t.text).whitespace_nowrap())),
            });
        }
        if matching.is_empty() {
            table = table.child(div().p(px(12.)).child(text("No matching interfaces", 12., t.muted)));
        }
        let (back, more) = (self.offset > 0, matching.len() > self.offset + ROWS);
        let shown_end = (self.offset + ROWS).min(matching.len());
        page.child(table)
            .when(self.inventory.truncated, |d| d.child(ui::status(t, Tone::Warn, "Showing the first 4096 attributes")))
            .child(
                row()
                    .gap(px(8.))
                    .child(text(if matching.is_empty() { String::new() } else { format!("Rows {}–{}", self.offset + 1, shown_end) }, 11., t.muted))
                    .child(div().flex_1())
                    .child(button(t, "previous", "Previous", false, false).when(!back, |d| d.opacity(0.4)).on_click(click(cx, move |this, _, _| {
                        if back {
                            this.offset -= ROWS;
                        }
                    })))
                    .child(button(t, "next", "Next", false, false).when(!more, |d| d.opacity(0.4)).on_click(click(cx, move |this, _, _| {
                        if more {
                            this.offset += ROWS;
                        }
                    }))),
            )
    }

    fn settings(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        const LABELS: [&str; 7] =
            ["Theme", "Refresh interval", "Temperature units", "Accent color", "Success notifications", "Sidebar", "Diagnostic logging"];
        let query = self.settings_query.read(cx).text().to_string();
        let values = [
            if self.system_theme { "System" } else if self.light { "Light" } else { "Dark" },
            if self.slow { "3 seconds" } else { "1 second" },
            if self.fahrenheit { "Fahrenheit" } else { "Celsius" },
            if self.blue { "Blue" } else { "Neutral" },
            if self.quiet { "Off" } else { "On" },
            if self.collapsed { "Collapsed" } else { "Expanded" },
            if self.logging { "Enabled" } else { "Disabled" },
        ];
        let shown: Vec<usize> = (0..7).filter(|&i| system::matches(LABELS[i], &query)).collect();
        card(t)
            .gap(px(4.))
            .child(div().w(px(300.)).max_w_full().pb(px(8.)).child(self.settings_query.clone()))
            .when(self.log_error, |d| d.child(ui::status(t, Tone::Danger, "Cannot write the diagnostic log")))
            .when(self.prefs_error, |d| d.child(ui::status(t, Tone::Danger, "Could not read or save preferences")))
            .children(shown.iter().map(|&i| {
                ui::field(
                    t,
                    LABELS[i],
                    button(t, ("setting", i), values[i], false, false).min_w(px(120.)).on_click(click(cx, move |this, _, _| {
                        match i {
                            0 => {
                                if this.system_theme {
                                    (this.system_theme, this.light) = (false, false);
                                } else if this.light {
                                    this.system_theme = true;
                                } else {
                                    this.light = true;
                                }
                            }
                            1 => this.slow = !this.slow,
                            2 => this.fahrenheit = !this.fahrenheit,
                            3 => this.blue = !this.blue,
                            4 => this.quiet = !this.quiet,
                            5 => this.collapsed = !this.collapsed,
                            _ => {
                                this.logging = !this.logging;
                                if this.logging {
                                    this.log_error = !system::log_event(0, 0);
                                }
                            }
                        }
                        this.save_preferences();
                    })),
                )
                .py(px(2.))
            }))
            .when(shown.is_empty(), |d| d.child(text("No matching settings", 12., t.muted)))
    }
}

/// A selectable configuration snippet.
fn code_block(t: &Theme, snippet: impl Into<SharedString>) -> impl IntoElement {
    div().w_full().p(px(10.)).rounded(px(6.)).border_1().border_color(rgb(t.divider)).bg(rgb(t.background)).child(text(snippet, 12., t.text))
}

impl Render for GooseTune {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        cx.set_global(t);
        let viewport = f32::from(window.viewport_size().width);
        let collapsed = self.collapsed || viewport < 760.;
        let sidebar = if collapsed { 60. } else { 200. };
        let width = (viewport - sidebar - 40.).max(260.);
        let body = self.page_body(&t, width, window, cx);
        let scrolls = self.page != 1;
        let main = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(20.))
            .pt(px(14.))
            .pb(px(12.))
            .gap(px(14.))
            .child(self.header(&t, collapsed, cx))
            .child(if scrolls {
                div().id(("page", self.page)).flex_1().min_h_0().overflow_y_scroll().child(div().pb(px(8.)).child(body)).into_any_element()
            } else {
                div().flex_1().min_h_0().child(body).into_any_element()
            });
        ui::tabular(row().id("root"))
            .track_focus(&self.focus)
            .key_context("GooseTune")
            .on_action(|_: &FocusNext, window, _| window.focus_next())
            .on_action(|_: &FocusPrevious, window, _| window.focus_prev())
            .size_full()
            .items_start()
            .bg(rgb(t.background))
            .text_color(rgb(t.text))
            .text_size(px(13.))
            .child(self.sidebar(&t, collapsed, cx))
            .child(main)
            .children(self.process_menu(&t, cx))
    }
}

fn main() {
    if system::is_root() {
        println!("Run GooseTune as an unprivileged user.");
        return;
    }
    Application::new().run(|cx: &mut App| {
        input::bind_keys(cx);
        cx.bind_keys([KeyBinding::new("tab", FocusNext, None), KeyBinding::new("shift-tab", FocusPrevious, None)]);
        cx.set_global(Theme::new(false, false));
        let bounds = Bounds::centered(None, size(px(1140.), px(800.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some(SharedString::from("GooseTune")), ..Default::default() }),
            app_id: Some("goosetune".into()),
            window_min_size: Some(size(px(480.), px(360.))),
            ..Default::default()
        };
        if cx.open_window(options, |window, cx| cx.new(|cx| GooseTune::new(window, cx))).is_err() {
            eprintln!("Cannot open a window. Check the X11 or Wayland display.");
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx| cx.quit()).detach();
        cx.activate(true);
    });
}
