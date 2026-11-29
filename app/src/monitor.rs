//! Process table and inspector, and the processor, memory, storage and network detail pages.
use std::cmp::Ordering;
use std::collections::VecDeque;
use std::process::Child;
use std::time::Instant;

use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, UniformListScrollHandle, Window, anchored, deferred, div, prelude::*, px, rgb, uniform_list,
};

use crate::input::TextInput;
use crate::sampler::{self, Process};
use crate::ui::{self, BLUE, GREEN, SECOND, TEAL, Theme, Tone, bar, bold, button, col, reading, ring, row, text};
use crate::{GooseTune, click};

pub struct Selection {
    pub pid: u32,
    pub birth: u64,
    pub name: String,
    path: Option<String>,
    alive: bool,
    values: Process,
    cpu: VecDeque<f32>,
    memory: VecDeque<f32>,
    io: Option<(Instant, u64, u64)>,
    io_rate: Option<(f64, f64)>,
    action: u8,
    action_result: i32,
    terminating: bool,
    copied: bool,
}

pub struct Monitor {
    search: Entity<TextInput>,
    sort: u8,
    ascending: bool,
    rows: Vec<usize>,
    rows_key: (u64, String, u8, bool),
    pub selected: Option<Selection>,
    show_inspector: bool,
    scroll: UniformListScrollHandle,
    list_focus: FocusHandle,
    menu: Option<Point<Pixels>>,
    launcher: Option<Child>,
}

impl Monitor {
    pub fn new(cx: &mut Context<GooseTune>) -> Self {
        Monitor {
            search: TextInput::new("Search processes or PID", cx),
            sort: 2,
            ascending: false,
            rows: Vec::new(),
            rows_key: (u64::MAX, String::new(), 0, false),
            selected: None,
            show_inspector: false,
            scroll: UniformListScrollHandle::new(),
            list_focus: cx.focus_handle().tab_index(0).tab_stop(true),
            menu: None,
            launcher: None,
        }
    }
}

/// Order for sort keys 0 name, 1 CPU, 2 memory, 3 CPU time, 4 threads, 5 PID.
/// Rows with unreadable counters stay last for the numeric keys; PID breaks ties.
fn compare(x: &Process, y: &Process, key: u8, ascending: bool) -> Ordering {
    if (1..=3).contains(&key) && x.known != y.known {
        return if x.known { Ordering::Less } else { Ordering::Greater };
    }
    let order = match key {
        0 => x.name.cmp(&y.name),
        1 => x.cpu.total_cmp(&y.cpu),
        2 => x.memory.cmp(&y.memory),
        3 => x.seconds.total_cmp(&y.seconds),
        4 => x.threads.cmp(&y.threads),
        _ => x.pid.cmp(&y.pid),
    };
    let order = if ascending { order } else { order.reverse() };
    order.then(x.pid.cmp(&y.pid))
}

/// Indices of the `count` highest processes by `key`.
fn ranked(processes: &[Process], key: u8, count: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..processes.len()).collect();
    order.sort_by(|&a, &b| compare(&processes[a], &processes[b], key, false));
    order.truncate(count);
    order
}

fn action_message(s: &Selection) -> &'static str {
    if s.action_result > 0 {
        return match s.action {
            1 => "Close requested",
            2 => "Force quit requested",
            _ => "File location requested",
        };
    }
    match s.action_result {
        -1 => "Process exited or changed",
        -2 => "Access denied",
        -4 => "Cannot verify process identity",
        -5 => "Critical system process",
        -7 => "Not supported on this system",
        -8 => "File manager is still opening",
        -9 => "File location unavailable",
        _ => "Action failed",
    }
}

impl GooseTune {
    fn select(&mut self, index: usize, inspect: bool) {
        let Some(p) = self.snapshot.processes.get(index).cloned() else { return };
        self.monitor.show_inspector = inspect;
        if self.monitor.selected.as_ref().is_some_and(|s| s.pid == p.pid && s.birth == p.birth) {
            return;
        }
        self.monitor.selected = Some(Selection {
            pid: p.pid,
            birth: p.birth,
            name: p.name.clone(),
            path: None,
            alive: true,
            values: p,
            cpu: VecDeque::new(),
            memory: VecDeque::new(),
            io: None,
            io_rate: None,
            action: 0,
            action_result: 0,
            terminating: false,
            copied: false,
        });
        self.refresh_selection();
    }

