//! The pages shown on the content layer. Each setting lives on one page, as a card with its
//! header, its control on the right and, where the header does not say enough, a short description.

use std::time::Duration;

use eframe::egui::{self, Align, Layout, Ui};
use peats::controller::{Command, Connection};
use peats::feature::{self, EFFECTS, Fit, Level, NoiseControl, Setting, Switch};
use peats::link::{LinkChoice, LinkKind};
use peats::model::{Family, Model};
use peats::proto::qtil;
use peats::state::DeviceState;

use super::app_icon;
use super::icons;
use super::theme::{self, Palette};
use super::updates;
use super::widgets::{self, Kind, Mark, Severity, Tile, card, section, setting_card, setting_row, switch};
use crate::{App, Confirm, link_name};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Sound,
    Touch,
    Connection,
    General,
    Tools,
    About,
}

impl Page {
    /// Pages listed at the top of the navigation pane ("情報" sits at the bottom).
    pub const MAIN: [Page; 6] = [Page::Home, Page::Sound, Page::Touch, Page::Connection, Page::General, Page::Tools];

    pub fn label(self) -> &'static str {
        match self {
            Page::Home => "ホーム",
            Page::Sound => "サウンド",
            Page::Touch => "タッチ操作",
            Page::Connection => "接続",
            Page::General => "一般",
            Page::Tools => "ツール",
            Page::About => "情報",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Page::Home => icons::HOME,
            Page::Sound => icons::EQUALIZER,
            Page::Touch => icons::TOUCH,
            Page::Connection => icons::BLUETOOTH,
            Page::General => icons::SETTINGS,
            Page::Tools => icons::REPAIR,
            Page::About => icons::INFO,
        }
    }

    /// `SOUNDPEATS_PAGE` value.
    pub fn from_name(name: &str) -> Option<Page> {
        Some(match name {
            "home" => Page::Home,
            "sound" => Page::Sound,
            "touch" => Page::Touch,
            "connection" => Page::Connection,
            "general" => Page::General,
            "tools" => Page::Tools,
            "about" => Page::About,
            _ => return None,
        })
    }
}

impl App {
    fn has_any(&self, switches: &[Switch], levels: &[Level]) -> bool {
        switches.iter().any(|&s| self.state.switch(s).is_some()) || levels.iter().any(|&l| self.state.level(l).is_some())
    }

    /// Whether the earbuds have anything for a page. Until they were read, all pages stay.
    pub(crate) fn has_page(&self, page: Page) -> bool {
        let s = &self.state;
        s.firmware.is_none()
            || match page {
                Page::Home | Page::Connection | Page::About => true,
                Page::Sound => self.has_any(EFFECTS, &[Level::PanoramicSound, Level::VolumeLimit, Level::Balance]) || s.has_eq(),
                Page::Touch => self.has_any(&[Switch::TouchControls], &[]) || !s.key_mapping.is_empty(),
                Page::General => self.has_any(
                    &[Switch::WearDetection, Switch::FallDetection, Switch::Light],
                    &[Level::AutoPowerOff, Level::PromptVolume, Level::VoiceLanguage],
                ),
                Page::Tools => self.has_any(&[Switch::RingLeft, Switch::RingRight, Switch::Drainage], &[]) || s.fit_test,
            }
    }

    pub(crate) fn page_body(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        if !self.has_page(self.page) {
            self.page = Page::Home;
        }
        ui.spacing_mut().item_spacing.y = 4.0;
        if self.page != Page::Home {
            ui.label(theme::title(self.page.label()).color(p.text));
            ui.add_space(16.0);
        }
        self.info_bars(ui);
        match self.page {
            Page::Home => self.home_page(ui),
            Page::Sound => self.sound_page(ui),
            Page::Touch => self.touch_page(ui),
            Page::Connection => self.connection_page(ui),
            Page::General => self.general_page(ui),
            Page::Tools => self.tools_page(ui),
            Page::About => self.about_page(ui),
        }
    }

    /// Updates, progress, errors, and (outside the home page) a missing connection.
    fn info_bars(&mut self, ui: &mut Ui) {
        let mut shown = self.update_bar(ui);
        if let Some(n) = self.notice.clone() {
            widgets::info_bar(ui, Severity::Info, true, &n, None, false, |_| {});
            shown = true;
        }
        if let Some((message, detail)) = self.error.clone() {
            if widgets::info_bar(ui, Severity::Error, false, &message, detail.as_deref(), true, |_| {}) {
                self.error = None;
            }
            shown = true;
        }
        // Home and the connection page show the connection (and its button) themselves.
        if !matches!(self.page, Page::Home | Page::Connection | Page::About) {
            match self.conn {
                Connection::Disconnected => {
                    let mut connect = false;
                    widgets::info_bar(ui, Severity::Warning, false, "イヤホンに接続していません", None, false, |ui| {
                        connect = widgets::button(ui, Kind::Accent, None, "接続").clicked();
                    });
                    if connect {
                        self.connect();
                    }
                    shown = true;
                }
                // A notice (the earbuds rebooting) already says why.
                Connection::Connecting if self.notice.is_none() => {
                    widgets::info_bar(ui, Severity::Info, true, "イヤホンに接続しています…", None, false, |_| {});
                    shown = true;
                }
                _ => {}
            }
        }
        if shown {
            ui.add_space(8.0);
        }
    }

