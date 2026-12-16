//! The menu of the tray icon, drawn by the app in the style of Windows 11 menus.
//!
//! A Windows menu (`TrackPopupMenu`) can show text only, so, as factorio-launcher does, the menu
//! is a small borderless window of its own: the earbuds with their charge at the top, the
//! noise control modes, then "開く" and "終了". Windows 11 rounds its corners and draws its
//! border (`tray.rs`, `round_corners`).
//!
//! It is an egui immediate viewport, drawn from the main window's `App::ui`. While the main
//! window is hidden eframe does not call `App::ui`, so opening the menu asks for one call with
//! `RequestPaintWhileHidden`; afterwards eframe goes on calling it while the child window is
//! shown.
//!
//! The window is not shown until it holds a picture, so that no blank (white) window flashes
//! up. factorio-launcher found two ways for that to happen on Windows, and so the menu is
//! shown in [`Stage`]s, one per frame (eframe applies size, position and visibility after a
//! frame is drawn):
//! * winit 0.30 shows a window created visible at a default place before moving it, so the
//!   window is created hidden;
//! * what is drawn while hidden is gone once shown, so the window is shown off screen first,
//!   drawn while visible, and only then moved into place (a shown window keeps its picture
//!   when moved).
//!
//! Even so the menu flashed white after the move when drawn with OpenGL (11 of 12 openings) or
//! Vulkan (factorio-launcher), but not with DirectX 12, so the app draws with that (`main.rs`,
//! `wgpu_options`). eframe 0.37 also crashed when the menu opened while the main window was
//! hidden; 0.38 does not.

use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportBuilder,
    ViewportCommand, ViewportId, WindowLevel, pos2, vec2,
};
use peats::controller::Connection;
use peats::feature::{NoiseControl, Setting};

use super::icons;
use super::theme::{self, Palette};
use super::widgets;
use crate::App;

/// Width of the menu, in points (Windows 11 menus are about this wide).
const WIDTH: f32 = 280.0;
/// Space between the window's edge and the items.
const PAD: f32 = 4.0;
const HEADER_HEIGHT: f32 = 60.0;
const ITEM_HEIGHT: f32 = 34.0;
/// A divider with the space around it.
const DIVIDER_HEIGHT: f32 = 9.0;
/// Without the focus, the menu closes this long after the pointer left it.
const IDLE_SECONDS: f64 = 3.0;
/// Title of the menu's window; never shown, but used to find the window (`tray.rs`).
pub const TITLE: &str = "soundpeats-pc tray menu";

/// The open menu.
pub struct TrayMenu {
    /// Where the icon was clicked, in pixels on the screen.
    at: Pos2,
    /// The menu got the focus at least once.
    focused: bool,
    /// When the pointer was last over the menu (egui's clock); `None` before the first frame.
    touched_at: Option<f64>,
    stage: Stage,
}

/// How far the window has come to being shown. One step per frame; see the module's notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Created hidden, off screen.
    Hidden,
    /// Shown, still off screen.
    Offscreen,
    /// Drawn while shown off screen.
    Painted,
    /// In place.
    Shown,
}

impl Stage {
    fn next(self) -> Stage {
        match self {
            Stage::Hidden => Stage::Offscreen,
            Stage::Offscreen => Stage::Painted,
            Stage::Painted | Stage::Shown => Stage::Shown,
        }
    }
}

/// What was picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Noise(NoiseControl),
    Connect,
    Open,
    Quit,
    /// Closed without picking anything.
    Close,
}

fn menu_id() -> ViewportId {
    ViewportId::from_hash_of("tray_menu")
}

/// What the menu lists, worked out before it is drawn (also for its height).
struct Items {
    noise: Vec<(NoiseControl, &'static str, &'static str)>,
    connect: bool,
}