    /// Follows the selected process into the latest snapshot, adding a sample to its history.
    pub fn refresh_selection(&mut self) {
        let Some(s) = self.monitor.selected.as_mut() else { return };
        let found = self.snapshot.processes.iter().find(|p| p.pid == s.pid && p.birth == s.birth);
        s.alive = found.is_some();
        let Some(p) = found else { return };
        s.values = p.clone();
        s.name = p.name.clone();
        if s.path.is_none() {
            s.path = sampler::executable(s.pid, s.birth);
        }
        if p.known {
            if s.cpu.len() == 60 {
                s.cpu.pop_front();
                s.memory.pop_front();
            }
            s.cpu.push_back(p.cpu as f32);
            s.memory.push_back(p.memory as f32);
        }
        let now = Instant::now();
        let io = sampler::read_io(s.pid, s.birth);
        s.io_rate = match (io, s.io) {
            (Some((r, w)), Some((then, old_r, old_w))) if r >= old_r && w >= old_w => {
                let seconds = now.duration_since(then).as_secs_f64();
                (seconds > 0.).then(|| ((r - old_r) as f64 / seconds, (w - old_w) as f64 / seconds))
            }
            _ => None,
        };
        s.io = io.map(|(r, w)| (now, r, w));
    }

    fn process_action(&mut self, action: u8) {
        let Some(s) = self.monitor.selected.as_mut() else { return };
        s.action = action;
        s.action_result = if action == 3 {
            s.path.as_deref().map_or(-9, |path| sampler::reveal(path, &mut self.monitor.launcher))
        } else {
            sampler::control(s.pid, s.birth, action == 2)
        };
        if action == 2 && s.action_result > 0 {
            s.terminating = true;
        }
    }

    fn visible_rows(&mut self, cx: &App) {
        let search = self.monitor.search.read(cx).text().to_lowercase();
        let key = (self.epoch, search, self.monitor.sort, self.monitor.ascending);
        if key == self.monitor.rows_key {
            return;
        }
        let processes = &self.snapshot.processes;
        let mut rows: Vec<usize> = (0..processes.len())
            .filter(|&i| key.1.is_empty() || processes[i].name.to_lowercase().contains(&key.1) || processes[i].pid.to_string().contains(&key.1))
            .collect();
        rows.sort_by(|&a, &b| compare(&processes[a], &processes[b], key.2, key.3));
        if key.1 != self.monitor.rows_key.1 {
            self.monitor.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        }
        self.monitor.rows = rows;
        self.monitor.rows_key = key;
    }

    fn selected_row(&self) -> Option<usize> {
        let s = self.monitor.selected.as_ref()?;
        self.monitor.rows.iter().position(|&i| {
            let p = &self.snapshot.processes[i];
            p.pid == s.pid && p.birth == s.birth
        })
    }

