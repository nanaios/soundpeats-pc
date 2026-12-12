//! Widgets in the Windows 11 style, drawn with the current [`Palette`]: setting cards,
//! toggle switches, buttons, navigation items, the noise control selector, chips, a slider,
//! info bars and the EQ graph. Disabled UIs fade them automatically (egui lowers the
//! painter's opacity), so they only pick colors for their own states.

use std::ops::RangeInclusive;

use eframe::emath::GuiRounding;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Margin, Mesh, Pos2, Rect, Response, Role, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::app_icon;
use super::icons;
use super::theme::{self, Palette};

// --- Cards ----------------------------------------------------------------------------------

pub fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_stroke))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(16, 12))
}

/// A card as wide as the page.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = Palette::of(ui.ctx());
    card_frame(&p)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Windows "SettingsCard": icon, header and description on the left, the control on the right.
pub fn setting_card(ui: &mut Ui, icon: &str, header: &str, description: Option<&str>, control: impl FnOnce(&mut Ui)) {
    card(ui, |ui| setting_row(ui, icon, header, description, control));
}

/// The inside of a [`setting_card`], for cards that hold more than one row.
pub fn setting_row(ui: &mut Ui, icon: &str, header: &str, description: Option<&str>, control: impl FnOnce(&mut Ui)) {
    let p = Palette::of(ui.ctx());
    // The row is centered on the height it had last frame (the description may wrap).
    let id = ui.scope_id().with(("setting_row", header));
    let height = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(44.0);
    let (left, right) = egui::Sides::new().shrink_left().wrap().height(height).spacing(24.0).show(
        ui,
        |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, theme::icon_font(20.0), p.text);
            ui.add_space(8.0);
            // A header on its own sits in the middle of the row, next to the icon.
            let Some(d) = description else {
                return ui.label(theme::body(header).color(p.text)).rect.height();
            };
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(theme::body(header).color(p.text));
                ui.label(theme::caption(d).color(p.text_secondary));
            })
            .response
            .rect
            .height()
        },
        |ui| {
            control(ui);
            ui.min_rect().height()
        },
    );
    let wanted = left.max(right).max(44.0);
    if (wanted - height).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(id, wanted));
        ui.ctx().request_repaint();
    }
}

/// Section header above a group of cards ("BodyStrong" in the Windows settings guidelines).
pub fn section(ui: &mut Ui, title: &str) {
    let p = Palette::of(ui.ctx());
    ui.add_space(20.0);
    ui.label(theme::body_strong(title).color(p.text));
    ui.add_space(2.0);
}

/// Thin line between rows inside one card.
pub fn divider(ui: &mut Ui) {
    let p = Palette::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    // Run edge to edge across the card's 16 px padding, like Windows' expander rows.
    let line = Rect::from_min_max(pos2(rect.left() - 16.0, rect.top()), pos2(rect.right() + 16.0, rect.bottom()));
    ui.painter().rect_filled(line, 0, p.divider);
}

// --- Toggle switch ----------------------------------------------------------------------

/// Windows toggle switch with its "オン" / "オフ" text on the left.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let p = Palette::of(ui.ctx());
    let font = FontId::proportional(14.0);
    let label_width = ["オン", "オフ"]
        .map(|t| ui.painter().layout_no_wrap(t.into(), font.clone(), p.text).size().x)
        .into_iter()
        .fold(0.0, f32::max);
    let switch = vec2(40.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(label_width + 12.0 + switch.x, 32.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), value, if value { "オン" } else { "オフ" }));

    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, value);
        let hovered = resp.hovered();
        let painter = ui.painter();
        painter.text(rect.left_center(), Align2::LEFT_CENTER, if value { "オン" } else { "オフ" }, font, p.text);

        let track = Rect::from_min_size(pos2(rect.right() - switch.x, rect.center().y - switch.y / 2.0), switch);
        let accent = if hovered { p.accent_hover } else { p.accent };
        let off_fill = if hovered { hover_overlay(&p) } else { Color32::TRANSPARENT };
        painter.rect(
            track,
            CornerRadius::same(10),
            off_fill.lerp_to_gamma(accent, t),
            Stroke::new(1.0, p.strong.lerp_to_gamma(accent, t)),
            StrokeKind::Inside,
        );
        let radius = if resp.is_pointer_button_down_on() || hovered { 7.0 } else { 6.0 };
        let x = egui::lerp((track.left() + 10.0)..=(track.right() - 10.0), t);
        painter.circle_filled(pos2(x, track.center().y), radius, p.strong.lerp_to_gamma(p.on_accent, t));
    }
    resp
}

