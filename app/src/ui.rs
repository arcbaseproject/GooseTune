//! Theme, layout helpers and charts shared by every page.
use gpui::{
    Div, ElementId, FontWeight, Global, PathBuilder, Pixels, SharedString, Stateful, canvas, div, point,
    prelude::*, px, relative, rgb,
};

use crate::sampler::{self, History};

#[derive(Clone, Copy)]
pub struct Theme {
    pub background: u32,
    pub surface: u32,
    pub hover: u32,
    pub pressed: u32,
    /// Control outlines.
    pub border: u32,
    /// Hairlines between rows and around panels.
    pub divider: u32,
    pub text: u32,
    pub muted: u32,
    /// The single accent, for selection and primary actions.
    pub accent: u32,
    pub accent_text: u32,
    /// Selected-row and selected-item fill.
    pub accent_soft: u32,
    pub ok: u32,
    pub warn: u32,
    pub danger: u32,
}

impl Global for Theme {}

// Chart series colors. Warning colors live on `Theme` and stay out of charts.
pub const BLUE: u32 = 0x5b9be6;
pub const GREEN: u32 = 0x4fb39a;
pub const TEAL: u32 = 0x5fb4c9;
pub const SECOND: u32 = 0xa28ee0;

impl Theme {
    pub fn new(light: bool, blue: bool) -> Self {
        let mut t = if light {
            Theme {
                background: 0xf2f3f5, surface: 0xffffff, hover: 0xeceef1, pressed: 0xe0e3e7, border: 0xc4c9d0,
                divider: 0xe1e4e8, text: 0x1b1f24, muted: 0x58616c, accent: 0x2f353d, accent_text: 0xffffff,
                accent_soft: 0xe3e6ea, ok: 0x1d7a4c, warn: 0x8f5a00, danger: 0xb93434,
            }
        } else {
            Theme {
                background: 0x16181b, surface: 0x1e2024, hover: 0x282b30, pressed: 0x31353b, border: 0x41464e,
                divider: 0x2b2e34, text: 0xe6e8eb, muted: 0x9ba1aa, accent: 0xc8ccd2, accent_text: 0x16181b,
                accent_soft: 0x30343a, ok: 0x5cc48f, warn: 0xe5ad48, danger: 0xf07474,
            }
        };
        if blue {
            (t.accent, t.accent_text, t.accent_soft) =
                if light { (0x2360b0, 0xffffff, 0xdfe9f7) } else { (0x6aa6ea, 0x0e1520, 0x1f3249) };
        }
        t
    }
}

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub fn col() -> Div {
    div().flex().flex_col()
}

pub fn text(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div().text_size(px(size)).text_color(rgb(color)).child(s.into())
}

pub fn bold(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    text(s, size, color).font_weight(FontWeight::SEMIBOLD)
}

/// Tabular figures, so live numbers keep their width. Set once at the root; children inherit it.
pub fn tabular(mut d: Stateful<Div>) -> Stateful<Div> {
    d.text_style().get_or_insert_with(Default::default).font_features =
        Some(gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])));
    d
}

/// A bordered panel, the page body's main grouping.
pub fn card(t: &Theme) -> Div {
    col().w_full().gap(px(12.)).p(px(16.)).rounded(px(8.)).border_1().border_color(rgb(t.divider)).bg(rgb(t.surface)).overflow_hidden()
}

/// A card's title row: title on the left, optional muted note on the right.
pub fn card_title(t: &Theme, title: impl Into<SharedString>, note: Option<SharedString>) -> Div {
    row().w_full().gap(px(8.)).child(bold(title, 13., t.text)).child(div().flex_1()).children(note.map(|n| text(n, 11., t.muted)))
}

/// A small muted heading inside a card.
pub fn label(t: &Theme, s: impl Into<SharedString>) -> Div {
    bold(s, 11., t.muted)
}

/// A labelled row: fixed-width muted label, then the value or control.
pub fn field(t: &Theme, name: impl Into<SharedString>, value: impl IntoElement) -> Div {
    row()
        .w_full()
        .items_start()
        .gap(px(12.))
        .child(row().w(px(140.)).min_h(px(28.)).flex_none().child(text(name, 12., t.muted)))
        .child(col().flex_1().min_w_0().min_h(px(28.)).justify_center().child(value))
}

pub fn divider(t: &Theme) -> Div {
    div().w_full().h(px(1.)).flex_none().bg(rgb(t.divider))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Info,
    Busy,
    Ok,
    Warn,
    Danger,
}