    fn list_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let current = self.selected_row();
        let next = match key {
            "down" => Some(current.map_or(0, |r| r + 1)),
            "up" => Some(current.map_or(0, |r| r.saturating_sub(1))),
            "escape" => {
                self.monitor.selected = None;
                None
            }
            "i" if ctrl => {
                self.monitor.show_inspector = self.monitor.selected.is_some();
                None
            }
            "enter" => {
                self.monitor.show_inspector = self.monitor.selected.is_some();
                None
            }
            _ => return,
        };
        if let Some(row) = next.filter(|&r| r < self.monitor.rows.len()) {
            let inspect = self.monitor.show_inspector;
            self.select(self.monitor.rows[row], inspect);
            self.monitor.scroll.scroll_to_item(row, gpui::ScrollStrategy::Center);
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub fn processes_page(&mut self, t: &Theme, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.visible_rows(cx);
        let panel = self.monitor.selected.is_some() && self.monitor.show_inspector && width >= 600.;
        let inspector_only = self.monitor.selected.is_some() && self.monitor.show_inspector && !panel;
        let pane_width = width - if panel { 298. } else { 0. };
        let compact = pane_width < 590.;
        let columns: Vec<(&str, u8, f32)> = [("CPU", 1, 54.), ("Memory", 2, 86.), ("Threads", 4, 56.), ("CPU time", 3, 80.), ("PID", 5, 70.)]
            .into_iter()
            .filter(|&(_, key, _)| !compact || matches!(key, 1 | 2 | 5))
            .collect();
        let mut page = col().size_full().gap(px(8.));
        let nice = self.monitor.selected.as_ref().filter(|s| s.alive).and_then(|s| crate::system::nice(s.pid));
        page = page.child(
            row()
                .h(px(30.))
                .gap(px(12.))
                .child(div().w(px(240f32.min(width - 140.))).child(self.monitor.search.clone()))
                .child(text(format!("{} processes", self.snapshot.processes.len() + self.snapshot.omitted), 11., t.muted))
                .child(div().flex_1())
                .children(nice.map(|n| text(format!("Selected nice {n}"), 11., t.muted))),
        );
        let header = {
            let (sort, ascending) = (self.monitor.sort, self.monitor.ascending);
            let header = ui::table_header(t).px(px(6.)).gap(px(4.));
            let mut cell = |label: &'static str, key: u8, w: Option<f32>| -> AnyElement {
                let arrow = if sort == key { if ascending { " ▲" } else { " ▼" } } else { "" };
                let el = ui::flat_button(t, ("sort", key as usize), false)
                    .px(px(4.))
                    .child(bold(format!("{label}{arrow}"), 11., if sort == key { t.text } else { t.muted }))
                    .on_click(click(cx, move |this, _, _| {
                        let m = &mut this.monitor;
                        if m.sort == key {
                            m.ascending = !m.ascending;
                        } else {
                            m.sort = key;
                            m.ascending = matches!(key, 0 | 5);
                        }
                    }));
                match w {
                    Some(w) => div().w(px(w + 8.)).flex().justify_end().child(el).into_any_element(),
                    None => div().flex_1().min_w_0().child(el).into_any_element(),
                }
            };
            let mut cells = vec![cell("Name", 0, None)];
            for &(label, key, w) in &columns {
                cells.push(cell(label, key, Some(w)));
            }
            header.children(cells)
        };
        let theme = *t;
        let selected_row = self.selected_row();
        let list = uniform_list(
            "process-list",
            self.monitor.rows.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let t = theme;
                range
                    .map(|r| {
                        let index = this.monitor.rows[r];
                        let p = &this.snapshot.processes[index];
                        let selected = selected_row == Some(r);
                        let (fg, muted) = (t.text, t.muted);
                        let dash = |value: String, known: bool| if known { value } else { "—".into() };
                        let values = columns.iter().map(|&(_, key, w)| {
                            let (value, color) = match key {
                                1 => (dash(sampler::format(p.cpu, 3), p.known), if p.cpu > 0. { fg } else { muted }),
                                2 => (dash(sampler::format(p.memory as f64, 1), p.known), fg),
                                4 => (p.threads.to_string(), muted),
                                3 => (dash(sampler::format(p.seconds, 4), p.known), muted),
                                _ => (p.pid.to_string(), muted),
                            };
                            div().w(px(w)).flex().justify_end().child(text(value, 12., color))
                        });
                        let hover = if selected { t.accent_soft } else { t.hover };
                        row()
                            .id(("process", r))
                            .relative()
                            .w_full()
                            .h(px(28.))
                            .px(px(10.))
                            .gap(px(12.))
                            .border_b_1()
                            .border_color(rgb(t.divider))
                            .bg(rgb(if selected { t.accent_soft } else { t.surface }))
                            .hover(move |s| s.bg(rgb(hover)))
                            .when(selected, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(rgb(t.accent))))
                            .child(div().flex_1().min_w_0().overflow_hidden().child(text(p.name.clone(), 12., fg).whitespace_nowrap().when(selected, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))))
                            .children(values)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                window.focus(&this.monitor.list_focus);
                                let inspect = true;
                                this.select(index, inspect);
                                cx.notify();
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    let inspect = this.monitor.selected.is_some() && this.monitor.show_inspector;
                                    this.select(index, inspect);
                                    this.monitor.menu = Some(event.position);
                                    cx.notify();
                                }),
                            )
                    })
                    .collect()
            }),
        )
        .track_scroll(self.monitor.scroll.clone())
        .flex_1();
        let focused = self.monitor.list_focus.is_focused(window);
        let table = col()
            .w(px(pane_width))
            .h_full()
            .gap(px(6.))
            .child(
                col()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(t.divider))
                    .bg(rgb(t.surface))
                    .overflow_hidden()
                    .child(header)
                    .when(self.monitor.rows.is_empty(), |d| d.child(div().p(px(12.)).child(text("No matching processes", 12., t.muted))))
                    .child(
                        col()
                            .id("process-table")
                            .track_focus(&self.monitor.list_focus)
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.list_key(event, cx)))
                            .flex_1()
                            .min_h_0()
                            .border_1()
                            .border_color(if focused { rgb(t.accent).into() } else { gpui::transparent_black() })
                            .child(list),
                    ),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(text(format!("{} shown · — means access restricted", self.monitor.rows.len()), 11., t.muted))
                    .child(div().flex_1())
                    .when(!compact, |d| d.child(text("CPU 100% = one core · ↑↓ select · Enter inspect", 11., t.muted))),
            )
            .children(
                self.monitor
                    .selected
                    .as_ref()
                    .filter(|s| s.action_result != 0 && !self.monitor.show_inspector)
                    .map(|s| ui::status(t, if s.action_result > 0 { Tone::Ok } else { Tone::Danger }, action_message(s))),
            );
        page.child(
            row()
                .flex_1()
                .min_h_0()
                .items_start()
                .gap(px(14.))
                .when(!inspector_only, |d| d.child(table))
                .when(panel, |d| d.child(self.inspector(t, 284., cx)))
                .when(inspector_only, |d| d.child(self.inspector(t, width, cx))),
        )
        .into_any_element()
    }

    fn selection_graph(&self, t: &Theme, s: &Selection, memory: bool, width: f32) -> impl IntoElement {
        let color = if memory { GREEN } else { BLUE };
        let samples = if memory { &s.memory } else { &s.cpu };
        let peak = samples.iter().copied().fold(if memory { 1.0 } else { 100.0 }, f32::max);
        let buckets = (((width - 48.) / 8.) as usize).clamp(12, 30);
        let missing = 60 - samples.len();
        let values = (0..buckets)
            .map(|i| {
                let (begin, end) = (i * 60 / buckets, (i + 1) * 60 / buckets);
                let level = (begin.max(missing)..end).map(|k| samples[k - missing]).fold(-1.0, f32::max);
                (level, -1.0)
            })
            .collect();
        let value = if memory { sampler::format(s.values.memory as f64, 1) } else { sampler::format(s.values.cpu, 3) };
        col()
            .w_full()
            .p(px(12.))
            .gap(px(9.))
            .rounded(px(6.))
            .bg(rgb(t.background))
            .child(
                row()
                    .justify_between()
                    .child(bold(if memory { "Memory" } else { "CPU" }, 12., t.text))
                    .child(text(if s.values.known { value } else { "—".into() }, 12., t.text)),
            )
            .child(ui::history_chart(t, values, Some(peak), color, 40.))
    }

    fn inspector(&self, t: &Theme, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(s) = self.monitor.selected.as_ref() else { return div().into_any_element() };
        let disabled = !s.alive || s.birth == 0 || s.terminating;
        let detail = |label: &str, value: String| {
            row().justify_between().gap(px(5.)).child(text(label.to_string(), 11., t.muted)).child(text(value, 12., t.text))
        };
        let known = |value: String| if s.values.known { value } else { "—".into() };
        let io = |total: Option<u64>, rate: Option<f64>| {
            let Some(total) = total else { return row().child(text("—", 12., t.text)) };
            row()
                .gap(px(5.))
                .child(text(rate.map_or("Measuring…".into(), |r| sampler::format(r, 2)), 10., t.muted))
                .child(text(sampler::format(total as f64, 1), 12., t.text))
        };
        let action = |id: &'static str, label: &'static str, code: u8, cx: &mut Context<Self>| {
            button(t, id, label, false, false)
                .flex_1()
                .when(code == 2, |d| d.text_color(rgb(t.danger)))
                .when(disabled, |d| d.opacity(0.5))
                .on_click(click(cx, move |this, _, _| {
                    if !disabled {
                        this.process_action(code);
                    }
                }))
        };
        let path = s.path.clone();
        col()
            .id("process-details")
            .w(px(width))
            .h_full()
            .flex_none()
            .overflow_y_scroll()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(t.divider))
            .bg(rgb(t.surface))
            .child(
                row()
                    .gap(px(10.))
                    .child(col().flex_1().min_w_0().gap(px(4.)).child(bold(s.name.clone(), 14., t.text)).child(text(format!("PID {}", s.pid), 11., t.muted)))
                    .child(button(t, "close-process", "×", false, false).on_click(click(cx, |this, _, _| this.monitor.selected = None))),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(action("quit-process", "Quit", 1, cx))
                    .child(action("force-quit-process", "Force Quit", 2, cx))
                    .child(button(t, "show-process-file", "Folder", false, false).when(path.is_none(), |d| d.opacity(0.5)).on_click(click(cx, |this, _, _| {
                        this.process_action(3)
                    }))),
            )
            .when(s.action_result != 0, |d| d.child(ui::status(t, if s.action_result > 0 { Tone::Ok } else { Tone::Danger }, action_message(s))))
            .child(self.selection_graph(t, s, false, width - 32.))
            .child(self.selection_graph(t, s, true, width - 32.))
            .child(ui::label(t, "Details"))
            .child(detail("CPU time", known(sampler::format(s.values.seconds, 4))))
            .child(detail("Threads", s.values.threads.to_string()))
            .child(detail("Resident memory", known(sampler::format(s.values.memory as f64, 1))))
            .child(detail("Virtual memory", known(sampler::format(s.values.virt as f64, 1))))
            .child(row().justify_between().child(text("Read I/O", 11., t.muted)).child(io(s.io.map(|i| i.1), s.io_rate.map(|r| r.0))))
            .child(row().justify_between().child(text("Written I/O", 11., t.muted)).child(io(s.io.map(|i| i.2), s.io_rate.map(|r| r.1))))
            .child(
                row().justify_between().child(text("State", 11., t.muted)).child(text(
                    if !s.alive { "Exited" } else if s.terminating { "Stopping" } else { "Running" },
                    12.,
                    if s.alive { t.text } else { t.warn },
                )),
            )
            .child(
                row().justify_between().child(ui::label(t, "Executable")).when_some(path.clone(), |d, path| {
                    d.child(button(t, "copy-path", if s.copied { "Copied" } else { "Copy" }, false, false).on_click(click(cx, move |this, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                        if let Some(s) = this.monitor.selected.as_mut() {
                            s.copied = true;
                        }
                    })))
                }),
            )
            .child(
                div()
                    .p(px(9.))
                    .rounded(px(7.))
                    .bg(rgb(t.background))
                    .child(text(path.unwrap_or_else(|| "Access restricted".into()), 11., t.muted)),
            )
            .child(text("History since selection · 60 samples", 10., t.muted))
            .when(!s.alive, |d| d.child(ui::status(t, Tone::Warn, "Process exited. Showing the last observed values.")))
            .into_any_element()
    }

    pub fn process_menu(&self, t: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let position = self.monitor.menu.filter(|_| self.page == 1)?;
        let s = self.monitor.selected.as_ref()?;
        let disabled = !s.alive || s.birth == 0 || s.terminating;
        let no_path = s.path.is_none();
        let items: [(String, bool, u8); 7] = [
            (format!("Quit \"{}\"", s.name), disabled, 0),
            ("Force Quit".into(), disabled, 1),
            ("Inspect    Ctrl+I".into(), false, 3),
            ("Show in File Manager".into(), no_path, 4),
            ("Copy PID".into(), false, 6),
            ("Copy Path".into(), no_path, 7),
            (format!("Show Only \"{}\"", s.name), false, 9),
        ];
        let menu = col()
            .min_w(px(200.))
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(t.border))
            .bg(rgb(t.surface))
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.monitor.menu = None;
                cx.notify();
            }))
            .children(items.into_iter().map(|(label, off, code)| {
                ui::flat_button(t, ("menu", code as usize), false)
                    .px(px(10.))
                    .py(px(5.))
                    .when(off, |d| d.opacity(0.5))
                    .child(text(label, 13., t.text))
                    .on_click(click(cx, move |this, _, cx| {
                        this.monitor.menu = None;
                        if off {
                            return;
                        }
                        let Some(s) = this.monitor.selected.as_mut() else { return };
                        match code {
                            0 => this.process_action(1),
                            1 => this.process_action(2),
                            3 => this.monitor.show_inspector = true,
                            4 => this.process_action(3),
                            6 => cx.write_to_clipboard(ClipboardItem::new_string(s.pid.to_string())),
                            7 => {
                                s.copied = true;
                                cx.write_to_clipboard(ClipboardItem::new_string(s.path.clone().unwrap_or_default()));
                            }
                            _ => {
                                let name = s.name.clone();
                                this.monitor.search.update(cx, |search, cx| search.set_text(&name, cx));
                            }
                        }
                    }))
            }));
        Some(deferred(anchored().position(position).child(menu)).with_priority(1).into_any_element())
    }

    fn section(&self, t: &Theme, title: &str) -> impl IntoElement {
        bold(title.to_string(), 13., t.text)
    }

    /// Top processes by CPU (key 1) or memory (key 2); a click opens them in the process table.
    fn rank(&self, t: &Theme, width: f32, key: u8, title: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let cpu = key == 1;
        let color = if cpu { BLUE } else { GREEN };
        let processes = &self.snapshot.processes;
        let top = ranked(processes, key, 8);
        let columns = if width >= 840. { 2 } else { 1 };
        let cell = (width - 36. - (columns - 1) as f32 * 16.) / columns as f32;
        let scale = top.first().map_or(100., |&i| processes[i].cpu.max(100.));
        let show_all = move |this: &mut GooseTune| {
            this.page = 1;
            this.monitor.sort = key;
            this.monitor.ascending = false;
        };
        let mut card = col().w(px(width)).p(px(16.)).gap(px(if cpu { 8. } else { 10. })).rounded(px(8.)).border_1().border_color(rgb(t.divider)).bg(rgb(t.surface)).child(
            row().justify_between().child(self.section(t, title)).child(
                ui::flat_button(t, ("show-all", key as usize), false).px(px(8.)).py(px(4.)).child(text("Show all ›", 12., t.muted)).on_click(click(
                    cx,
                    move |this, _, cx| {
                        show_all(this);
                        this.monitor.selected = None;
                        this.monitor.search.update(cx, |s, cx| s.set_text("", cx));
                    },
                )),
            ),
        );
        if cpu {
            card = card.child(text("100% = one logical processor", 11., t.muted));
        }
        for chunk in top.chunks(columns) {
            card = card.child(row().gap(px(16.)).children(chunk.iter().map(|&index| {
                let p = &processes[index];
                let value = if p.known { sampler::format(if cpu { p.cpu } else { p.memory as f64 }, if cpu { 3 } else { 1 }) } else { "—".into() };
                ui::flat_button(t, ("rank", key as usize * 100_000 + p.pid as usize), false)
                    .w(px(cell))
                    .p(px(5.))
                    .child(
                        col()
                            .gap(px(4.))
                            .child(row().gap(px(8.)).child(div().flex_1().min_w_0().overflow_hidden().child(text(p.name.clone(), 12., t.text))).child(text(value, 12., t.text)))
                            .when(cpu, |d| d.child(bar(t, p.cpu / scale, color, 5.))),
                    )
                    .on_click(click(cx, move |this, _, cx| {
                        this.select(index, true);
                        show_all(this);
                        this.monitor.search.update(cx, |s, cx| s.set_text("", cx));
                    }))
            })));
        }
        card
    }

    pub fn cpu_page(&self, t: &Theme, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.snapshot;
        let wide = width >= 840.;
        let metric = |label: &str, value: f64, color: u32| col().flex_1().gap(px(3.)).child(text(label.to_string(), 12., t.muted)).child(text(sampler::format(value, 3), 14., color));
        let summary = col()
            .w_full()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(t.divider))
            .bg(rgb(t.surface))
            .child(row().justify_between().child(self.section(t, "CPU")).child(text(format!("{} logical processors", s.logical_cpus), 11., t.muted)))
            .child(text(s.chip.clone(), 12., t.muted))
            .child(
                row()
                    .gap(px(16.))
                    .items_end()
                    .child(
                        col().w(px(if wide { 190. } else { 150. })).child(text("Total usage", 12., t.muted)).child(if self.history.len() == 0 {
                            text("Measuring…", 26., t.text)
                        } else {
                            bold(sampler::format(s.cpu, 3), 36., t.text)
                        }),
                    )
                    .child(metric("User", s.user_cpu, BLUE))
                    .child(metric("System", s.system_cpu, SECOND))
                    .when(wide, |d| d.child(metric("Idle", (100. - s.cpu).max(0.), t.text))),
            )
            .child(ui::history_chart(t, ui::buckets(&self.history, 0, None, width - 36., 60), Some(100.), BLUE, 148.));
        let side = width >= 900.;
        let cores_width = if side { (width - 14.) * 0.62 } else { width };
        let columns = (((cores_width - 28.) / 130.) as usize).clamp(1, 6);
        let mut cores = col()
            .w(px(cores_width))
            .p(px(16.))
            .gap(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(t.divider))
            .bg(rgb(t.surface))
            .child(row().justify_between().child(self.section(t, "Logical Processors")).child(text(s.cores.len().to_string(), 11., t.muted)));
        if s.cores.is_empty() {
            let waiting = if s.cores_attempted { "Per-processor counters are unavailable." } else { "Waiting for the next CPU sample…" };
            cores = cores.child(text(waiting, 13., t.text));
        } else {
            for chunk in s.cores.chunks(columns) {
                cores = cores.child(row().gap(px(8.)).children(chunk.iter().map(|&(id, usage)| {
                    col()
                        .flex_1()
                        .p(px(6.))
                        .gap(px(4.))
                        .child(
                            row()
                                .justify_between()
                                .child(text(format!("CPU {id}"), 11., t.muted))
                                .child(text(usage.map_or("—".into(), |u| sampler::format(u, 3)), 11., if usage.is_some() { t.text } else { t.muted })),
                        )
                        .child(bar(t, usage.unwrap_or(0.) / 100., BLUE, 5.))
                })).children((chunk.len()..columns).map(|_| div().flex_1())));
            }
            cores = cores.child(text("Current usage · 100% = one logical processor.", 10., t.muted));
        }
        if s.cores_omitted > 0 {
            cores = cores.child(ui::status(t, Tone::Warn, "Some logical processors are omitted (128-processor capacity)."));
        }
        let rank_width = if side { width - cores_width - 14. } else { width };
        col()
            .gap(px(14.))
            .child(summary)
            .child(if side {
                row().items_start().gap(px(14.)).child(cores).child(self.rank(t, rank_width, 1, "Top CPU Processes", cx)).into_any_element()
            } else {
                col().gap(px(14.)).child(cores).child(self.rank(t, rank_width, 1, "Top CPU Processes", cx)).into_any_element()
            })
    }

    fn memory_summary(&self, t: &Theme, kind: usize) -> impl IntoElement {
        let s = &self.snapshot;
        let physical = s.mem_used / s.mem_total.max(1.);
        let metric = |title: &str, value: f64| col().gap(px(3.)).child(text(title.to_string(), 12., t.muted)).child(bold(sampler::format(value, 1), 14., t.text));
        let card = col().flex_1().h(px(222.)).p(px(16.)).gap(px(12.)).rounded(px(8.)).border_1().border_color(rgb(t.divider)).bg(rgb(t.surface)).overflow_hidden();
        match kind {
            0 | 1 => {
                let (title, ratio, used, limit, note, color) = if kind == 0 {
                    ("Memory by Type", physical, ("In use", s.mem_used), ("Available", s.mem_free), "Physical memory · used / available", GREEN)
                } else {
                    let ratio = s.commit_used / s.commit_limit.max(1.);
                    ("Commit Utilization", ratio, ("Committed", s.commit_used), ("Commit limit", s.commit_limit), "Committed bytes / system commit limit", TEAL)
                };
                card.child(self.section(t, title))
                    .child(row().gap(px(14.)).child(ring(t, ratio, color, 108.)).child(col().gap(px(12.)).child(metric(used.0, used.1)).child(metric(limit.0, limit.1))))
                    .child(text(note, 10., t.muted))
            }
            _ => card
                .child(self.section(t, "Available Memory"))
                .child(text(sampler::format(s.mem_free, 1), 30., t.text))
                .child(bar(t, 1. - physical, TEAL, 9.))
                .child(row().justify_between().child(text("Cached", 12., t.muted)).child(text(sampler::format(s.mem_cache, 1), 12., t.text)))
                .child(text("Available for apps and the system.", 11., t.muted)),
        }
    }

    pub fn memory_page(&self, t: &Theme, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.snapshot;
        let wide = width >= 840.;
        let metric = |title: &str, value: f64| col().flex_1().gap(px(3.)).child(text(title.to_string(), 12., t.muted)).child(bold(sampler::format(value, 1), 14., t.text));
        let summary = col()
            .w_full()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(t.divider))
            .bg(rgb(t.surface))
            .child(row().justify_between().child(self.section(t, "Memory")).child(text("History: % in use, last 60 s", 11., t.muted)))
            .child(
                row()
                    .gap(px(16.))
                    .items_end()
                    .child(
                        col()
                            .w(px(if wide { 190. } else { 150. }))
                            .child(text(format!("In use of {}", sampler::format(s.mem_total, 1)), 12., t.muted))
                            .child(bold(sampler::format(s.mem_used, 1), if wide { 36. } else { 28. }, t.text)),
                    )
                    .child(metric("Available", s.mem_free))
                    .child(metric("Cached", s.mem_cache))
                    .when(wide, |d| d.child(metric("Committed", s.commit_used))),
            )
            .child(bar(t, s.mem_used / s.mem_total.max(1.), GREEN, 9.))
            .child(ui::history_chart(t, ui::buckets(&self.history, 1, None, width - 36., 60), Some(100.), GREEN, 148.));
        let summaries = (0..3).map(|k| self.memory_summary(t, k));
        let processes = &self.snapshot.processes;
        let top = ranked(processes, 2, if wide { 6 } else { 3 });
        let total: f64 = top.iter().map(|&i| processes[i].memory as f64).sum();
        let mut tiles = col()
            .w_full()
            .p(px(16.))
            .gap(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(t.divider))
            .bg(rgb(t.surface))
            .child(row().justify_between().child(self.section(t, "Memory by Process")).child(text(format!("{} shown", sampler::format(total, 1)), 11., t.muted)));
        if total <= 0. {
            tiles = tiles.child(text("No readable process memory counters.", 13., t.text));
        } else {
            // A minimum width keeps tiny entries legible; the rest is proportional to memory.
            let available = width - 36. - (top.len() - 1) as f32 * 5.;
            let minimum = 92f32.min(available / top.len() as f32);
            let flexible = (available - minimum * top.len() as f32).max(0.);
            tiles = tiles.child(row().h(px(138.)).gap(px(5.)).children(top.iter().map(|&index| {
                let p = &processes[index];
                ui::flat_button(t, ("tile", p.pid as usize), false)
                    .w(px(minimum + flexible * (p.memory as f64 / total) as f32))
                    .h_full()
                    .p(px(10.))
                    .bg(rgb(t.hover))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .overflow_hidden()
                    .child(bold(p.name.clone(), 11., t.text))
                    .child(text(if p.known { sampler::format(p.memory as f64, 1) } else { "—".into() }, 11., t.muted))
                    .on_click(click(cx, move |this, _, cx| {
                        this.select(index, true);
                        this.page = 1;
                        this.monitor.search.update(cx, |s, cx| s.set_text("", cx));
                    }))
            })));
        }
        col()
            .gap(px(14.))
            .child(summary)
            .child(if wide { row().gap(px(14.)).children(summaries).into_any_element() } else { col().gap(px(14.)).children(summaries).into_any_element() })
            .child(tiles)
            .child(self.rank(t, width, 2, "Using the Most Memory", cx))
    }

    pub fn detail_page(&self, t: &Theme, disk: bool) -> impl IntoElement {
        let s = &self.snapshot;
        let (series, color) = if disk { (2, TEAL) } else { (4, BLUE) };
        let (first, second) = if disk { (s.disk_read, s.disk_write) } else { (s.net_in, s.net_out) };
        let rates = ui::buckets(&self.history, series, Some(series + 1), 800., 60);
        let info = if disk {
            col()
                .gap(px(12.))
                .child(bold("System volume", 15., color))
                .child(text("/", 13., t.text))
                .child(
                    row()
                        .gap(px(12.))
                        .child(text("Free", 13., t.text))
                        .child(reading(t, Some(s.disk_free), 1, 13.))
                        .child(text("Capacity", 13., t.text))
                        .child(reading(t, Some(s.disk_total), 1, 13.)),
                )
                .child(text("I/O graph combines physical disks. Free space refers to the system volume.", 13., t.text))
        } else {
            col()
                .gap(px(12.))
                .child(bold("Active hardware adapters", 15., color))
                .child(text("Download and upload rates exclude loopback and tunnel interfaces.", 13., t.text))
        };
        col()
            .gap(px(14.))
            .child(
                col()
                    .p(px(16.))
                    .gap(px(14.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(t.divider))
                    .bg(rgb(t.surface))
                    .child(self.section(t, if disk { "Disk" } else { "Network" }))
                    .child(
                        row()
                            .gap(px(14.))
                            .child(text(if disk { "Read" } else { "Download" }, 13., color))
                            .child(text(sampler::format(first, 2), 30., t.text))
                            .child(text(if disk { "Write" } else { "Upload" }, 13., ui::SECOND))
                            .child(text(sampler::format(second, 2), 30., t.text)),
                    )
                    .child(ui::history_chart(t, rates, None, color, 180.))
                    .child(text("Automatic scale · stacked rates · newest sample at right", 11., t.muted)),
            )
            .child(col().p(px(16.)).rounded(px(8.)).border_1().border_color(rgb(t.divider)).bg(rgb(t.surface)).child(info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, cpu: f64, known: bool) -> Process {
        Process { pid, cpu, known, name: format!("p{pid}"), ..Default::default() }
    }

    #[test]
    fn unknown_counters_sort_last_in_both_directions() {
        let rows = [process(1, 5.0, false), process(2, 1.0, true), process(3, 9.0, true)];
        assert_eq!(ranked(&rows, 1, 3), vec![2, 1, 0]);
        let mut order = vec![0, 1, 2];
        order.sort_by(|&a, &b| compare(&rows[a], &rows[b], 1, true));
        assert_eq!(order, vec![1, 2, 0]);
        order.sort_by(|&a, &b| compare(&rows[a], &rows[b], 5, false));
        assert_eq!(order, vec![2, 1, 0]);
    }
}