    // --- Home -----------------------------------------------------------------------------

    fn home_page(&mut self, ui: &mut Ui) {
        self.device_card(ui);
        if !self.connected() {
            return;
        }
        if self.state.noise_control.is_some() {
            section(ui, "ノイズコントロール");
            self.noise_card(ui);
            if self.state.noise_control == Some(NoiseControl::Anc) && self.state.active_anc_scene() == Some(0x11) {
                self.switch_card(ui, Switch::AdaptiveNoise);
            }
        }
        let quick: Vec<Switch> = EFFECTS.iter().copied().filter(|&s| self.state.switch(s).is_some()).take(3).collect();
        if !quick.is_empty() {
            section(ui, "クイック設定");
        }
        for s in quick {
            self.switch_card(ui, s);
        }
    }

    /// Device name, connection, and the three battery levels.
    fn device_card(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let (dot, mut line) = self.status_text(&p);
        let name = self.name();
        if let (true, Some(fw)) = (self.connected(), &self.state.firmware) {
            line += &format!("　·　ファームウェア {}", fw.version);
        }
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            egui::Sides::new().shrink_left().height(64.0).spacing(16.0).show(
                ui,
                |ui| {
                    widgets::device_badge(ui, 56.0, p.accent);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(theme::caption("SOUNDPEATS").color(p.text_secondary));
                        ui.label(theme::subtitle(name).color(p.text));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            widgets::status_dot(ui, dot);
                            ui.label(theme::caption(line).color(p.text_secondary));
                        });
                    });
                },
                |ui| match self.conn {
                    Connection::Connected(_) => {
                        if widgets::button(ui, Kind::Standard, Some(icons::REFRESH), "再読み込み").clicked() {
                            self.send(Command::Refresh);
                        }
                    }
                    Connection::Connecting => {
                        ui.add(egui::Spinner::new().size(20.0).color(p.accent));
                    }
                    Connection::Disconnected => {
                        if widgets::button(ui, Kind::Accent, Some(icons::BLUETOOTH), "接続").clicked() {
                            self.connect();
                        }
                    }
                },
            );
            ui.add_space(4.0);
            widgets::divider(ui);
            ui.add_space(12.0);
            self.battery_tiles(ui);
            ui.add_space(4.0);
        });
    }

    fn battery_tiles(&self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let items = [
            ("左イヤホン", self.state.battery.left),
            ("右イヤホン", self.state.battery.right),
            ("充電ケース", self.state.battery.case),
        ];
        ui.columns(3, |cols| {
            for (ui, (label, value)) in cols.iter_mut().zip(items) {
                ui.spacing_mut().item_spacing.y = 6.0;
                let color = value.map_or(p.text_tertiary, |v| p.level_color(v));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(theme::icon(icons::battery(value), 16.0).color(color));
                    ui.label(theme::caption(label).color(p.text_secondary));
                });
                // Number and "%" share the bottom edge.
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 38.0), Layout::left_to_right(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    match value {
                        Some(v) => {
                            ui.label(theme::title(v.to_string()).color(p.text));
                            ui.label(theme::body("%").color(p.text_secondary));
                        }
                        None => {
                            ui.label(theme::title("—").color(p.text_tertiary));
                        }
                    }
                });
                let w = (ui.available_width() - 16.0).max(40.0);
                widgets::level_bar(ui, value.map(|v| v as f32 / 100.0), color, w);
            }
        });
    }

    /// Mode tiles plus the scenes of the selected mode.
    fn noise_card(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.add_space(4.0);
            let mut modes = vec![
                (NoiseControl::Off, icons::HEADPHONE, "オフ"),
                (NoiseControl::Anc, icons::QUIET, "ノイズキャンセリング"),
                (NoiseControl::Transparency, icons::EAR, "外音取り込み"),
            ];
            match self.state.noise_control {
                Some(mode @ NoiseControl::Adaptive) => modes.push((mode, icons::QUIET, "アダプティブ")),
                Some(mode @ NoiseControl::Weak) => modes.push((mode, icons::QUIET, "弱いノイズキャンセリング")),
                _ => {}
            }
            let tiles: Vec<_> = modes.iter().map(|m| Tile { icon: m.1, label: m.2, caption: "" }).collect();
            let selected = modes.iter().position(|m| Some(m.0) == self.state.noise_control);
            let picked = ui.add_enabled_ui(connected, |ui| widgets::mode_tiles(ui, &tiles, selected)).inner;
            if let Some(i) = picked {
                self.set(Setting::NoiseControl(modes[i].0));
            }

            let (scenes, transparency): (&[(u8, bool)], bool) = match self.state.noise_control {
                Some(NoiseControl::Anc) => (&self.state.anc_scenes, false),
                Some(NoiseControl::Transparency) => (&self.state.transparency_scenes, true),
                _ => (&[], false),
            };
            let has_adaptive = scenes.iter().any(|s| s.0 == 0x15);
            if scenes.is_empty() {
                ui.add_space(-8.0);
                return;
            }
            let mut picked = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.add_sized([56.0, 32.0], egui::Label::new(theme::caption("シーン").color(p.text_secondary)));
                ui.add_enabled_ui(connected, |ui| {
                    for &(id, active) in scenes {
                        let label = scene_name(id, transparency, has_adaptive);
                        if widgets::chip(ui, &label, active).clicked() && !active {
                            picked = Some(id);
                        }
                    }
                });
            });
            if let Some(id) = picked {
                self.set(if transparency { Setting::TransparencyScene(id) } else { Setting::AncScene(id) });
            }
        });
    }

    // --- Cards for single settings ------------------------------------------------------------

    /// A card with a switch, if the earbuds have it. Effects that know modes get a choice of
    /// them while they are on.
    fn switch_card(&mut self, ui: &mut Ui, s: Switch) {
        let Some(on) = self.state.switch(s) else { return };
        let (icon, header, mut description) = switch_view(s);
        let blocked = self.state.switch(Switch::Ldac) == Some(true) && self.model.as_ref().is_some_and(|m| m.blocked_by_ldac(s));
        if blocked {
            description = Some("LDAC の使用中はオンにできません");
        }
        let connected = self.connected();
        let mode = match s {
            Switch::Dolby => Some(Level::DolbyMode),
            Switch::SpatialAudio => Some(Level::SpatialMode),
            _ => None,
        };
        let mode = mode.filter(|_| on).and_then(|l| Some((l, self.state.level(l)?)));
        let mut change = None;
        setting_card(ui, icon, header, description, |ui| {
            if let Some(on) = switch(ui, connected && (!blocked || on), Some(on)) {
                change = Some(Setting::Switch(s, on));
            }
            if let Some((level, value)) = mode {
                ui.add_enabled_ui(connected, |ui| {
                    if let Some(v) = choice(ui, header, 120.0, Some(value), feature::SOUND_MODES, sound_mode_name) {
                        change = Some(Setting::Level(level, v));
                    }
                });
            }
        });
        if let Some(c) = change {
            self.set(c);
        }
    }

    /// A card with a drop-down for a level, if the earbuds have it.
    fn choice_card(&mut self, ui: &mut Ui, l: Level, icon: &str, header: &str, items: &[u8], name: fn(u8) -> String) {
        let Some(value) = self.state.level(l) else { return };
        let connected = self.connected();
        let mut picked = None;
        setting_card(ui, icon, header, None, |ui| {
            ui.add_enabled_ui(connected, |ui| picked = choice(ui, header, 170.0, Some(value), items, name));
        });
        if let Some(v) = picked {
            self.set(Setting::Level(l, v));
        }
    }

    /// A card with a slider for a level, if the earbuds have it. The value is sent when the
    /// drag ends.
    fn slider_card(&mut self, ui: &mut Ui, l: Level, icon: &str, header: &str) {
        let Some(value) = self.state.level(l) else { return };
        // Lowest value, step, where the bar starts to fill, and how to say the value.
        let (lowest, step, origin, text): (f32, f32, f32, fn(u8) -> String) = match l {
            Level::VolumeLimit => (50.0, 1.0, 50.0, percent),
            Level::Balance => (0.0, 5.0, 50.0, balance_text),
            _ => (0.0, 1.0, 0.0, percent),
        };
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        setting_card(ui, icon, header, None, |ui| {
            ui.add_enabled_ui(connected, |ui| {
                let shown = self.level_drag.filter(|d| d.0 == l).map_or(value, |d| d.1);
                ui.add_sized([56.0, 32.0], egui::Label::new(theme::body(text(shown)).color(p.text_secondary)));
                let mut v = shown as f32;
                let r = widgets::slider(ui, &mut v, lowest..=100.0, step, 220.0, origin);
                let v = v as u8;
                if r.dragged() {
                    self.level_drag = Some((l, v));
                } else if r.drag_stopped() || r.clicked() || (r.changed() && !r.is_pointer_button_down_on()) {
                    self.level_drag = None;
                    if v != value {
                        self.set(Setting::Level(l, v));
                    }
                } else if r.changed() {
                    self.level_drag = Some((l, v));
                }
            });
        });
    }

    // --- Sound ----------------------------------------------------------------------------

    fn sound_page(&mut self, ui: &mut Ui) {
        let connected = self.connected();
        if self.has_any(EFFECTS, &[Level::PanoramicSound]) {
            section(ui, "オーディオ");
        }
        for &s in EFFECTS {
            self.switch_card(ui, s);
        }
        let modes = [0, feature::MODE_MUSIC, feature::MODE_MOVIE];
        self.choice_card(ui, Level::PanoramicSound, icons::AUDIO, "パノラマサウンド", &modes, sound_mode_name);

        if self.has_any(&[], &[Level::VolumeLimit, Level::Balance]) {
            section(ui, "音量");
        }
        self.slider_card(ui, Level::VolumeLimit, icons::VOLUME, "音量の上限");
        self.slider_card(ui, Level::Balance, icons::HEADPHONE, "左右のバランス");

        if !self.state.has_eq() {
            return;
        }
        section(ui, "イコライザー");
        let user = self.state.eq_selected == Some(qtil::PRESET_USER) && !self.state.eq_bands.is_empty();
        setting_card(ui, icons::EQUALIZER, "プリセット", None, |ui| {
            ui.add_enabled_ui(connected, |ui| {
                if let Some(preset) = choice(ui, "eq", 200.0, self.state.eq_selected, &self.state.eq_presets, eq_preset_name) {
                    self.set(Setting::EqPreset(preset));
                }
            });
            if user {
                let flat = self.state.eq_bands.iter().all(|b| b.gain_raw == 0);
                let reset = ui.add_enabled_ui(connected && !flat, |ui| widgets::button(ui, Kind::Standard, None, "フラットに戻す"));
                if reset.inner.clicked() {
                    self.flatten_eq();
                }
            }
        });
        if user {
            self.eq_card(ui, connected);
        }
    }

    /// Graph of the five user EQ bands; a band is sent when its drag ends.
    fn eq_card(&mut self, ui: &mut Ui, connected: bool) {
        card(ui, |ui| {
            let labels: Vec<String> = self.state.eq_bands.iter().map(|b| frequency_label(b.frequency_hz)).collect();
            let gains: Vec<f32> = self
                .state
                .eq_bands
                .iter()
                .map(|b| self.eq_drag.filter(|d| d.0 == b.index).map_or(b.gain_db(), |d| d.1))
                .collect();
            let edit = ui.add_enabled_ui(connected, |ui| widgets::eq_graph(ui, "eq-graph", &labels, &gains, qtil::USER_GAIN_LIMIT_DB)).inner;
            if let Some(e) = edit {
                let band = self.state.eq_bands[e.band];
                if e.commit {
                    self.eq_drag = None;
                    if (band.gain_db() - e.gain).abs() > 0.01 {
                        self.set(Setting::EqGain(band.index, e.gain));
                    }
                } else {
                    self.eq_drag = Some((band.index, e.gain));
                }
            }
        });
    }

    fn flatten_eq(&mut self) {
        let bands: Vec<u8> = self.state.eq_bands.iter().filter(|b| b.gain_raw != 0).map(|b| b.index).collect();
        for index in bands {
            self.set(Setting::EqGain(index, 0.0));
        }
    }

    // --- Touch ----------------------------------------------------------------------------

    fn touch_page(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        self.switch_card(ui, Switch::TouchControls);
        let enabled = self.state.switch(Switch::TouchControls);
        let noise_control = self.state.noise_control.is_some();

        if self.state.key_mapping.is_empty() {
            return;
        }
        section(ui, "ジェスチャー");
        let editable = connected && enabled != Some(false);
        let mut change = None;
        let mut side = |ui: &mut Ui, left: bool| {
            card(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    widgets::earbud(ui, 20.0, left, p.accent);
                    ui.label(theme::body_strong(if left { "左イヤホン" } else { "右イヤホン" }).color(p.text));
                });
                ui.add_space(2.0);
                widgets::divider(ui);
                ui.add_enabled_ui(editable, |ui| {
                    for &(gesture, action) in self.state.key_mapping.iter().filter(|m| (m.0 % 2 == 1) == left) {
                        egui::Sides::new().height(40.0).show(
                            ui,
                            |ui| {
                                ui.label(theme::body(gesture_name(gesture)).color(p.text));
                            },
                            |ui| {
                                egui::ComboBox::from_id_salt(("key", gesture)).width(210.0).selected_text(action_name(action)).show_ui(
                                    ui,
                                    |ui| {
                                        for a in feature::ACTIONS.filter(|&a| noise_control || a != feature::ACTION_NOISE_CONTROL) {
                                            if ui.selectable_label(a == action, action_name(a)).clicked() && a != action {
                                                change = Some((gesture, a));
                                            }
                                        }
                                    },
                                );
                            },
                        );
                    }
                });
            });
        };
        if ui.available_width() >= 620.0 {
            ui.columns(2, |cols| {
                side(&mut cols[0], true);
                side(&mut cols[1], false);
            });
        } else {
            side(ui, true);
            side(ui, false);
        }
        if let Some((gesture, action)) = change {
            self.set(Setting::KeyMapping(gesture, action));
        }
    }

    // --- Connection -----------------------------------------------------------------------

    fn connection_page(&mut self, ui: &mut Ui) {
        let connected = self.connected();
        section(ui, "この PC との接続");
        let (_, status) = self.status_text(&Palette::of(ui.ctx()));
        setting_card(ui, icons::BLUETOOTH, &status, None, |ui| match self.conn {
            Connection::Disconnected => {
                if widgets::button(ui, Kind::Accent, None, "接続").clicked() {
                    self.connect();
                }
            }
            _ => {
                ui.add_enabled_ui(connected, |ui| {
                    if widgets::button(ui, Kind::Standard, None, "切断").clicked() {
                        self.send(Command::Disconnect);
                    }
                });
            }
        });
        self.earbuds_card(ui);
        // Earbuds built by QCY have one way only.
        if self.model.as_ref().is_none_or(|m| m.family == Family::Soundpeats) {
            setting_card(ui, icons::LINK, "接続方式", None, |ui| self.link_combo(ui));
        }
        let one_choice = self.model.as_ref().is_some_and(Model::ldac_or_multipoint);
        if !self.has_any(&[Switch::Multipoint, Switch::Ldac, Switch::LeAudio], &[]) {
            return;
        }

        section(ui, "接続モード");
        if let (true, Some(ldac)) = (one_choice, self.state.switch(Switch::Ldac)) {
            card(ui, |ui| {
                ui.add_space(4.0);
                let tiles = [
                    Tile { icon: icons::DEVICES, label: "マルチポイント", caption: "2 台の機器に同時に接続" },
                    Tile { icon: icons::MUSIC_NOTE, label: "LDAC", caption: "対応機器と高音質で接続" },
                ];
                let picked = ui.add_enabled_ui(connected, |ui| widgets::mode_tiles(ui, &tiles, Some(usize::from(ldac)))).inner;
                if let Some(i) = picked {
                    self.confirm = Some(self.restart_confirm(if i == 1 { Switch::Ldac } else { Switch::Multipoint }, true));
                }
                ui.add_space(4.0);
            });
        } else {
            self.restart_card(ui, Switch::Multipoint);
            self.restart_card(ui, Switch::Ldac);
        }
        if self.state.switch(Switch::LeAudio).is_some() {
            section(ui, "試験的な機能");
            self.restart_card(ui, Switch::LeAudio);
        }
    }

    /// A card for a switch that restarts the earbuds, so it asks first.
    fn restart_card(&mut self, ui: &mut Ui, s: Switch) {
        let Some(on) = self.state.switch(s) else { return };
        let (icon, header, description) = switch_view(s);
        let connected = self.connected();
        setting_card(ui, icon, header, description, |ui| {
            if let Some(on) = switch(ui, connected, Some(on)) {
                self.confirm = Some(self.restart_confirm(s, on));
            }
        });
    }

    pub(crate) fn restart_confirm(&self, s: Switch, on: bool) -> Confirm {
        let one_choice = s != Switch::LeAudio && self.model.as_ref().is_some_and(Model::ldac_or_multipoint);
        let mut points = vec!["イヤホンが再起動し、すべての機器との接続が 10 秒ほど切れます。".to_string()];
        if let (Switch::Ldac, true, Some(model)) = (s, on, &self.model) {
            let lost = EFFECTS.iter().filter(|&&e| model.blocked_by_ldac(e) && self.state.switch(e).is_some());
            let names: Vec<&str> = lost.map(|&e| switch_view(e).1).collect();
            if !names.is_empty() {
                points.push(format!("使えなくなる機能：{}", names.join("、")));
            }
        }
        if s == Switch::LeAudio {
            points.push("PC やスマートフォンとの接続方法が変わることがあります。".into());
        }
        // A space between Latin letters and Japanese.
        let name = match s {
            Switch::Multipoint => "マルチポイント",
            Switch::Ldac => "LDAC ",
            _ => "LE Audio ",
        };
        let (title, action) = match (one_choice, on) {
            (true, _) => (format!("{name}に切り替えますか？"), "切り替える"),
            (_, true) => (format!("{name}をオンにしますか？"), "オンにする"),
            (_, false) => (format!("{name}をオフにしますか？"), "オフにする"),
        };
        Confirm { title, points, action, command: Command::Set(Setting::Switch(s, on)) }
    }

    /// Which earbuds to use, where several are paired.
    fn earbuds_card(&mut self, ui: &mut Ui) {
        if self.earbuds.len() < 2 {
            return;
        }
        let names: Vec<String> = self
            .earbuds
            .iter()
            .map(|e| {
                let name = Model::from_name(&e.name).name;
                // Two of the same kind differ in the end of their address.
                let twin = self.earbuds.iter().filter(|o| o.name == e.name).count() > 1;
                if twin { format!("{name}（{:04X}）", e.address as u16) } else { name }
            })
            .collect();
        let all: Vec<u8> = (0..names.len() as u8).collect();
        let free = self.conn != Connection::Connecting;
        let current = self.current as u8;
        let mut picked = None;
        setting_card(ui, icons::HEADPHONE, "イヤホン", None, |ui| {
            ui.add_enabled_ui(free, |ui| {
                picked = choice(ui, "earbuds", 190.0, Some(current), &all, |i| names[i as usize].clone());
            });
        });
        if let Some(i) = picked {
            self.current = i as usize;
            self.model = Some(Model::from_name(&self.earbuds[self.current].name));
            self.state = DeviceState::default();
            self.connect();
        }
    }

    /// Bluetooth link to use; picking another one while connected connects again.
    fn link_combo(&mut self, ui: &mut Ui) {
        let before = self.link;
        let name = |c: LinkChoice| match c {
            LinkChoice::Auto => "自動",
            LinkChoice::Only(kind) => link_name(kind),
        };
        ui.add_enabled_ui(self.conn != Connection::Connecting, |ui| {
            egui::ComboBox::from_id_salt("link").width(190.0).selected_text(name(self.link)).show_ui(ui, |ui| {
                for c in [LinkChoice::Auto, LinkChoice::Only(LinkKind::Ble), LinkChoice::Only(LinkKind::Spp)] {
                    ui.selectable_value(&mut self.link, c, name(c));
                }
            });
        });
        if self.link != before && self.connected() {
            self.connect();
        }
    }

    // --- General ----------------------------------------------------------------------------

    fn general_page(&mut self, ui: &mut Ui) {
        if self.has_any(&[Switch::WearDetection, Switch::FallDetection], &[]) {
            section(ui, "装着");
        }
        self.switch_card(ui, Switch::WearDetection);
        self.switch_card(ui, Switch::FallDetection);

        if self.has_any(&[Switch::Light], &[Level::AutoPowerOff]) {
            section(ui, "本体");
        }
        self.choice_card(ui, Level::AutoPowerOff, icons::POWER, "自動電源オフ", feature::AUTO_POWER_OFF, minutes_name);
        self.switch_card(ui, Switch::Light);

        if self.has_any(&[], &[Level::PromptVolume, Level::VoiceLanguage]) {
            section(ui, "通知音");
        }
        self.slider_card(ui, Level::PromptVolume, icons::VOLUME, "通知音の音量");
        let languages = self.model.as_ref().map_or(&[][..], Model::voice_languages);
        self.choice_card(ui, Level::VoiceLanguage, icons::LANGUAGE, "音声ガイドの言語", languages, |c| language_name(c).into());
    }

    // --- Tools ----------------------------------------------------------------------------

    fn tools_page(&mut self, ui: &mut Ui) {
        if self.has_any(&[Switch::RingLeft, Switch::RingRight], &[]) {
            self.ring_card(ui);
        }
        if self.state.fit_test {
            self.fit_card(ui);
        }
        if self.state.switch(Switch::Drainage).is_some() {
            self.drainage_card(ui);
        }
    }

    fn ring_card(&mut self, ui: &mut Ui) {
        let connected = self.connected();
        setting_card(ui, icons::RINGER, "イヤホンを探す", Some("大きな音を鳴らして場所を知らせます"), |ui| {
            // Right-to-left: the right earbud's button comes first.
            for (label, s) in [("右", Switch::RingRight), ("左", Switch::RingLeft)] {
                let Some(ringing) = self.state.switch(s) else { continue };
                ui.add_enabled_ui(connected, |ui| {
                    if ringing {
                        if widgets::button(ui, Kind::Accent, Some(icons::CANCEL), &format!("{label}を止める")).clicked() {
                            self.set(Setting::Switch(s, false));
                        }
                    } else if widgets::button(ui, Kind::Standard, Some(icons::RINGER), &format!("{label}を鳴らす")).clicked() {
                        self.confirm = Some(Confirm {
                            title: format!("{label}のイヤホンを鳴らしますか？"),
                            points: vec!["大きな音が鳴ります。耳から外してください。".into()],
                            action: "鳴らす",
                            command: Command::Set(Setting::Switch(s, true)),
                        });
                    }
                });
            }
        });
    }

    /// Fit test, with the last result below.
    fn fit_card(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        card(ui, |ui| {
            setting_row(ui, icons::RULER, "フィット感検出", Some("イヤーチップが耳に合っているかを調べます"), |ui| {
                ui.add_enabled_ui(connected, |ui| {
                    if self.state.fit_testing {
                        if widgets::button(ui, Kind::Accent, Some(icons::CANCEL), "止める").clicked() {
                            self.send(Command::FitTest(false));
                        }
                        ui.add(egui::Spinner::new().size(16.0).color(p.accent));
                    } else if widgets::button(ui, Kind::Standard, Some(icons::PLAY), "始める").clicked() {
                        self.confirm = Some(Confirm {
                            title: "フィット感を測定しますか？".into(),
                            points: vec!["イヤホンを両耳に着け、静かな場所で測定してください。テスト音が鳴ります。".into()],
                            action: "始める",
                            command: Command::FitTest(true),
                        });
                    }
                });
            });
            if let (Some((l, r)), false) = (self.state.fit, self.state.fit_testing) {
                ui.add_space(8.0);
                widgets::divider(ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    for (label, fit) in [("左", l), ("右", r)] {
                        let (mark, color, text) = fit_view(&p, fit);
                        widgets::status_icon(ui, color, mark);
                        ui.label(theme::body(format!("{label}：{text}")).color(p.text));
                        ui.add_space(16.0);
                    }
                });
                ui.add_space(2.0);
            }
        });
    }

    /// Water drainage: something that runs, so it starts and stops like the two above.
    fn drainage_card(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        setting_card(ui, icons::DROP, "排水", Some("音の振動で、入った水を押し出します"), |ui| {
            ui.add_enabled_ui(connected, |ui| {
                if self.state.switch(Switch::Drainage) == Some(true) {
                    if widgets::button(ui, Kind::Accent, Some(icons::CANCEL), "止める").clicked() {
                        self.set(Setting::Switch(Switch::Drainage, false));
                    }
                    ui.add(egui::Spinner::new().size(16.0).color(p.accent));
                } else if widgets::button(ui, Kind::Standard, Some(icons::PLAY), "始める").clicked() {
                    self.confirm = Some(Confirm {
                        title: "排水を始めますか？".into(),
                        points: vec!["音が鳴ります。耳から外してください。".into()],
                        action: "始める",
                        command: Command::Set(Setting::Switch(Switch::Drainage, true)),
                    });
                }
            });
        });
    }

    // --- About ----------------------------------------------------------------------------

    fn about_page(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        card(ui, |ui| {
            egui::Sides::new().shrink_left().height(56.0).spacing(16.0).show(
                ui,
                |ui| {
                    let logo = app_icon::texture(ui.ctx(), "logo", 48.0, app_icon::rgba);
                    ui.add(egui::Image::new((logo.id(), egui::vec2(48.0, 48.0))));
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(theme::subtitle(peats::APP_NAME).color(p.text));
                        ui.label(theme::caption(format!("バージョン {}", env!("CARGO_PKG_VERSION"))).color(p.text_secondary));
                    });
                },
                |ui| {
                    if widgets::button(ui, Kind::Standard, Some(icons::LINK), "GitHub").clicked() {
                        updates::open_github(env!("CARGO_PKG_REPOSITORY"));
                    }
                },
            );
        });
        self.update_card(ui);
        let mut resident = self.resident.enabled();
        setting_card(
            ui,
            icons::MINIMIZE,
            "閉じてもトレイに常駐",
            Some("ウィンドウを閉じても終了せず、イヤホンにつないだままにします。トレイのアイコンから開いたり、終了したりできます"),
            |ui| {
                if widgets::toggle(ui, &mut resident).changed() {
                    self.set_resident(&ui.ctx().clone(), resident);
                }
            },
        );

        section(ui, "デバイス");
        let address = self.address().map_or("—".to_string(), peats::format_address);
        let firmware = self.state.firmware.as_ref().map_or("—".to_string(), |f| format!("{}（{}）", f.version, f.code));
        let model = self.model.as_ref().map_or("—".to_string(), |m| m.name.clone());
        let rows = [("モデル", model), ("ファームウェア", firmware), ("Bluetooth アドレス", address)];
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (key, value)) in rows.iter().enumerate() {
                if i > 0 {
                    widgets::divider(ui);
                }
                egui::Sides::new().height(40.0).show(
                    ui,
                    |ui| {
                        ui.label(theme::body(*key).color(p.text_secondary));
                    },
                    |ui| {
                        ui.add(egui::Label::new(theme::body(value).color(p.text)).selectable(true));
                    },
                );
            }
        });
        self.report_card(ui);
    }

    /// Everything the earbuds answer, as a text to pass on.
    fn report_card(&mut self, ui: &mut Ui) {
        const SHOWN: Duration = Duration::from_secs(3);
        let p = Palette::of(ui.ctx());
        let ready = self.connected() && !self.reporting;
        let copied = self.report_copied.is_some_and(|t| t.elapsed() < SHOWN);
        if copied {
            ui.ctx().request_repaint_after(SHOWN);
        }
        setting_card(ui, icons::COPY, "診断情報", Some("イヤホンの応答を一覧にしてコピーします"), |ui| {
            let label = if copied { "コピーしました" } else { "コピー" };
            if ui.add_enabled_ui(ready, |ui| widgets::button(ui, Kind::Standard, None, label)).inner.clicked() {
                (self.reporting, self.report_copied) = (true, None);
                self.send(Command::Report);
            }
            if self.reporting {
                ui.add(egui::Spinner::new().size(16.0).color(p.accent));
            }
        });
    }
}

