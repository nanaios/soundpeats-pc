// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Controller for SOUNDPEATS earbuds on Windows (GUI).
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
use gui::resident::Resident;
use gui::tray_menu::TrayMenu;
use gui::theme::{self, Palette};
use gui::updates::Updater;
use gui::widgets::{self, Kind};
use gui::demo::{self, Scene};
use peats::controller::{Command, Connection, Controller, Event};
use peats::driver::{Connector, Earbuds};
use peats::feature::{Level, Setting, Switch};
use peats::link::{LinkChoice, LinkKind};
use peats::model::Model;
use peats::state::DeviceState;
use peats::transport::Bluetooth;

/// Content never gets wider than this (Windows settings pages stop at about 1000 px).
const MAX_CONTENT_WIDTH: f32 = 1000.0;
/// Below this window width the navigation pane shows icons only.
const COMPACT_WIDTH: f32 = 820.0;

fn env_f32(key: &str) -> Option<f32> {
    std::env::var(key).ok().and_then(|v| v.parse().ok())
}

/// Ends the running copy of the app and waits until it is gone. The installer uses it before
/// an update or an uninstall, as closing the window only hides it in the tray.
const QUIT_OPTION: &str = "--quit";

fn main() -> eframe::Result {
    if std::env::args_os().any(|arg| arg == QUIT_OPTION) {
        #[cfg(windows)]
        gui::instance::quit_running();
        return Ok(());
    }
    // A copy already running shows its window instead. Screenshots (SOUNDPEATS_SCREENSHOT)
    // run beside it.
    #[cfg(windows)]
    let first = match std::env::var_os("SOUNDPEATS_SCREENSHOT") {
        Some(_) => None,
        None => match gui::instance::claim_or_show() {
            Some(first) => first,
            None => return Ok(()),
        },
    };
    // SOUNDPEATS_WINDOW_WIDTH / _HEIGHT: window size (e.g. for a tall debug screenshot).
    let width = env_f32("SOUNDPEATS_WINDOW_WIDTH").unwrap_or(1040.0);
    let height = env_f32("SOUNDPEATS_WINDOW_HEIGHT").unwrap_or(760.0);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(peats::APP_NAME)
            .with_inner_size([width, height])
            .with_min_inner_size([640.0, 480.0])
            // Nothing for eframe to set: the icon comes from the exe (gui/app_icon.rs).
            .with_icon(Arc::new(egui::IconData::default())),
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "soundpeats-pc",
        options,
        Box::new(move |cc| {
            let app = App::new(cc);
            #[cfg(windows)]
            if let Some(first) = first {
                let send = app.resident.sender(&cc.egui_ctx);
                first.listen(move |request| {
                    send(match request {
                        gui::instance::Request::Show => gui::resident::Signal::Show,
                        gui::instance::Request::Quit => gui::resident::Signal::Quit,
                    })
                });
            }
            Ok(Box::new(app))
        }),
    )
}

/// Drawing goes through wgpu on DirectX 12, the only backend built in (Cargo.toml).
///
/// The tray menu (`gui/tray_menu.rs`) is shown off screen first and then moved into place.
/// With OpenGL (glow, up to 0.3.0) and with Vulkan the window then showed white for a few
/// frames each time (11 of 12 openings with OpenGL, on the author's Intel Iris Xe);
/// factorio-launcher found the same with Vulkan. With DirectX 12: 0 of 12. DirectX 12 comes with
/// Windows 10 and later and draws in software where no GPU supports it.
///
/// `WGPU_BACKEND` is not followed, as no other backend is there to pick.
///
/// Leaving OpenGL out also avoids wgpu's hidden helper window for it, which answered no
/// messages and so kept the Restart Manager (the installer) from closing the app
/// (factorio-launcher, gfx-rs/wgpu#10505).
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, wgpu::Backends};
    let mut options = WgpuConfiguration::default();
    if cfg!(windows)
        && let WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup
    {
        setup.instance_descriptor.backends = Backends::DX12;
    }
    options
}

pub(crate) struct App {
    ctl: Controller,
    link: LinkChoice,
    conn: Connection,
    /// The earbuds paired with this PC, and which of them the app is for.
    earbuds: Vec<Earbuds>,
    current: usize,
    model: Option<Model>,
    state: DeviceState,
    /// Last problem: the message and its technical cause.
    error: Option<(String, Option<String>)>,
    notice: Option<String>,
    /// When the state last changed (a screenshot waits for it to settle).
    updated: Option<Instant>,
    page: Page,
    /// Accent colors from Windows `(dark theme, light theme)`.
    accents: (Color32, Color32),
    /// Setting waiting for the user's OK (LDAC, multipoint, LE Audio, …).
    confirm: Option<Confirm>,
    /// EQ band being dragged `(band, dB)`: sent when the drag ends.
    eq_drag: Option<(u8, f32)>,
    /// Slider being dragged, and where it is.
    level_drag: Option<(Level, u8)>,
    /// The report about the earbuds: asked for, and when it was copied.
    reporting: bool,
    report_copied: Option<Instant>,
    /// `SOUNDPEATS_DEMO`: simulated earbuds, and the scene still to be shown.
    demo: bool,
    scene: Option<Scene>,
    started: Instant,
    /// `SOUNDPEATS_SCREENSHOT` debug mode (see `screenshot.rs`).
    shot: Option<Shot>,
    /// Update check and installation (see `gui/updates.rs`).
    updater: Updater,
    /// Staying in the tray when the window is closed (see `gui/resident.rs`).
    resident: Resident,
    /// The tray icon's menu, while open (see `gui/tray_menu.rs`).
    tray_menu: Option<TrayMenu>,
}

