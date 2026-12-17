//! The controls of the HeMi apps (in the Fluent style of Windows 11) painted in egui – the same as in HeMiUnlocker (not every option is used here).
#![allow(dead_code)]

use crate::theme::{self, Palette, glyph};
use eframe::egui::{
    self, Align, Align2, Color32, Layout, Margin, RichText, Sense, Stroke, StrokeKind, pos2, vec2,
};

pub const CONTROL_RADIUS: u8 = 8;
pub const CARD_RADIUS: u8 = 10;

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Success,
    Caution,
    Critical,
}

pub fn section(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::semibold(14.0))
            .color(p.text),
    );
    ui.add_space(4.0);
}

/// A card of the settings: the card colour, a thin frame, rounded corners.
pub fn card<R>(ui: &mut egui::Ui, p: &Palette, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_stroke))
        .corner_radius(CARD_RADIUS)
        .inner_margin(Margin {
            left: 16,
            right: 14,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A row of fixed height with the items centred vertically.
pub fn row_layout(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(w, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_size(vec2(w, height));
            add(ui)
        },
    );
}

pub fn glyph_box(ui: &mut egui::Ui, g: char, size: f32, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        g,
        theme::icon(size),
        color,
    );
}

/// A small "i" whose text shows when the mouse is over it (the details of a choice, so the page stays short).
pub fn info_icon(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let color = if resp.hovered() {
        p.accent_text
    } else {
        p.text3
    };
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        glyph::INFO,
        theme::icon(13.0),
        color,
    );
    resp.on_hover_ui(|ui| {
        ui.set_max_width(360.0);
        ui.label(RichText::new(text).size(12.5));
    })
}

pub fn two_lines(ui: &mut egui::Ui, p: &Palette, title: &str, detail: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add(egui::Label::new(RichText::new(title).size(14.0).color(p.text)).truncate());
        ui.add(egui::Label::new(RichText::new(detail).size(12.0).color(p.text2)).wrap());
    });
}

/// An InfoBar of WinUI: a coloured strip with an icon. Returns true when its × was clicked.
pub fn info_bar(
    ui: &mut egui::Ui,
    p: &Palette,
    tone: Tone,
    text: &str,
    closable: Option<()>,
) -> bool {
    let (bg, fg, g) = match tone {
        Tone::Success => (p.success_bg, p.success, glyph::COMPLETED),
        Tone::Caution => (p.caution_bg, p.caution, glyph::WARNING),
        Tone::Critical => (p.critical_bg, p.critical, glyph::ERROR),
    };
    let mut closed = false;
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, p.card_stroke))
        .corner_radius(CONTROL_RADIUS)
        .inner_margin(Margin {
            left: 14,
            right: 6,
            top: 6,
            bottom: 6,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            row_layout(ui, 32.0, |ui| {
                ui.label(
                    RichText::new(g.to_string())
                        .font(theme::icon(16.0))
                        .color(fg),
                );
                ui.add_space(4.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if closable.is_some()
                        && Btn::new("")
                            .icon(glyph::CLOSE)
                            .subtle()
                            .show(ui, p)
                            .clicked()
                    {
                        closed = true;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(text).size(13.0).color(p.text))
                                .truncate(),
                        );
                    });
                });
            });
        });
    closed
}

/// A ToggleSwitch of WinUI: a pill 40 × 20 with a knob, the accent colour when on.
pub fn toggle(ui: &mut egui::Ui, p: &Palette, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, on, 0.12);
    let hover = resp.hovered();
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, 10, if hover { p.accent_hover } else { p.accent });
    } else {
        painter.rect_filled(
            rect,
            10,
            if hover {
                p.subtle_hover
            } else {
                Color32::TRANSPARENT
            },
        );
        painter.rect_stroke(rect, 10, Stroke::new(1.0, p.text2), StrokeKind::Inside);
    }
    let r = if hover { 7.0 } else { 6.0 };
    let x = egui::lerp((rect.left() + 10.0)..=(rect.right() - 10.0), t);
    painter.circle_filled(
        pos2(x, rect.center().y),
        r,
        if on { p.on_accent } else { p.text2 },
    );
    resp
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Standard,
    Accent,
    Subtle,
}