/// A status message with a leading dot in the tone's color; sits beside the control it reports on.
pub fn status(t: &Theme, tone: Tone, message: impl Into<SharedString>) -> Div {
    let color = match tone {
        Tone::Info | Tone::Busy => t.muted,
        Tone::Ok => t.ok,
        Tone::Warn => t.warn,
        Tone::Danger => t.danger,
    };
    row()
        .gap(px(6.))
        .min_w_0()
        .child(div().size(px(7.)).flex_none().rounded(px(4.)).bg(rgb(color)).when(tone == Tone::Busy, |d| d.opacity(0.6)))
        .child(text(message, 12., if tone == Tone::Info || tone == Tone::Busy { t.muted } else { color }))
}

/// A focusable push button; attach `.on_click`. Enter and Space activate it when focused.
/// `selected` marks the chosen option of a group; `primary` is the action that applies a change.
pub fn button(t: &Theme, id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool, primary: bool) -> Stateful<Div> {
    let (bg, fg, edge) = if primary {
        (t.accent, t.accent_text, t.accent)
    } else if selected {
        (t.accent_soft, t.text, t.accent)
    } else {
        (t.surface, t.text, t.border)
    };
    let hover = if primary { t.accent } else { t.pressed };
    let ring = if primary { t.text } else { t.accent };
    div()
        .id(id.into())
        .tab_index(0)
        .flex_none()
        .h(px(28.))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(edge))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(12.))
        .when(primary, |d| d.font_weight(FontWeight::SEMIBOLD))
        .cursor_pointer()
        .hover(move |s| if primary { s.opacity(0.9) } else { s.bg(rgb(hover)) })
        .focus(move |s| s.border_color(rgb(ring)).border_2())
        .child(label.into())
}

/// A flat button for tabs and navigation.
pub fn flat_button(t: &Theme, id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    let (hover, accent) = (t.hover, t.accent);
    div()
        .id(id.into())
        .tab_index(0)
        .flex_none()
        .rounded(px(6.))
        .border_1()
        .border_color(gpui::transparent_black())
        .when(selected, |d| d.bg(rgb(t.accent_soft)))
        .cursor_pointer()
        .hover(move |s| if selected { s } else { s.bg(rgb(hover)) })
        .focus(move |s| s.border_color(rgb(accent)))
}

/// A table header row; pair with `table_row` and `num_cell`.
pub fn table_header(t: &Theme) -> Div {
    row().w_full().h(px(30.)).px(px(10.)).gap(px(12.)).flex_none().bg(rgb(t.hover)).border_b_1().border_color(rgb(t.divider))
}

pub fn table_row(t: &Theme) -> Div {
    row().w_full().min_h(px(30.)).px(px(10.)).gap(px(12.)).flex_none().border_b_1().border_color(rgb(t.divider))
}

/// A right-aligned fixed-width cell for numbers.
pub fn num_cell(width: f32, content: impl IntoElement) -> Div {
    div().w(px(width)).flex_none().flex().justify_end().child(content)
}

/// Muted labels under a chart: the time span on the left, the scale on the right.
pub fn chart_caption(t: &Theme, span: impl Into<SharedString>, scale: impl Into<SharedString>) -> Div {
    row().w_full().justify_between().child(text(span, 10., t.muted)).child(text(scale, 10., t.muted))
}

/// A value in a format from `sampler::format`, or "Unavailable".
pub fn reading(t: &Theme, value: Option<f64>, style: u8, size: f32) -> Div {
    match value {
        Some(v) if v >= 0.0 => text(sampler::format(v, style), size, t.text),
        _ => text("Unavailable", size, t.muted),
    }
}

pub fn attribute(t: &Theme, label: &str, path: &str) -> Div {
    row()
        .gap(px(12.))
        .w_full()
        .min_h(px(28.))
        .child(text(label.to_string(), 12., t.muted).w(px(140.)).flex_none())
        .child(match crate::system::read_line(path) {
            Some(value) => text(value, 12., t.text).min_w_0(),
            None => text("Unavailable", 12., t.muted),
        })
}

/// A horizontal meter filled to `ratio` (0–1).
pub fn bar(t: &Theme, ratio: f64, color: u32, height: f32) -> Div {
    div()
        .w_full()
        .h(px(height))
        .rounded(px(height / 2.))
        .bg(rgb(t.pressed))
        .child(div().h_full().rounded(px(height / 2.)).bg(rgb(color)).w(relative(ratio.clamp(0.0, 1.0) as f32)))
}