struct Shot {
    path: PathBuf,
    requested: bool,
    done: Arc<AtomicBool>,
}

pub(crate) struct Confirm {
    title: String,
    points: Vec<String>,
    /// Label of the button that goes ahead.
    action: &'static str,
    command: Command,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        #[cfg(windows)]
        gui::app_icon::set_window_icon(cc);
        let simulated = demo::from_env();
        let demo = simulated.is_some();
        let (connector, scene): (Box<dyn Connector>, _) = match simulated {
            Some((sim, scene)) => (Box::new(sim), scene),
            None => (Box::new(Bluetooth::default()), None),
        };
        let mut app = App::with(ctx, connector);
        (app.demo, app.scene) = (demo, scene);
        if scene == Some(Scene::Disconnected) {
            app.send(Command::Disconnect);
        }
        // SOUNDPEATS_THEME=light|dark overrides the Windows setting.
        match std::env::var("SOUNDPEATS_THEME").as_deref() {
            Ok("light") => ctx.set_theme(Theme::Light),
            Ok("dark") => ctx.set_theme(Theme::Dark),
            _ => {}
        }
        // Screenshots leave the tray and the saved settings alone.
        if std::env::var_os("SOUNDPEATS_SCREENSHOT").is_none() {
            app.resident = Resident::start(ctx);
        }
        if let Some(page) = std::env::var("SOUNDPEATS_PAGE").ok().and_then(|p| Page::from_name(&p)) {
            app.page = page;
        }
        app.shot = std::env::var_os("SOUNDPEATS_SCREENSHOT")
            .map(|p| Shot { path: p.into(), requested: false, done: Arc::new(AtomicBool::new(false)) });
        if scene == Some(Scene::Update) {
            app.updater.demo();
        } else if !demo && app.shot.is_none() {
            // Release builds look for a newer release at start-up. Debug builds only when
            // SOUNDPEATS_UPDATE_URL points somewhere (for testing the updater).
            if !cfg!(debug_assertions) || std::env::var_os("SOUNDPEATS_UPDATE_URL").is_some() {
                app.updater.check(ctx, false);
            }
        }
        app
    }

    /// The app for the earbuds of `connector`, already connecting.
    fn with(ctx: &egui::Context, connector: Box<dyn Connector>) -> Self {
        theme::install_fonts(ctx);
        let accents = theme::system_accent();
        theme::install_styles(ctx, accents);
        let wake = ctx.clone();
        let ctl = Controller::spawn(connector, move || wake.request_repaint());
        ctl.send(Command::Connect { address: None, link: LinkChoice::Auto });
        App {
            ctl,
            link: LinkChoice::Auto,
            conn: Connection::Connecting,
            earbuds: Vec::new(),
            current: 0,
            model: None,
            state: DeviceState::default(),
            error: None,
            notice: None,
            updated: None,
            page: Page::Home,
            accents,
            confirm: None,
            eq_drag: None,
            level_drag: None,
            reporting: false,
            report_copied: None,
            demo: false,
            scene: None,
            started: Instant::now(),
            shot: None,
            updater: Updater::new(),
            resident: Resident::off(),
            tray_menu: None,
        }
    }

    pub(crate) fn send(&self, c: Command) {
        self.ctl.send(c);
    }

    /// Changes a setting and shows it at once; the earbuds' answer corrects it if refused.
    pub(crate) fn set(&mut self, setting: Setting) {
        self.state.expect(&setting);
        self.send(Command::Set(setting));
    }

    pub(crate) fn poll_events(&mut self, ctx: &egui::Context) {
        while let Some(ev) = self.ctl.event(Duration::ZERO) {
            match ev {
                Event::Connection(c) => {
                    match c {
                        Connection::Disconnected => {
                            self.state = DeviceState::default();
                            self.reporting = false;
                        }
                        Connection::Connecting => self.error = None,
                        Connection::Connected(_) => (self.error, self.notice) = (None, None),
                    }
                    self.conn = c;
                }
                Event::Earbuds { list, current } => {
                    // Nothing is known yet about other earbuds than before.
                    if self.address() != list.get(current).map(|e| e.address) {
                        self.state = DeviceState::default();
                    }
                    (self.earbuds, self.current) = (list, current);
                }
                Event::Model(m) => self.model = Some(m),
                Event::State(s) => {
                    self.state = s;
                    self.updated = Some(Instant::now());
                }
                Event::Error { message, detail } => self.error = Some((message, detail)),
                Event::Notice(n) => self.notice = (!n.is_empty()).then_some(n),
                Event::Report(text) => {
                    ctx.copy_text(text);
                    (self.reporting, self.report_copied) = (false, Some(Instant::now()));
                }
            }
        }
    }

    /// Puts a demo scene on top of the simulated earbuds once those have been read.
    fn play_scene(&mut self, ctx: &egui::Context) {
        if !matches!(self.scene, Some(Scene::Busy | Scene::Confirm)) {
            return;
        }
        if self.updated.is_none_or(|t| t.elapsed() < Duration::from_millis(300)) {
            return ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.scene.take() == Some(Scene::Confirm) {
            self.confirm = Some(self.restart_confirm(Switch::Ldac, true));
            return;
        }
        self.state.set_switch(Switch::RingLeft, true);
        self.state.fit_testing = true;
        self.notice = Some("イヤホンを再起動しています…".into());
        self.error = Some((
            "イヤホンに接続できませんでした。ケースから出して、もう一度接続してください".into(),
            Some("GATT service not found (Unreachable)".into()),
        ));
    }

    pub(crate) fn connected(&self) -> bool {
        matches!(self.conn, Connection::Connected(_))
    }

    /// Bluetooth address of the earbuds in use.
    pub(crate) fn address(&self) -> Option<u64> {
        self.earbuds.get(self.current).map(|e| e.address)
    }

    /// Product name of the earbuds in use.
    pub(crate) fn name(&self) -> String {
        self.model.as_ref().map_or("イヤホン".into(), |m| m.name.clone())
    }

    pub(crate) fn connect(&mut self) {
        self.send(Command::Connect { address: self.address(), link: self.link });
        self.conn = Connection::Connecting;
    }

    /// Navigation pane: the device and its connection state, the pages, and "情報" at the bottom.
    fn navigation(&mut self, ui: &mut egui::Ui, compact: bool) {
        let p = Palette::of(ui.ctx());
        ui.spacing_mut().item_spacing.y = 4.0;
        let (dot, status) = self.status_text(&p);
        if compact {
            ui.vertical_centered(|ui| {
                widgets::device_badge(ui, 40.0, p.accent).on_hover_text(format!("{} — {status}", self.name()));
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                widgets::device_badge(ui, 40.0, p.accent);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(theme::body_strong(self.name()).size(15.0).color(p.text));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        widgets::status_dot(ui, dot);
                        ui.label(theme::caption(status).color(p.text_secondary));
                    });
                });
            });
        }
        ui.add_space(20.0);
        for page in Page::MAIN.into_iter().filter(|&p| self.has_page(p)).collect::<Vec<_>>() {
            if widgets::nav_item(ui, page.icon(), page.label(), self.page == page, compact).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let about = Page::About;
            if widgets::nav_item(ui, about.icon(), about.label(), self.page == about, compact).clicked() {
                self.page = about;
            }
        });
    }

    /// Status light color and text for the connection.
    pub(crate) fn status_text(&self, p: &Palette) -> (Color32, String) {
        match self.conn {
            Connection::Connected(_) => (p.success, "接続済み".into()),
            Connection::Connecting => (p.caution, "接続しています…".into()),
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
                            ui.add(egui::Label::new(theme::body(point).color(p.text)).wrap());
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
                            if widgets::button_width(ui, Kind::Accent, None, c.action, w).clicked() {
                                decision = Some(true);
                            }
                            if widgets::button_width(ui, Kind::Standard, None, "キャンセル", w).clicked() {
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
                match &c.command {
                    // What restarts the earbuds is read again afterwards.
                    Command::Set(Setting::Switch(Switch::Multipoint | Switch::Ldac | Switch::LeAudio, _)) => {}
                    Command::Set(setting) => self.state.expect(setting),
                    Command::FitTest(on) => self.state.fit_testing = *on,
                    _ => {}
                }
                self.send(c.command);
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.background(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl App {
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Also in `background` (eframe calls it first); the tests drive only `draw`.
        self.poll_events(&ctx);
        self.play_scene(&ctx);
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
        self.show_tray_menu(&ctx);
        self.take_screenshot(&ctx);
    }

    /// `SOUNDPEATS_SCREENSHOT`: once everything has been read (and drawn for a moment),
    /// save the window as a PNG and quit. In demo mode, or when connecting failed: after 1.5 s.
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        if shot.done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        let since = if self.demo || self.conn == Connection::Disconnected { Some(self.started) } else { self.updated };
        let ready = since.is_some_and(|t| t.elapsed() > Duration::from_millis(1500));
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
        LinkKind::Ble => "Bluetooth LE",
        LinkKind::Spp => "Bluetooth Classic",
    }
}