impl Items {
    fn height(&self) -> f32 {
        let noise = if self.noise.is_empty() { 0.0 } else { self.noise.len() as f32 * ITEM_HEIGHT + DIVIDER_HEIGHT };
        let connect = if self.connect { ITEM_HEIGHT + DIVIDER_HEIGHT } else { 0.0 };
        PAD + HEADER_HEIGHT + DIVIDER_HEIGHT + noise + connect + 2.0 * ITEM_HEIGHT + PAD
    }
}

impl App {
    /// Opens the menu with its corner at `(x, y)`, in pixels on the screen.
    pub(crate) fn open_tray_menu(&mut self, ctx: &egui::Context, x: i32, y: i32) {
        let at = pos2(x as f32, y as f32);
        match &mut self.tray_menu {
            // Right-clicked again while open: move it there.
            Some(menu) => {
                (menu.at, menu.focused, menu.touched_at) = (at, false, None);
                if menu.stage == Stage::Shown {
                    ctx.send_viewport_cmd_to(menu_id(), ViewportCommand::Focus);
                }
            }
            None => self.tray_menu = Some(TrayMenu { at, focused: false, touched_at: None, stage: Stage::Hidden }),
        }
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint();
    }

    fn tray_items(&self) -> Items {
        let connected = self.connected();
        let mut noise = Vec::new();
        if connected && self.state.noise_control.is_some() {
            noise = vec![
                (NoiseControl::Anc, icons::QUIET, "ノイズキャンセリング"),
                (NoiseControl::Transparency, icons::EAR, "外音取り込み"),
                (NoiseControl::Off, icons::HEADPHONE, "オフ"),
            ];
        }
        Items { noise, connect: self.conn == Connection::Disconnected }
    }