/// A button of WinUI 3: standard (light fill, a frame with a darker bottom edge), accent or subtle.
pub struct Btn<'a> {
    text: &'a str,
    icon: Option<char>,
    kind: Kind,
    enabled: bool,
    tint: Option<Color32>,
    tip: Option<&'a str>,
    width: Option<f32>,
}

impl<'a> Btn<'a> {
    pub fn new(text: &'a str) -> Self {
        Btn {
            text,
            icon: None,
            kind: Kind::Standard,
            enabled: true,
            tint: None,
            tip: None,
            width: None,
        }
    }
    pub fn icon(mut self, g: char) -> Self {
        self.icon = Some(g);
        self
    }
    pub fn accent(mut self) -> Self {
        self.kind = Kind::Accent;
        self
    }
    pub fn subtle(mut self) -> Self {
        self.kind = Kind::Subtle;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn tint(mut self, c: Color32) -> Self {
        self.tint = Some(c);
        self
    }
    pub fn tip(mut self, t: &'a str) -> Self {
        self.tip = Some(t);
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    pub fn show(self, ui: &mut egui::Ui, p: &Palette) -> egui::Response {
        let text = (!self.text.is_empty()).then(|| {
            ui.painter().layout_no_wrap(
                self.text.to_string(),
                theme::body(14.0),
                Color32::PLACEHOLDER,
            )
        });
        let icon = self.icon.map(|g| {
            ui.painter()
                .layout_no_wrap(g.to_string(), theme::icon(14.0), Color32::PLACEHOLDER)
        });
        let gap = if text.is_some() && icon.is_some() {
            8.0
        } else {
            0.0
        };
        let content = text.as_ref().map_or(0.0, |g| g.size().x)
            + icon.as_ref().map_or(0.0, |g| g.size().x)
            + gap;
        let pad = if text.is_none() { 9.0 } else { 12.0 };
        let w = self.width.unwrap_or(content + pad * 2.0).max(32.0);
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut resp) = ui.allocate_exact_size(vec2(w, 32.0), sense);
        if ui.is_rect_visible(rect) {
            let (down, hover) = (resp.is_pointer_button_down_on(), resp.hovered());
            let (fill, stroke, bottom, fg) = match (self.kind, self.enabled) {
                (_, false) => (
                    if self.kind == Kind::Subtle {
                        Color32::TRANSPARENT
                    } else {
                        p.control_disabled
                    },
                    if self.kind == Kind::Subtle {
                        Color32::TRANSPARENT
                    } else {
                        p.control_stroke
                    },
                    None,
                    p.text3,
                ),
                (Kind::Accent, _) => (
                    if down {
                        p.accent_pressed
                    } else if hover {
                        p.accent_hover
                    } else {
                        p.accent
                    },
                    Color32::TRANSPARENT,
                    (!down).then(|| Color32::from_black_alpha(if p.light { 60 } else { 40 })),
                    if down {
                        p.on_accent.gamma_multiply(0.8)
                    } else {
                        p.on_accent
                    },
                ),
                (Kind::Standard, _) => (
                    if down {
                        p.control_pressed
                    } else if hover {
                        p.control_hover
                    } else {
                        p.control
                    },
                    p.control_stroke,
                    (!down).then_some(p.control_stroke_bottom),
                    if down { p.text2 } else { p.text },
                ),
                (Kind::Subtle, _) => (
                    if down {
                        p.subtle_pressed
                    } else if hover {
                        p.subtle_hover
                    } else {
                        Color32::TRANSPARENT
                    },
                    Color32::TRANSPARENT,
                    None,
                    if down { p.text2 } else { p.text },
                ),
            };
            let painter = ui.painter();
            painter.rect_filled(rect, CONTROL_RADIUS, fill);
            if stroke != Color32::TRANSPARENT {
                painter.rect_stroke(
                    rect,
                    CONTROL_RADIUS,
                    Stroke::new(1.0, stroke),
                    StrokeKind::Inside,
                );
            }
            if let Some(b) = bottom {
                let r = CONTROL_RADIUS as f32;
                let y = rect.bottom() - 0.5;
                painter.hline(
                    rect.left() + r - 1.0..=rect.right() - r + 1.0,
                    y,
                    Stroke::new(1.0, b),
                );
            }
            let mut x = rect.center().x - content / 2.0;
            if let Some(g) = icon {
                let c = if self.enabled {
                    self.tint.unwrap_or(fg)
                } else {
                    fg
                };
                let y = rect.center().y - g.size().y / 2.0;
                let gw = g.size().x;
                painter.galley(pos2(x, y), g, c);
                x += gw + gap;
            }
            if let Some(g) = text {
                let y = rect.center().y - g.size().y / 2.0;
                painter.galley(pos2(x, y), g, fg);
            }
        }
        if let Some(t) = self.tip {
            resp = resp.on_hover_text(t);
        }
        if self.enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
        }
        resp
    }
}