/// A circular meter filled clockwise from the top to `ratio` (0–1).
pub fn ring(t: &Theme, ratio: f64, color: u32, diameter: f32) -> impl IntoElement {
    let (track, ratio) = (t.pressed, ratio.clamp(0.0, 1.0) as f32);
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let radius = diameter / 2. - 6.;
        let center = bounds.center();
        let at = |turn: f32| {
            let angle = turn * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            point(center.x + px(radius * angle.cos()), center.y + px(radius * angle.sin()))
        };
        let arc = |from: f32, to: f32| {
            let mut path = PathBuilder::stroke(px(10.));
            path.move_to(at(from));
            // Arcs over half a turn are split so each segment's direction is unambiguous.
            let middle = (from + to) / 2.;
            for end in [middle, to] {
                path.arc_to(point(px(radius), px(radius)), px(0.), false, true, at(end));
            }
            path.build().ok()
        };
        if let Some(path) = arc(0., 0.9999) {
            window.paint_path(path, rgb(track));
        }
        if ratio > 0.001
            && let Some(path) = arc(0., ratio.min(0.9999))
        {
            window.paint_path(path, rgb(color));
        }
    })
    .size(px(diameter))
    .flex_none()
}

/// Buckets from `History` (pairs of first and optional second series) fitted to a width.
pub fn buckets(history: &History, series: usize, second: Option<usize>, width: f32, span: usize) -> Vec<(f32, f32)> {
    let count = span.min((((width - 24.) / 8.) as usize).clamp(12, 180));
    (0..count)
        .map(|i| {
            let value = |s: usize| history.bucket(s, i, count, span).map_or(-1.0, |v| v as f32);
            (value(series), second.map_or(-1.0, value))
        })
        .collect()
}

/// Vertical bars, one per bucket, with the second series stacked above the first.
/// `peak` of `None` scales to the largest stacked value.
pub fn history_chart(t: &Theme, values: Vec<(f32, f32)>, peak: Option<f32>, color: u32, height: f32) -> impl IntoElement {
    let peak = peak.unwrap_or_else(|| values.iter().map(|(a, b)| a.max(0.) + b.max(0.)).fold(1.0, f32::max));
    let grid = t.divider;
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        for tick in 0..3 {
            let y = bounds.top() + px(tick as f32 * (h - 1.) / 2.);
            window.paint_quad(gpui::fill(gpui::Bounds::new(point(bounds.left(), y), gpui::size(bounds.size.width, px(1.))), rgb(grid)));
        }
        let slot = w / values.len().max(1) as f32;
        for (i, &(a, b)) in values.iter().enumerate() {
            let x = bounds.left() + px(i as f32 * slot + slot * 0.15);
            let mut top = bounds.bottom();
            for (value, tint) in [(a, color), (b, SECOND)] {
                if value <= 0. {
                    continue;
                }
                let tall = Pixels::from((value / peak).min(1.) * (h - 2.)).max(px(1.));
                let origin = point(x, top - tall);
                window.paint_quad(gpui::fill(gpui::Bounds::new(origin, gpui::size(px(slot * 0.7), tall)), rgb(tint)));
                top -= tall;
            }
        }
    })
    .w_full()
    .h(px(height))
}

/// A line through 0–100 values, with missing buckets left as gaps.
pub fn line_chart(t: &Theme, values: Vec<f32>, color: u32, height: f32) -> impl IntoElement {
    let (accent, grid) = (color, t.divider);
    canvas(|_, _, _| {}, move |bounds, _, window, _| {
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        for tick in 0..3 {
            let y = bounds.top() + px(5. + tick as f32 * (h - 10.) / 2.);
            window.paint_quad(gpui::fill(gpui::Bounds::new(point(bounds.left(), y), gpui::size(bounds.size.width, px(1.))), rgb(grid)));
        }
        let at = |i: usize, v: f32| {
            point(bounds.left() + px(i as f32 * w / (values.len().max(2) - 1) as f32), bounds.top() + px(h - 5. - v.min(100.) / 100. * (h - 10.)))
        };
        let mut path = PathBuilder::stroke(px(2.));
        let mut drawn = false;
        for i in 1..values.len() {
            if values[i - 1] >= 0. && values[i] >= 0. {
                path.move_to(at(i - 1, values[i - 1]));
                path.line_to(at(i, values[i]));
                drawn = true;
            }
        }
        if drawn && let Ok(path) = path.build() {
            window.paint_path(path, rgb(accent));
        }
    })
    .w_full()
    .h(px(height))
}