/// Toggle for a value that may not be known yet; returns the value the user asked for.
pub fn switch(ui: &mut Ui, enabled: bool, value: Option<bool>) -> Option<bool> {
    let mut on = value.unwrap_or(false);
    let changed = ui.add_enabled_ui(enabled && value.is_some(), |ui| toggle(ui, &mut on).changed()).inner;
    changed.then_some(on)
}

/// Faint overlay for hovered things on a card.
pub fn hover_overlay(p: &Palette) -> Color32 {
    if p.dark { Color32::from_white_alpha(10) } else { Color32::from_black_alpha(8) }
}

// --- Buttons --------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Neutral button.
    Standard,
    /// Filled with the accent color: the main action.
    Accent,
    /// No background until hovered.
    Subtle,
}

pub fn button(ui: &mut Ui, kind: Kind, icon: Option<&str>, text: &str) -> Response {
    button_width(ui, kind, icon, text, 0.0)
}

/// [`button`] at least `min_width` wide.
pub fn button_width(ui: &mut Ui, kind: Kind, icon: Option<&str>, text: &str, min_width: f32) -> Response {
    let p = Palette::of(ui.ctx());
    let font = FontId::proportional(14.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, p.text);
    let icon_w = if icon.is_some() { 16.0 + if text.is_empty() { 0.0 } else { 8.0 } } else { 0.0 };
    let pad = if text.is_empty() { 8.0 } else { 12.0 };
    let width = (pad * 2.0 + icon_w + galley.size().x).max(if text.is_empty() { 32.0 } else { 72.0 }).max(min_width);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let pressed = resp.is_pointer_button_down_on();
        let (fill, stroke, fg) = match kind {
            Kind::Standard => (
                if pressed {
                    p.control_pressed
                } else if hovered {
                    p.control_hover
                } else {
                    p.control
                },
                p.control_stroke,
                if pressed { p.text_secondary } else { p.text },
            ),
            Kind::Accent => (
                if pressed {
                    p.accent.lerp_to_gamma(p.card, 0.25)
                } else if hovered {
                    p.accent_hover
                } else {
                    p.accent
                },
                Color32::TRANSPARENT,
                p.on_accent,
            ),
            Kind::Subtle => (
                if hovered || pressed { hover_overlay(&p) } else { Color32::TRANSPARENT },
                Color32::TRANSPARENT,
                if pressed { p.text_secondary } else { p.text },
            ),
        };
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(4), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
        let content_w = icon_w + galley.size().x;
        let mut x = rect.center().x - content_w / 2.0;
        if let Some(icon) = icon {
            painter.text(pos2(x + 8.0, rect.center().y), Align2::CENTER_CENTER, icon, theme::icon_font(16.0), fg);
            x += icon_w;
        }
        let y = rect.center().y - galley.size().y / 2.0;
        painter.galley_with_override_text_color(pos2(x, y), galley, fg);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

// --- Navigation -------------------------------------------------------------------------

/// Item of the navigation pane: icon and label; the selected one gets the accent pill.
pub fn nav_item(ui: &mut Ui, icon: &str, label: &str, selected: bool, compact: bool) -> Response {
    let p = Palette::of(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if selected {
            p.subtle_selected
        } else if resp.hovered() {
            p.subtle_hover
        } else {
            Color32::TRANSPARENT
        };
        painter.rect_filled(rect, CornerRadius::same(4), fill);
        let grow = ui.ctx().animate_bool_responsive(resp.id.with("pill"), selected);
        if grow > 0.0 {
            let h = 16.0 * grow;
            let pill = Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), vec2(3.0, h));
            painter.rect_filled(pill, CornerRadius::same(2), p.accent);
        }
        let fg = if resp.is_pointer_button_down_on() { p.text_secondary } else { p.text };
        if compact {
            painter.text(rect.center(), Align2::CENTER_CENTER, icon, theme::icon_font(16.0), fg);
        } else {
            painter.text(pos2(rect.left() + 22.0, rect.center().y), Align2::CENTER_CENTER, icon, theme::icon_font(16.0), fg);
            painter.text(pos2(rect.left() + 46.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), fg);
        }
    }
    if compact { resp.on_hover_text(label) } else { resp }
}