/// Status icon, color and text for a fit test result.
fn fit_view(p: &Palette, f: Fit) -> (Mark, egui::Color32, String) {
    match f {
        Fit::Good => (Mark::Check, p.success, "良好".into()),
        Fit::Bad => (Mark::Cross, p.critical, "合っていません".into()),
        Fit::Failed => (Mark::Exclamation, p.caution, "測定できませんでした".into()),
        Fit::Unknown(c) => (Mark::Info, p.text_tertiary, format!("不明（{c}）")),
    }
}

/// Drop-down for a few numbered choices; returns the one picked.
fn choice(ui: &mut Ui, id: &str, width: f32, current: Option<u8>, items: &[u8], name: impl Fn(u8) -> String) -> Option<u8> {
    let mut picked = None;
    let text = current.map_or("—".to_string(), &name);
    egui::ComboBox::from_id_salt(id).width(width).selected_text(text).show_ui(ui, |ui| {
        for &i in items {
            if ui.selectable_label(Some(i) == current, name(i)).clicked() && Some(i) != current {
                picked = Some(i);
            }
        }
    });
    picked
}

/// Icon, name and description of a switch.
fn switch_view(s: Switch) -> (&'static str, &'static str, Option<&'static str>) {
    match s {
        Switch::GameMode => (icons::GAME, "ゲームモード", Some("音の遅れを減らします")),
        Switch::Dolby => (icons::AUDIO, "Dolby Audio", None),
        Switch::SpatialAudio => (icons::HEADPHONE, "空間オーディオ", None),
        Switch::MovieMode => (icons::MOVIES, "ムービーモード", None),
        Switch::DynamicEq => (icons::EQUALIZER, "ダイナミック EQ", None),
        Switch::DynamicBass => (icons::MUSIC_NOTE, "ダイナミックバス", None),
        Switch::AdaptiveVolume => (icons::VOLUME, "自動音量調整", Some("周りの騒音に合わせて音量を変えます")),
        Switch::AdaptiveNoise => (icons::QUIET, "環境に合わせて調整", Some("周りの騒音に合わせてノイズキャンセリングを変えます")),
        Switch::Privacy => (icons::LOCK, "プライバシーモード", Some("音漏れを減らします")),
        Switch::WearDetection => (icons::EAR, "装着検出", None),
        Switch::FallDetection => (icons::EAR, "落下検知", None),
        Switch::TouchControls => (icons::TOUCH, "タッチ操作", None),
        Switch::Light => (icons::LIGHTBULB, "ライト", None),
        Switch::Multipoint => (icons::DEVICES, "マルチポイント", Some("2 台の機器に同時に接続")),
        Switch::Ldac => (icons::MUSIC_NOTE, "LDAC", Some("対応機器と高音質で接続")),
        Switch::LeAudio => (icons::BLUETOOTH, "LE Audio", None),
        Switch::Drainage => (icons::DROP, "排水", None),
        Switch::RingLeft | Switch::RingRight => (icons::RINGER, "イヤホンを探す", None),
    }
}