/// A ComboBox of WinUI: a standard button with the chosen text and a chevron; the list opens below it.
/// Returns the index chosen this frame.
pub fn dropdown(
    ui: &mut egui::Ui,
    p: &Palette,
    current: usize,
    items: &[&str],
    width: f32,
) -> Option<usize> {
    let text = items.get(current).copied().unwrap_or("");
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let (down, hover) = (resp.is_pointer_button_down_on(), resp.hovered());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CONTROL_RADIUS,
        if down {
            p.control_pressed
        } else if hover {
            p.control_hover
        } else {
            p.control
        },
    );
    painter.rect_stroke(
        rect,
        CONTROL_RADIUS,
        Stroke::new(1.0, p.control_stroke),
        StrokeKind::Inside,
    );
    let r = CONTROL_RADIUS as f32;
    painter.hline(
        rect.left() + r - 1.0..=rect.right() - r + 1.0,
        rect.bottom() - 0.5,
        Stroke::new(1.0, p.control_stroke_bottom),
    );
    let label = painter.layout(text.to_string(), theme::body(14.0), p.text, width - 48.0);
    painter.galley(
        pos2(rect.left() + 12.0, rect.center().y - label.size().y / 2.0),
        label,
        p.text,
    );
    painter.text(
        pos2(rect.right() - 16.0, rect.center().y),
        Align2::CENTER_CENTER,
        glyph::CHEVRON_DOWN,
        theme::icon(12.0),
        p.text2,
    );
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
    }
    let mut chosen = None;
    // the row picked by typing (as in Windows: a letter jumps to the next item that begins with it), kept while open
    let typed_id = resp.id.with("typed");
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    if !open {
        ui.data_mut(|d| d.remove::<(usize, bool)>(typed_id));
        // closed, but focused (Tab): a letter chooses the next item with it at once
        if resp.has_focus()
            && let Some(i) = typed_letters(ui)
                .into_iter()
                .fold(None, |at: Option<usize>, c| {
                    next_with_letter(items, at.unwrap_or(current), c).or(at)
                })
        {
            chosen = Some(i);
        }
    }
    egui::Popup::menu(&resp).width(width).show(|ui| {
        ui.set_min_width(width - 12.0);
        // (the row reached by typing or the arrows, whether it was) – none yet: just opened
        let before: Option<(usize, bool)> = ui.data(|d| d.get_temp(typed_id));
        // just opened: the chosen item is shown (a long list scrolls to it)
        let mut scroll_to = before.is_none().then_some(current);
        let (mut at, mut typed) = before.unwrap_or((current, false));
        let mut jumped = false;
        for c in typed_letters(ui) {
            if let Some(n) = next_with_letter(items, at, c) {
                at = n;
                scroll_to = Some(n);
                typed = true;
                jumped = true;
            }
        }
        // a long list (languages) scrolls instead of running off the screen
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (i, item) in items.iter().enumerate() {
                    let on = i == current;
                    let (r, row) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                    if scroll_to == Some(i) {
                        row.scroll_to_me(Some(Align::Center));
                        if jumped {
                            // Enter chooses it, the arrows go on from it
                            row.request_focus();
                        }
                    }
                    if row.has_focus() {
                        at = i;
                        typed = true;
                    }
                    let picked = typed && i == at;
                    let painter = ui.painter();
                    if row.hovered() || on || picked {
                        painter.rect_filled(
                            r,
                            8,
                            if row.hovered() || picked {
                                p.subtle_hover
                            } else {
                                p.subtle_pressed
                            },
                        );
                    }
                    if on {
                        let bar = egui::Rect::from_center_size(
                            pos2(r.left() + 2.0, r.center().y),
                            vec2(3.0, 16.0),
                        );
                        painter.rect_filled(bar, 2, p.accent);
                    }
                    painter.text(
                        pos2(r.left() + 14.0, r.center().y),
                        Align2::LEFT_CENTER,
                        *item,
                        theme::body(14.0),
                        p.text,
                    );
                    if row.clicked() {
                        chosen = Some(i);
                        ui.close();
                    }
                }
            });
        // opened and nothing typed yet: the next letter starts from the chosen item
        ui.data_mut(|d| d.insert_temp(typed_id, (at, typed)));
    });
    chosen
}