// --- Selectors ----------------------------------------------------------------------------

/// One choice of [`mode_tiles`]; `caption` may be empty.
pub struct Tile<'a> {
    pub icon: &'a str,
    pub label: &'a str,
    pub caption: &'a str,
}

/// Large tiles for picking one of a few modes (icon above the label). Returns the tile clicked.
pub fn mode_tiles(ui: &mut Ui, items: &[Tile], selected: Option<usize>) -> Option<usize> {
    let p = Palette::of(ui.ctx());
    let gap = 8.0;
    let n = items.len() as f32;
    let width = ((ui.available_width() - gap * (n - 1.0)) / n).floor();
    let captions = items.iter().any(|t| !t.caption.is_empty());
    let (height, icon_y, label_y) = if captions { (96.0, -24.0, 6.0) } else { (76.0, -12.0, 17.0) };
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, tile) in items.iter().enumerate() {
            let on = selected == Some(i);
            let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
            resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, tile.label));
            let hovered = resp.hovered();
            let pressed = resp.is_pointer_button_down_on();
            let (fill, stroke, fg, weak) = if on {
                (if hovered { p.accent_hover } else { p.accent }, Color32::TRANSPARENT, p.on_accent, p.on_accent)
            } else {
                let fill = if pressed {
                    p.control_pressed
                } else if hovered {
                    p.control_hover
                } else {
                    p.control
                };
                (fill, p.control_stroke, p.text, p.text_secondary)
            };
            let painter = ui.painter();
            let c = rect.center();
            painter.rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
            painter.text(c + vec2(0.0, icon_y), Align2::CENTER_CENTER, tile.icon, theme::icon_font(22.0), fg);
            painter.text(c + vec2(0.0, label_y), Align2::CENTER_CENTER, tile.label, FontId::proportional(14.0), fg);
            painter.text(c + vec2(0.0, 28.0), Align2::CENTER_CENTER, tile.caption, FontId::proportional(12.0), weak);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
                picked = Some(i);
            }
        }
    });
    picked
}

/// Pill-shaped choice ("chip").
pub fn chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let p = Palette::of(ui.ctx());
    let font = FontId::proportional(14.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 32.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), selected, label));
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, stroke, fg) = if selected {
            (if hovered { p.accent_hover } else { p.accent }, Color32::TRANSPARENT, p.on_accent)
        } else {
            (if hovered { p.control_hover } else { p.control }, p.control_stroke, p.text)
        };
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(16), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
        let pos = rect.center() - galley.size() / 2.0;
        painter.galley_with_override_text_color(pos, galley, fg);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

// --- Slider -------------------------------------------------------------------------------

/// Windows slider: thin rail filled with the accent color from `origin` (the start of the range,
/// or e.g. its middle) to a round thumb.
pub fn slider(ui: &mut Ui, value: &mut f32, range: RangeInclusive<f32>, step: f32, width: f32, origin: f32) -> Response {
    let p = Palette::of(ui.ctx());
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click_and_drag());
    let rail = Rect::from_center_size(rect.center(), vec2(width - 20.0, 4.0));
    let (lo, hi) = (*range.start(), *range.end());
    let snap = |v: f32| ((v / step).round() * step).clamp(lo, hi);

    if resp.is_pointer_button_down_on() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
            let v = snap(lo + t * (hi - lo));
            if v != *value {
                *value = v;
                resp.mark_changed();
            }
        }
    }
    if resp.has_focus() {
        let delta = ui.input(|i| {
            let mut d = 0.0;
            if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp) {
                d += step;
            }
            if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown) {
                d -= step;
            }
            d
        });
        if delta != 0.0 {
            *value = snap(*value + delta);
            resp.mark_changed();
        }
    }
    let v = *value;
    resp.widget_info(|| WidgetInfo::slider(ui.is_enabled(), v as f64, ""));

    if ui.is_rect_visible(rect) {
        let at = |v: f32| rail.left() + ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * rail.width();
        let (x, from) = (at(v), at(origin));
        let painter = ui.painter();
        painter.rect_filled(rail, CornerRadius::same(2), p.strong);
        let filled = Rect::from_min_max(pos2(x.min(from), rail.min.y), pos2(x.max(from), rail.max.y));
        painter.rect_filled(filled, CornerRadius::same(2), p.accent);
        let center = pos2(x, rail.center().y);
        painter.circle(center, 10.0, p.control, Stroke::new(1.0, p.control_stroke));
        let inner = if resp.is_pointer_button_down_on() {
            5.0
        } else if resp.hovered() {
            7.0
        } else {
            6.0
        };
        painter.circle_filled(center, inner, p.accent);
    }
    resp
}