/// Short scene labels. Where 0x15 is there too, it is the adaptive one and 0x11 the normal one.
fn scene_name(id: u8, transparency: bool, has_adaptive: bool) -> String {
    let name = match (transparency, id) {
        (true, 0x01) => "音声強調",
        (true, 0x02) => "標準",
        (false, 0x11) if has_adaptive => "標準",
        (false, 0x11 | 0x15) => "アダプティブ",
        (false, 0x12) => "室内",
        (false, 0x13) => "屋外",
        (false, 0x14) => "屋外交通",
        (false, 0x16) => "風切り音低減",
        (false, 1..=5) => return format!("レベル {id}"),
        _ => return format!("シーン {id}"),
    };
    name.into()
}

fn sound_mode_name(mode: u8) -> String {
    let name = match mode {
        feature::MODE_MUSIC => "音楽",
        feature::MODE_MOVIE => "ムービー",
        _ => "オフ",
    };
    name.into()
}

fn percent(v: u8) -> String {
    format!("{v} %")
}

/// Balance from 0 (left) over 50 (centre) to 100 (right).
fn balance_text(v: u8) -> String {
    match v {
        50 => "中央".into(),
        0..50 => format!("左 {}", 50 - v),
        _ => format!("右 {}", v - 50),
    }
}