/// The letters typed this frame (Event::Text – the keyboard layout of the user, Czech letters too).
fn typed_letters(ui: &egui::Ui) -> Vec<char> {
    ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Text(t) => t
                    .chars()
                    .next()
                    .filter(|c| !c.is_control() && !c.is_whitespace()),
                _ => None,
            })
            .collect()
    })
}

/// The next item after `from` whose text begins with `letter` (any case), round from the top again; None when none does.
fn next_with_letter(items: &[&str], from: usize, letter: char) -> Option<usize> {
    let n = items.len();
    let want: String = letter.to_lowercase().collect();
    (1..=n).map(|k| (from + k) % n).find(|&i| {
        items[i]
            .trim_start()
            .chars()
            .next()
            .is_some_and(|c| c.to_lowercase().collect::<String>() == want)
    })
}

/// Buttons of the same width side by side, filling the row (the links of About); in a narrow window two or more rows.
/// Returns the index of the clicked one.
pub fn button_row(ui: &mut egui::Ui, p: &Palette, items: &[(&str, &str)]) -> Option<usize> {
    let gap = 8.0;
    let w = ui.available_width();
    let mut cols = items.len().max(1);
    // as many in a row as fit with the longest text whole
    let longest = items
        .iter()
        .map(|(t, _)| {
            ui.painter()
                .layout_no_wrap(t.to_string(), crate::theme::body(14.0), p.text)
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    while cols > 1 && (w - gap * (cols - 1) as f32) / cols as f32 <= longest + 28.0 {
        cols -= 1;
    }
    // the rows as even as they can be (5 in 3 + 2, not 4 + 1)
    let rows = items.len().div_ceil(cols.max(1));
    let cols = items.len().div_ceil(rows.max(1)).max(1);
    let bw = (w - gap * (cols - 1) as f32) / cols as f32;
    let mut clicked = None;
    for (r, chunk) in items.chunks(cols).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (c, (text, tip)) in chunk.iter().enumerate() {
                let b = Btn::new(text).width(bw);
                let b = if tip.is_empty() { b } else { b.tip(tip) };
                if b.show(ui, p).clicked() {
                    clicked = Some(r * cols + c);
                }
            }
        });
        if r + 1 < items.len().div_ceil(cols) {
            ui.add_space(gap);
        }
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_jumps_to_the_next_item_with_it() {
        let items = ["Arabic", "Czech", "Chinese", "Danish", "čeština"];
        assert_eq!(next_with_letter(&items, 0, 'c'), Some(1));
        assert_eq!(next_with_letter(&items, 1, 'C'), Some(2));
        // round from the top again
        assert_eq!(next_with_letter(&items, 2, 'c'), Some(1));
        assert_eq!(next_with_letter(&items, 0, 'Č'), Some(4));
        assert_eq!(next_with_letter(&items, 0, 'x'), None);
        // the only one with the letter stays
        assert_eq!(next_with_letter(&items, 3, 'd'), Some(3));
        assert_eq!(next_with_letter(&[], 0, 'a'), None);
    }
}