// --- Info bar -----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// Mark drawn inside a [`status_icon`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Check,
    Cross,
    Exclamation,
    Info,
}

/// Filled 16 px status circle with a mark (InfoBar / result style). The marks are drawn as
/// lines, so they stay crisp at any scale.
pub fn status_icon(ui: &mut Ui, color: Color32, mark: Mark) {
    let p = Palette::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    paint_status(ui.painter(), rect.center(), color, mark, p.on_accent);
}

fn paint_status(painter: &egui::Painter, c: Pos2, color: Color32, mark: Mark, fg: Color32) {
    painter.circle_filled(c, 8.0, color);
    let s = Stroke::new(1.6, fg);
    match mark {
        Mark::Check => {
            painter.add(Shape::line(vec![c + vec2(-3.6, 0.2), c + vec2(-1.2, 2.6), c + vec2(3.6, -2.4)], s));
        }
        Mark::Cross => {
            painter.line_segment([c + vec2(-2.8, -2.8), c + vec2(2.8, 2.8)], s);
            painter.line_segment([c + vec2(-2.8, 2.8), c + vec2(2.8, -2.8)], s);
        }
        Mark::Exclamation => {
            painter.line_segment([c + vec2(0.0, -4.0), c + vec2(0.0, 1.0)], s);
            painter.circle_filled(c + vec2(0.0, 3.6), 1.0, fg);
        }
        Mark::Info => {
            painter.circle_filled(c + vec2(0.0, -3.6), 1.0, fg);
            painter.line_segment([c + vec2(0.0, -1.0), c + vec2(0.0, 4.0)], s);
        }
    }
}

/// Windows "InfoBar": a tinted strip with a status icon (or a spinner when `busy`), a
/// message, optional actions and an optional close button. `detail` (a technical cause) shows
/// when pointing at the message. Returns whether it was closed.
pub fn info_bar(
    ui: &mut Ui,
    severity: Severity,
    busy: bool,
    message: &str,
    detail: Option<&str>,
    closable: bool,
    actions: impl FnOnce(&mut Ui),
) -> bool {
    let p = Palette::of(ui.ctx());
    let (bg, color, mark) = match severity {
        Severity::Info => (p.info_bg, p.accent, Mark::Info),
        Severity::Warning => (p.caution_bg, p.caution, Mark::Exclamation),
        Severity::Error => (p.critical_bg, p.critical, Mark::Cross),
    };
    let mut closed = false;
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, p.card_stroke))
        .corner_radius(4)
        .inner_margin(Margin { left: 16, right: 8, top: 6, bottom: 6 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().shrink_left().wrap().height(36.0).spacing(16.0).show(
                ui,
                |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    if busy {
                        egui::Spinner::new().size(16.0).color(p.accent).paint_at(ui, rect);
                    } else {
                        paint_status(ui.painter(), rect.center(), color, mark, p.on_accent);
                    }
                    ui.add_space(4.0);
                    let label = ui.label(theme::body(message).color(p.text));
                    if let Some(d) = detail {
                        label.on_hover_text(d);
                    }
                },
                |ui| {
                    if closable && button(ui, Kind::Subtle, Some(icons::CANCEL), "").on_hover_text("閉じる").clicked() {
                        closed = true;
                    }
                    actions(ui);
                },
            );
        });
    closed
}

// --- Small things ---------------------------------------------------------------------------

/// Filled circle used as a status light.
pub fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// The earbuds as a picture: an earbud on a rounded square tinted with `color`.
pub fn device_badge(ui: &mut Ui, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), color.linear_multiply(0.16));
    paint_earbud(ui, rect.center(), size * 0.68, false, color);
    resp
}

/// The left or right earbud, as an icon.
pub fn earbud(ui: &mut Ui, size: f32, left: bool, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_earbud(ui, rect.center(), size, left, color);
}