fn minutes_name(minutes: u8) -> String {
    match minutes {
        0 => "オフ".into(),
        60.. => format!("{} 時間", minutes / 60),
        m => format!("{m} 分"),
    }
}

fn eq_preset_name(p: u8) -> String {
    match p {
        qtil::PRESET_OFF => "オフ".into(),
        qtil::PRESET_USER => "ユーザー設定".into(),
        n => format!("プリセット {n}"),
    }
}

fn frequency_label(hz: u16) -> String {
    if hz >= 1000 {
        let k = hz as f32 / 1000.0;
        if hz.is_multiple_of(1000) { format!("{k:.0} kHz") } else { format!("{k:.1} kHz") }
    } else {
        format!("{hz} Hz")
    }
}

fn language_name(code: u8) -> &'static str {
    match code {
        0 => "English",
        1 => "中国語",
        2 => "ドイツ語",
        3 => "日本語",
        4 => "フランス語",
        5 => "スペイン語",
        6 => "イタリア語",
        _ => "?",
    }
}

/// Gesture of one earbud (odd codes are the left earbud, even codes the right one).
fn gesture_name(code: u8) -> &'static str {
    match code {
        1 | 2 => "1 回タップ",
        3 | 4 => "2 回タップ",
        5 | 6 => "3 回タップ",
        7 | 8 => "長押し",
        _ => "?",
    }
}

fn action_name(code: u8) -> &'static str {
    match code {
        feature::ACTION_NONE => "なし",
        1 => "音量を上げる",
        2 => "音量を下げる",
        3 => "再生 / 一時停止",
        4 => "ゲームモード",
        5 => "前の曲",
        6 => "次の曲",
        7 => "ノイズコントロール切り替え",
        8 => "音声アシスタント",
        _ => "?",
    }
}
