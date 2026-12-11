// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! SOUNDPEATS Air6 Pro controller for Windows (GUI).
//!
//! Layout follows Windows 11 settings apps: a navigation pane on the left (device, connection
//! state and pages) and the selected page on a content layer, built from setting cards.

mod gui;
mod screenshot;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Margin, Shadow, Stroke, StrokeKind, Theme};
use gui::pages::Page;
use gui::theme::{self, Palette};
use gui::updates::Updater;
use gui::widgets::{self, Kind};
use gui::{demo, icons};
use peats::controller::{Command, Connection, Controller, Event};
use peats::state::DeviceState;
use peats::transport::LinkKind;

/// Content never gets wider than this (Windows settings pages stop at about 1000 px).
const MAX_CONTENT_WIDTH: f32 = 1000.0;
/// Below this window width the navigation pane shows icons only.
const COMPACT_WIDTH: f32 = 820.0;

fn env_f32(key: &str) -> Option<f32> {
    std::env::var(key).ok().and_then(|v| v.parse().ok())
}

fn main() -> eframe::Result {
    // SOUNDPEATS_WINDOW_WIDTH / _HEIGHT: window size (e.g. for a tall debug screenshot).
    let width = env_f32("SOUNDPEATS_WINDOW_WIDTH").unwrap_or(1040.0);
    let height = env_f32("SOUNDPEATS_WINDOW_HEIGHT").unwrap_or(760.0);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SOUNDPEATS Air6 Pro")
            .with_inner_size([width, height])
            .with_min_inner_size([640.0, 480.0])
            .with_icon(Arc::new(gui::app_icon::icon())),
        ..Default::default()
    };
    eframe::run_native("soundpeats-pc", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

pub(crate) struct App {
    ctl: Controller,
    link: LinkKind,
    conn: Connection,
    /// Bluetooth address of the paired earbuds, once the controller found them.
    address: Option<u64>,
    state: DeviceState,
    error: Option<String>,
    notice: Option<String>,
    updated: Option<Instant>,
    page: Page,
    /// Accent colors from Windows `(dark theme, light theme)`.
    accents: (Color32, Color32),
    /// Setting waiting for the user's OK (LDAC, multipoint, LE Audio, …).
    confirm: Option<Confirm>,
    /// EQ band being dragged `(band, dB)`: sent when the drag ends.
    eq_drag: Option<(u8, f32)>,
    /// Prompt volume being dragged.
    prompt_drag: Option<u8>,
    /// `SOUNDPEATS_DEMO`: made-up state, nothing is sent to the earbuds.
    demo: bool,
    started: Instant,
    /// `SOUNDPEATS_SCREENSHOT` debug mode (see `screenshot.rs`).
    shot: Option<Shot>,
    /// Update check and installation (see `gui/updates.rs`).
    updater: Updater,
}

struct Shot {
    path: PathBuf,
    requested: bool,
    done: Arc<AtomicBool>,
}

pub(crate) struct Confirm {
    title: String,
    points: Vec<String>,
    command: Command,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        // SOUNDPEATS_THEME=light|dark overrides the Windows setting.
        let force = match std::env::var("SOUNDPEATS_THEME").as_deref() {
            Ok("light") => Some(Theme::Light),
            Ok("dark") => Some(Theme::Dark),
            _ => None,
        };
        let accents = theme::system_accent();
        theme::install_styles(&ctx, accents, force);

        let wake = ctx.clone();
        let ctl = Controller::spawn(None, move || wake.request_repaint());
        let link = LinkKind::Ble;
        // SOUNDPEATS_DEMO (see gui/demo.rs): 1 = connected with made-up values,
        // disconnected, busy (progress, an error, ringing, fit test running), confirm (a dialog),
        // update (a newer release is available).
        let demo = std::env::var("SOUNDPEATS_DEMO").ok();
        let (conn, mut state, updated) = match demo.as_deref() {
            Some("disconnected") => (Connection::Disconnected, DeviceState::default(), None),
            Some(_) => (Connection::Connected(link), demo::state(), Some(Instant::now())),
            None => {
                ctl.send(Command::Connect(link));
                (Connection::Connecting(link), DeviceState::default(), None)
            }
        };
        let (mut notice, mut error, mut confirm) = (None::<String>, None::<String>, None);
        match demo.as_deref() {
            Some("busy") => {
                state.ring_left = Some(true);
                state.fit_testing = true;
                notice = Some("イヤホンの再起動を待っています（10 秒ほどかかります）…".to_string());
                error = Some("BLE: GATT サービスを取得できませんでした（Unreachable）。".to_string());
            }
            Some("confirm") => {
                confirm = Some(gui::pages::reboot_confirm("LDAC をオンにします".into(), true, Command::SetLdac(true)));
            }
            _ => {}
        }
        let shot = std::env::var_os("SOUNDPEATS_SCREENSHOT")
            .map(|p| Shot { path: p.into(), requested: false, done: Arc::new(AtomicBool::new(false)) });
        let mut updater = Updater::new();
        if demo.as_deref() == Some("update") {
            updater.demo();
        } else if demo.is_none() && shot.is_none() {
            // Release builds look for a newer release at start-up. Debug builds only when
            // SOUNDPEATS_UPDATE_URL points somewhere (for testing the updater).
            if !cfg!(debug_assertions) || std::env::var_os("SOUNDPEATS_UPDATE_URL").is_some() {
                updater.check(&ctx, false);
            }
        }
        App {
            ctl,
            link,
            conn,
            address: None,
            state,
            error,
            notice,
            updated,
            page: std::env::var("SOUNDPEATS_PAGE").ok().and_then(|p| Page::from_name(&p)).unwrap_or(Page::Home),
            accents,
            confirm,
            eq_drag: None,
            prompt_drag: None,
            demo: demo.is_some(),
            started: Instant::now(),
            shot,
            updater,
        }
    }

    /// Sends a command to the Bluetooth thread (dropped in demo mode).
    pub(crate) fn send(&self, c: Command) {
        if !self.demo {
            self.ctl.send(c);
        }
    }

    fn poll_events(&mut self) {
        while let Ok(ev) = self.ctl.events.try_recv() {
            match ev {
                Event::Connection(c) => {
                    if matches!(c, Connection::Connected(_) | Connection::Connecting(_)) {
                        self.error = None;
                    }
                    if c == Connection::Disconnected {
                        self.state = DeviceState::default();
                    }
                    self.conn = c;
                }
                Event::State(s) => {
                    self.state = s;
                    self.updated = Some(Instant::now());
                }
                Event::Error(e) => self.error = Some(e),
                Event::Notice(n) => self.notice = (!n.is_empty()).then_some(n),
                Event::Address(a) => self.address = Some(a),
            }
        }
    }

    pub(crate) fn connected(&self) -> bool {
        matches!(self.conn, Connection::Connected(_))
    }

    pub(crate) fn connect(&mut self) {
        self.send(Command::Connect(self.link));
        self.conn = Connection::Connecting(self.link);
    }

    /// Navigation pane: the device and its connection state, the pages, and "情報" at the bottom.
    fn navigation(&mut self, ui: &mut egui::Ui, compact: bool) {
        let p = Palette::of(ui.ctx());
        ui.spacing_mut().item_spacing.y = 4.0;
        let (dot, status) = self.status_text(&p);
        if compact {
            ui.vertical_centered(|ui| {
                widgets::icon_badge(ui, icons::EARBUD, 40.0, p.accent).on_hover_text(format!("Air6 Pro — {status}"));
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                widgets::icon_badge(ui, icons::EARBUD, 40.0, p.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(theme::body_strong("Air6 Pro").size(15.0).color(p.text));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        widgets::status_dot(ui, dot);
                        ui.label(theme::caption(status).color(p.text_secondary));
                    });
                });
            });
        }
        ui.add_space(20.0);
        for page in Page::MAIN {
            if widgets::nav_item(ui, page.icon(), page.label(), self.page == page, compact).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            if !compact {
                let text = match self.updated {
                    Some(t) if self.connected() => format!("{} 秒前に読み込み", t.elapsed().as_secs()),
                    _ => String::new(),
                };
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(theme::caption(text).color(p.text_tertiary));
                });
            }
            let about = Page::About;
            if widgets::nav_item(ui, about.icon(), about.label(), self.page == about, compact).clicked() {
                self.page = about;
            }
        });
    }

    /// Status light color and text for the connection.
    pub(crate) fn status_text(&self, p: &Palette) -> (Color32, String) {
        match self.conn {
            Connection::Connected(k) => (p.success, format!("接続中 · {}", link_short(k))),
            Connection::Connecting(_) => (p.caution, "接続しています…".into()),
            Connection::Disconnected => (p.strong, "未接続".into()),
        }
    }

    /// Windows "ContentDialog": title and points on top, buttons in a footer strip.
    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.confirm else { return };
        let p = Palette::of(ctx);
        let mut decision = None;
        let frame = Frame::new()
            .fill(p.window)
            .stroke(Stroke::new(1.0, p.flyout_stroke))
            .corner_radius(8)
            .shadow(Shadow { offset: [0, 16], blur: 48, spread: 0, color: Color32::from_black_alpha(if p.dark { 120 } else { 50 }) });
        let r = egui::Modal::new(egui::Id::unique("confirm"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(if p.dark { 110 } else { 70 }))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                Frame::new()
                    .fill(if p.dark { Color32::from_gray(0x2B) } else { Color32::WHITE })
                    .corner_radius(CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 })
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.label(theme::subtitle(&c.title).color(p.text));
                        ui.add_space(4.0);
                        for point in &c.points {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(theme::body("•").color(p.text_secondary));
                                ui.add(egui::Label::new(theme::body(point).color(p.text)).wrap());
                            });
                        }
                    });
                Frame::new()
                    .fill(p.window)
                    .corner_radius(CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 })
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let w = (ui.available_width() - 8.0) / 2.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if widgets::button_width(ui, Kind::Accent, None, "続ける", w).clicked() {
                                decision = Some(true);
                            }
                            if widgets::button_width(ui, Kind::Standard, None, "やめる", w).clicked() {
                                decision = Some(false);
                            }
                        });
                    });
            });
        if r.should_close() && decision.is_none() {
            decision = Some(false);
        }
        if let Some(ok) = decision {
            let c = self.confirm.take().unwrap();
            if ok {
                self.apply_confirmed(&c.command);
                self.send(c.command);
            }
        }
    }

    /// Shows a confirmed change right away (the earbuds' answer corrects it if refused).
    fn apply_confirmed(&mut self, c: &Command) {
        match *c {
            Command::SetRing { left: true, on } => self.state.ring_left = Some(on),
            Command::SetRing { left: false, on } => self.state.ring_right = Some(on),
            Command::SetDrainage(on) => self.state.drainage = Some(on),
            Command::SetVoiceLanguage(code) if self.demo => self.state.voice_language = Some(code),
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_events();
        if self.updater.poll() {
            // The installer replaces the exe and starts the app again.
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let ctx = ui.ctx().clone();
        let p = match ctx.theme() {
            Theme::Dark => Palette::dark(self.accents.0),
            Theme::Light => Palette::light(self.accents.1),
        };
        p.install(&ctx);

        let compact = ctx.content_rect().width() < COMPACT_WIDTH;
        egui::Panel::left("navigation")
            .exact_size(if compact { 64.0 } else { 264.0 })
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.window).inner_margin(Margin { left: 8, right: 8, top: 16, bottom: 12 }))
            .show(ui, |ui| self.navigation(ui, compact));

        egui::CentralPanel::no_frame().show(ui, |ui| {
            // Content layer: rounded top-left corner and a hairline towards the pane.
            let rect = ui.max_rect();
            let layer = egui::Rect::from_min_max(rect.min, rect.max + egui::vec2(4.0, 4.0));
            ui.painter().rect(
                layer,
                CornerRadius { nw: 8, ne: 0, sw: 0, se: 0 },
                p.layer,
                Stroke::new(1.0, p.layer_stroke),
                StrokeKind::Inside,
            );
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(self.page.label());
            // SOUNDPEATS_SCROLL: start scrolled down by this many points (for debug screenshots).
            if let Some(y) = env_f32("SOUNDPEATS_SCROLL") {
                area = area.vertical_scroll_offset(y);
            }
            let side = if compact { 24 } else { 40 };
            area.show(ui, |ui| {
                Frame::new().inner_margin(Margin { left: side, right: side, top: 28, bottom: 32 }).show(ui, |ui| {
                    ui.set_width(ui.available_width().min(MAX_CONTENT_WIDTH));
                    self.page_body(ui);
                });
            });
        });

        self.confirm_dialog(&ctx);
        // Keep the "N 秒前" text moving.
        ctx.request_repaint_after(Duration::from_secs(1));
        self.take_screenshot(&ctx);
    }
}

impl App {
    /// `SOUNDPEATS_SCREENSHOT`: once everything has been read (and drawn for a moment),
    /// save the window as a PNG and quit. In demo mode: after 1.5 s.
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        if shot.done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        let ready = if self.demo {
            self.started.elapsed() > Duration::from_millis(1500)
        } else {
            self.updated.is_some_and(|t| t.elapsed().as_millis() > 1500) && self.state.has_eq()
        };
        if shot.requested || !ready {
            return;
        }
        shot.requested = true;
        let (path, done) = (shot.path.clone(), shot.done.clone());
        ctx.request_screenshot(move |image| {
            if let Err(e) = screenshot::save_png(&path, &image) {
                eprintln!("screenshot: {e}");
            }
            done.store(true, Ordering::SeqCst);
        });
    }
}

pub(crate) fn link_name(k: LinkKind) -> &'static str {
    match k {
        LinkKind::Ble => "BLE",
        LinkKind::Spp => "SPP（クラシック）",
    }
}

fn link_short(k: LinkKind) -> &'static str {
    match k {
        LinkKind::Ble => "BLE",
        LinkKind::Spp => "SPP",
    }
}