fn paint_earbud(ui: &Ui, center: Pos2, size: f32, left: bool, color: Color32) {
    let name = if left { "earbud-left" } else { "earbud-right" };
    let texture = app_icon::texture(ui.ctx(), name, size, |px| app_icon::earbud_rgba(px, left));
    let rect = Rect::from_center_size(center, Vec2::splat(size)).round_to_pixels(ui.pixels_per_point());
    ui.painter().image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), color);
}

/// Thin progress bar (battery levels).
pub fn level_bar(ui: &mut Ui, fraction: Option<f32>, color: Color32, width: f32) {
    let p = Palette::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), p.rail);
    if let Some(f) = fraction {
        let fill = Rect::from_min_max(rect.min, pos2(rect.left() + rect.width() * f.clamp(0.0, 1.0), rect.max.y));
        ui.painter().rect_filled(fill, CornerRadius::same(2), color);
    }
}

// --- EQ graph -------------------------------------------------------------------------------

/// A change made in [`eq_graph`]: `commit` is false while the point is still being dragged.
pub struct EqEdit {
    pub band: usize,
    pub gain: f32,
    pub commit: bool,
}

/// Graphic equalizer: one column per band; drag (or click) inside a column to set its gain.
/// Draws a smooth curve through the band points.
pub fn eq_graph(ui: &mut Ui, id_salt: &str, labels: &[String], gains: &[f32], limit: f32) -> Option<EqEdit> {
    let p = Palette::of(ui.ctx());
    let n = gains.len().max(1);
    let axis_w = 40.0;
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), 248.0), Sense::hover());
    let graph = Rect::from_min_max(pos2(outer.left() + axis_w, outer.top() + 12.0), pos2(outer.right() - 8.0, outer.top() + 196.0));
    let col_w = graph.width() / n as f32;
    let zero_y = graph.center().y;
    let y_of = |g: f32| zero_y - g / limit * (graph.height() / 2.0);
    let gain_at = |y: f32| (((zero_y - y) / (graph.height() / 2.0) * limit) * 2.0).round() / 2.0;
    let painter = ui.painter_at(outer.expand(4.0));

    // Grid: 0 dB and ±half / ±full range.
    for k in [-2, -1, 0, 1, 2] {
        let g = limit * k as f32 / 2.0;
        let y = y_of(g);
        let color = if k == 0 { p.strong.linear_multiply(0.6) } else { p.divider };
        painter.hline(graph.x_range(), y, Stroke::new(1.0, color));
        let label = match k {
            0 => "0 dB".to_string(),
            _ => format!("{}{:.0}", if g > 0.0 { "+" } else { "−" }, g.abs()),
        };
        painter.text(pos2(graph.left() - 10.0, y), Align2::RIGHT_CENTER, label, FontId::proportional(11.0), p.text_tertiary);
    }

    let mut edit = None;
    let mut points = Vec::with_capacity(n);
    for (i, &g) in gains.iter().enumerate() {
        let col = Rect::from_min_max(pos2(graph.left() + col_w * i as f32, graph.top()), pos2(graph.left() + col_w * (i + 1) as f32, graph.bottom()));
        let resp = ui
            .interact(col.expand2(vec2(0.0, 8.0)), Id::unique((id_salt, i)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeVertical);
        let x = col.center().x;
        painter.vline(x, graph.y_range(), Stroke::new(1.0, p.divider.linear_multiply(0.6)));
        let active = resp.hovered() || resp.dragged();
        if active {
            painter.rect_filled(col.shrink2(vec2(4.0, 0.0)), CornerRadius::same(4), hover_overlay(&p));
        }
        let mut gain = g;
        if resp.is_pointer_button_down_on() || resp.dragged() || resp.drag_stopped() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                gain = gain_at(pos.y).clamp(-limit, limit);
                let commit = resp.drag_stopped() || resp.clicked();
                if commit || gain != g {
                    edit = Some(EqEdit { band: i, gain, commit });
                }
            }
        }
        points.push((pos2(x, y_of(gain)), active, resp.dragged() || resp.is_pointer_button_down_on()));

        // Labels under the graph: frequency and gain.
        let label = labels.get(i).map_or("", String::as_str);
        painter.text(pos2(x, graph.bottom() + 18.0), Align2::CENTER_CENTER, label, FontId::proportional(12.0), p.text_secondary);
        painter.text(pos2(x, graph.bottom() + 40.0), Align2::CENTER_CENTER, format_db(gain), theme::strong_font(13.0), p.text);
    }

    // Smooth curve (Catmull-Rom), extended flat to both edges.
    let mut knots = vec![pos2(graph.left(), points[0].0.y)];
    knots.extend(points.iter().map(|q| q.0));
    knots.push(pos2(graph.right(), points[n - 1].0.y));
    let mut curve = Vec::new();
    for s in 0..knots.len() - 1 {
        let p0 = knots[s.saturating_sub(1)];
        let (p1, p2) = (knots[s], knots[s + 1]);
        let p3 = knots[(s + 2).min(knots.len() - 1)];
        for k in 0..16 {
            curve.push(catmull_rom(p0, p1, p2, p3, k as f32 / 16.0));
        }
    }
    curve.push(*knots.last().unwrap());

    // Fill between the curve and 0 dB, fading towards the 0 dB line.
    let mut mesh = Mesh::default();
    let strong = p.accent.linear_multiply(if p.dark { 0.30 } else { 0.22 });
    let weak = p.accent.linear_multiply(0.04);
    for w in curve.windows(2) {
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(w[0], strong);
        mesh.colored_vertex(w[1], strong);
        mesh.colored_vertex(pos2(w[1].x, zero_y), weak);
        mesh.colored_vertex(pos2(w[0].x, zero_y), weak);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::line(curve, Stroke::new(2.0, p.accent)));

    for &(pt, hovered, dragging) in &points {
        let r = if dragging || hovered { 8.0 } else { 6.5 };
        painter.circle(pt, r, p.accent, Stroke::new(2.5, p.card));
        if dragging {
            let text = format_db(gain_at(pt.y));
            let galley = painter.layout_no_wrap(text, theme::strong_font(12.0), p.text);
            let bubble = Rect::from_center_size(pt - vec2(0.0, 26.0), galley.size() + vec2(16.0, 8.0));
            painter.rect(bubble, CornerRadius::same(4), p.flyout, Stroke::new(1.0, p.flyout_stroke), StrokeKind::Inside);
            painter.galley(bubble.center() - galley.size() / 2.0, galley, p.text);
        }
    }
    edit
}