    /// Draws the open menu and does what was picked. Called at the end of `App::ui`.
    pub(crate) fn show_tray_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = &self.tray_menu else { return };
        let items = self.tray_items();
        let size = vec2(WIDTH, items.height());
        let stage = menu.stage;
        let position = if stage == Stage::Shown { place(ctx, menu.at, size) } else { offscreen(ctx, menu.at) };
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_active(true)
            .with_visible(stage != Stage::Hidden)
            .with_inner_size(size)
            .with_position(position);
        let choice = ctx.show_viewport_immediate(menu_id(), builder, |ui, _| self.tray_menu_ui(ui, &items));
        let Some(choice) = choice else {
            if let Some(menu) = &mut self.tray_menu {
                advance(ctx, menu);
            }
            return;
        };
        self.tray_menu = None;
        // The menu's window goes away when the next frame no longer shows it.
        ctx.request_repaint();
        match choice {
            Choice::Noise(mode) => self.set(Setting::NoiseControl(mode)),
            Choice::Connect => self.connect(),
            Choice::Open => self.show_window(ctx),
            Choice::Quit => self.quit(ctx),
            Choice::Close => {}
        }
    }

    /// The menu's content. `Some` once something was picked or the menu should close.
    fn tray_menu_ui(&mut self, ui: &mut Ui, items: &Items) -> Option<Choice> {
        let p = Palette::of(ui.ctx());
        let rect = ui.max_rect();
        ui.painter().rect(rect, 0, p.flyout, Stroke::new(1.0, p.flyout_stroke), StrokeKind::Inside);
        // Rounded corners and a border from Windows 11. The window exists by now, still hidden.
        #[cfg(windows)]
        if self.tray_menu.as_ref().is_some_and(|m| matches!(m.stage, Stage::Hidden | Stage::Offscreen)) {
            super::tray::round_corners(TITLE);
        }

        let mut choice = None;
        let mut y = rect.top() + PAD;
        let row = |y: f32, h: f32| Rect::from_min_size(pos2(rect.left() + PAD, y), vec2(rect.width() - 2.0 * PAD, h));

        self.tray_header(ui, row(y, HEADER_HEIGHT), &p);
        y += HEADER_HEIGHT;
        divider(ui, row(y, DIVIDER_HEIGHT), &p);
        y += DIVIDER_HEIGHT;
        if !items.noise.is_empty() {
            for &(mode, icon, label) in &items.noise {
                let checked = self.state.noise_control == Some(mode);
                if menu_item(ui, row(y, ITEM_HEIGHT), &p, icon, label, checked).clicked() {
                    choice = Some(Choice::Noise(mode));
                }
                y += ITEM_HEIGHT;
            }
            divider(ui, row(y, DIVIDER_HEIGHT), &p);
            y += DIVIDER_HEIGHT;
        }
        if items.connect {
            if menu_item(ui, row(y, ITEM_HEIGHT), &p, icons::BLUETOOTH, "接続", false).clicked() {
                choice = Some(Choice::Connect);
            }
            y += ITEM_HEIGHT;
            divider(ui, row(y, DIVIDER_HEIGHT), &p);
            y += DIVIDER_HEIGHT;
        }
        if menu_item(ui, row(y, ITEM_HEIGHT), &p, icons::OPEN_WINDOW, "開く", false).clicked() {
            choice = Some(Choice::Open);
        }
        y += ITEM_HEIGHT;
        if menu_item(ui, row(y, ITEM_HEIGHT), &p, icons::POWER, "終了", false).clicked() {
            choice = Some(Choice::Quit);
        }

        let menu = self.tray_menu.as_mut()?;
        choice.or_else(|| should_close(ui, menu).then_some(Choice::Close))
    }

    /// The earbuds: their picture, name, and the connection or the charge.
    fn tray_header(&self, ui: &mut Ui, rect: Rect, p: &Palette) {
        let badge = Rect::from_center_size(pos2(rect.left() + 12.0 + 20.0, rect.center().y), Vec2::splat(40.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(badge));
        widgets::device_badge(&mut child, 40.0, p.accent);
        let painter = ui.painter();
        let left = badge.right() + 12.0;
        painter.text(pos2(left, rect.center().y - 1.0), Align2::LEFT_BOTTOM, self.name(), theme::strong_font(14.0), p.text);
        let (dot, status) = self.status_text(p);
        let line = if self.connected() {
            let b = &self.state.battery;
            let levels: Vec<String> = [("左", b.left), ("右", b.right), ("ケース", b.case)]
                .into_iter()
                .filter_map(|(name, level)| Some(format!("{name} {}%", level?)))
                .collect();
            if levels.is_empty() { status } else { levels.join("　") }
        } else {
            status
        };
        let y = rect.center().y + 11.0;
        painter.circle_filled(pos2(left + 4.0, y), 4.0, dot);
        painter.text(pos2(left + 14.0, y), Align2::LEFT_CENTER, line, FontId::proportional(12.0), p.text_secondary);
    }
}

/// A row of the menu: icon, text, and a check mark on the current choice. Hovered and pressed
/// rows get the subtle fills of Windows 11 menus.
fn menu_item(ui: &mut Ui, rect: Rect, p: &Palette, icon: &str, label: &str, checked: bool) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItem, true, checked, label));
    let painter = ui.painter();
    let fill = if resp.is_pointer_button_down_on() {
        if p.dark { Color32::from_white_alpha(10) } else { Color32::from_black_alpha(6) }
    } else if resp.hovered() {
        if p.dark { Color32::from_white_alpha(16) } else { Color32::from_black_alpha(10) }
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    let fg = if resp.is_pointer_button_down_on() { p.text_secondary } else { p.text };
    if checked {
        // Like the selection pill of navigation items.
        let pill = Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), vec2(3.0, 16.0));
        painter.rect_filled(pill, CornerRadius::same(2), p.accent);
    }
    painter.text(pos2(rect.left() + 20.0, rect.center().y), Align2::CENTER_CENTER, icon, theme::icon_font(16.0), fg);
    painter.text(pos2(rect.left() + 40.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), fg);
    if checked {
        let at = pos2(rect.right() - 18.0, rect.center().y);
        painter.text(at, Align2::CENTER_CENTER, icons::CHECK, theme::icon_font(12.0), p.accent);
    }
    resp
}