fn catmull_rom(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let (t2, t3) = (t * t, t * t * t);
    let f = |a: f32, b: f32, c: f32, d: f32| {
        0.5 * ((2.0 * b) + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3)
    };
    pos2(f(p0.x, p1.x, p2.x, p3.x), f(p0.y, p1.y, p2.y, p3.y))
}

/// `+3.5 dB`, `−2.0 dB`, `0 dB`.
pub fn format_db(g: f32) -> String {
    if g.abs() < 0.05 {
        "0 dB".into()
    } else {
        format!("{}{:.1} dB", if g > 0.0 { "+" } else { "−" }, g.abs())
    }
}

#[cfg(test)]
mod tests {
    //! The widgets driven headless with synthetic mouse input.

    use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput};

    use super::*;

    struct Harness {
        ctx: Context,
        time: f64,
    }

    impl Harness {
        fn new() -> Self {
            Harness { ctx: Context::default(), time: 0.0 }
        }

        /// Runs one frame with `events`; returns what `f` returned in the last pass.
        fn frame<R>(&mut self, events: Vec<Event>, mut f: impl FnMut(&mut Ui) -> R) -> R {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut out = None;
            let mut output = self.ctx.run_ui(input, |ui| out = Some(f(ui)));
            // No renderer here: drop the font atlas upload on purpose.
            output.textures_delta.clear();
            out.expect("frame ran")
        }
    }

    fn moved(p: Pos2) -> Event {
        Event::PointerMoved(p)
    }

    fn button(p: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }

    #[test]
    fn toggle_flips_on_click() {
        let mut h = Harness::new();
        let mut on = false;
        let rect = h.frame(vec![], |ui| toggle(ui, &mut on).rect);
        let c = rect.right_center() - vec2(10.0, 0.0);
        h.frame(vec![moved(c), button(c, true)], |ui| {
            toggle(ui, &mut on);
        });
        let changed = h.frame(vec![button(c, false)], |ui| toggle(ui, &mut on).changed());
        assert!(changed && on);
    }

    #[test]
    fn disabled_switch_ignores_clicks() {
        let mut h = Harness::new();
        let rect = h.frame(vec![], |ui| ui.add_enabled_ui(false, |ui| toggle(ui, &mut false).rect).inner);
        let c = rect.center();
        h.frame(vec![moved(c), button(c, true)], |ui| switch(ui, false, Some(false)));
        let asked = h.frame(vec![button(c, false)], |ui| switch(ui, false, Some(false)));
        assert_eq!(asked, None);
    }

    #[test]
    fn slider_follows_the_pointer() {
        let mut h = Harness::new();
        let mut v = 0.0;
        let rect = h.frame(vec![], |ui| slider(ui, &mut v, 0.0..=100.0, 1.0, 220.0, 0.0).rect);
        // The rail runs from 10 px inside the left edge to 10 px inside the right edge.
        let at = |t: f32| pos2(rect.left() + 10.0 + t * 200.0, rect.center().y);
        h.frame(vec![moved(at(0.25)), button(at(0.25), true)], |ui| {
            slider(ui, &mut v, 0.0..=100.0, 1.0, 220.0, 0.0);
        });
        assert_eq!(v, 25.0);
        for t in [0.4, 0.6, 0.75] {
            h.frame(vec![moved(at(t))], |ui| {
                slider(ui, &mut v, 0.0..=100.0, 1.0, 220.0, 0.0);
            });
        }
        let r = h.frame(vec![button(at(0.75), false)], |ui| {
            let r = slider(ui, &mut v, 0.0..=100.0, 1.0, 220.0, 0.0);
            (r.drag_stopped(), r.dragged())
        });
        assert_eq!(v, 75.0);
        assert_eq!(r, (true, false));
    }

    #[test]
    fn eq_graph_drag_commits_on_release() {
        let mut h = Harness::new();
        let labels: Vec<String> = ["120 Hz", "1.5 kHz", "12 kHz"].map(String::from).to_vec();
        let mut gains = vec![0.0, 0.0, 0.0];
        let edit = h.frame(vec![], |ui| eq_graph(ui, "t", &labels, &gains, 12.0));
        assert!(edit.is_none());
        // Layout as in eq_graph: the graph spans x 40..792 and y 12..196 of the 800 px wide UI.
        let (left, right, top, bottom) = (40.0, 792.0, 12.0, 196.0);
        let x = left + (right - left) * 1.5 / 3.0;
        let zero = (top + bottom) / 2.0;
        let y_of = |g: f32| zero - g / 12.0 * (bottom - top) / 2.0;

        h.frame(vec![moved(pos2(x, zero)), button(pos2(x, zero), true)], |ui| eq_graph(ui, "t", &labels, &gains, 12.0));
        let mut last = None;
        for g in [2.0, 4.0, 6.0] {
            last = h.frame(vec![moved(pos2(x, y_of(g)))], |ui| eq_graph(ui, "t", &labels, &gains, 12.0));
        }
        let during = last.expect("an edit while dragging");
        assert_eq!((during.band, during.gain, during.commit), (1, 6.0, false));
        gains[1] = during.gain;

        let done = h.frame(vec![button(pos2(x, y_of(6.0)), false)], |ui| eq_graph(ui, "t", &labels, &gains, 12.0));
        let done = done.expect("an edit on release");
        assert_eq!((done.band, done.gain, done.commit), (1, 6.0, true));
    }

    #[test]
    fn eq_graph_clamps_to_the_limit() {
        let mut h = Harness::new();
        let labels: Vec<String> = vec!["a".into()];
        let gains = vec![0.0];
        h.frame(vec![], |ui| eq_graph(ui, "c", &labels, &gains, 12.0));
        let p = pos2(400.0, 190.0);
        h.frame(vec![moved(p), button(p, true)], |ui| eq_graph(ui, "c", &labels, &gains, 12.0));
        // Far below the graph (still inside the column's 8 px grace) and released.
        let below = pos2(400.0, 203.0);
        h.frame(vec![moved(below)], |ui| eq_graph(ui, "c", &labels, &gains, 12.0));
        let e = h.frame(vec![button(below, false)], |ui| eq_graph(ui, "c", &labels, &gains, 12.0)).expect("edit");
        assert_eq!((e.gain, e.commit), (-12.0, true));
    }

    #[test]
    fn format_db_signs() {
        assert_eq!(format_db(0.0), "0 dB");
        assert_eq!(format_db(3.5), "+3.5 dB");
        assert_eq!(format_db(-2.0), "−2.0 dB");
    }
}