fn divider(ui: &Ui, rect: Rect, p: &Palette) {
    let y = rect.center().y.round() + 0.5;
    let line = Rect::from_min_max(pos2(rect.left() - PAD, y - 0.5), pos2(rect.right() + PAD, y + 0.5));
    ui.painter().rect_filled(line, 0, p.divider);
}

/// After a frame, one step further to showing the window.
fn advance(ctx: &egui::Context, menu: &mut TrayMenu) {
    if menu.stage == Stage::Shown {
        return;
    }
    if menu.stage == Stage::Painted {
        // winit gives no focus to a hidden window, so only now.
        ctx.send_viewport_cmd_to(menu_id(), ViewportCommand::Focus);
    }
    menu.stage = menu.stage.next();
    // Draw the next step at once. After the first frame the child is hidden as well, so
    // without asking `App::ui` would not be called.
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
    ctx.request_repaint();
}

/// The menu closes when it loses the focus (a click elsewhere) and on Esc. If Windows did not
/// give it the focus, a click elsewhere goes unnoticed, so then it closes a while after the
/// pointer left it.
fn should_close(ui: &Ui, menu: &mut TrayMenu) -> bool {
    let (now, focused, escape, close) = ui.input(|i| {
        let viewport = i.viewport();
        (i.time, viewport.focused, i.key_pressed(Key::Escape), viewport.close_requested())
    });
    if focused == Some(true) {
        menu.focused = true;
    }
    if menu.touched_at.is_none() || ui.ui_contains_pointer() {
        menu.touched_at = Some(now);
    }
    let lost_focus = menu.focused && focused == Some(false);
    let idle = !menu.focused && menu.touched_at.is_some_and(|t| now - t > IDLE_SECONDS);
    if !menu.focused {
        // To close by time, look again even if nothing moves.
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    escape || close || lost_focus || idle
}

/// Where the window waits before it is shown (points): at the menu's x, far above the screens.
/// A window takes the scale of the nearest screen, so unless screens are stacked vertically it
/// is drawn at the scale of the screen it will be shown on.
fn offscreen(ctx: &egui::Context, at_pixels: Pos2) -> Pos2 {
    let at = at_pixels / ctx.pixels_per_point();
    pos2(at.x, -10_000.0)
}

/// Top-left corner of the menu (points). As Windows menus do, the clicked point is its bottom
/// left corner; it opens downwards if there is no room above and leftwards if none on the right.
fn place(ctx: &egui::Context, at_pixels: Pos2, size: Vec2) -> Pos2 {
    let at = at_pixels / ctx.pixels_per_point();
    // The screen of the main window; the tray is normally on the same, main screen.
    let screen = ctx.input(|i| i.viewport().monitor_size).unwrap_or(Vec2::splat(f32::INFINITY));
    place_in(at, size, screen)
}

fn place_in(at: Pos2, size: Vec2, screen: Vec2) -> Pos2 {
    let x = if at.x + size.x > screen.x { at.x - size.x } else { at.x };
    let y = if at.y - size.y < 0.0 { at.y } else { at.y - size.y };
    pos2(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_above_and_to_the_right_where_it_fits() {
        let screen = vec2(1920.0, 1080.0);
        let size = vec2(280.0, 300.0);
        // The tray: bottom right corner of the screen.
        assert_eq!(place_in(pos2(1800.0, 1060.0), size, screen), pos2(1520.0, 760.0));
        // A taskbar at the top.
        assert_eq!(place_in(pos2(100.0, 20.0), size, screen), pos2(100.0, 20.0));
    }

    #[test]
    fn stages_end_shown() {
        let mut stage = Stage::Hidden;
        for _ in 0..5 {
            stage = stage.next();
        }
        assert_eq!(stage, Stage::Shown);
    }

    #[test]
    fn height_follows_the_items() {
        let bare = Items { noise: Vec::new(), connect: false };
        let with_noise = Items { noise: vec![(NoiseControl::Off, "", ""); 3], connect: false };
        assert_eq!(with_noise.height() - bare.height(), 3.0 * ITEM_HEIGHT + DIVIDER_HEIGHT);
    }
}
