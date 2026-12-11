//! The pages shown on the content layer. Each setting lives on one page, as a card with its
//! header, a short description (or the reason it is unavailable) and its control on the right.

use eframe::egui::{self, Align, Layout, Ui};
use peats::controller::{Command, Connection};
use peats::proto::qtil::{self, Fit};
use peats::proto::{self, NoiseControl};
use peats::transport::LinkKind;

use super::icons;
use super::theme::{self, Palette};
use super::widgets::{self, Kind, Mark, Severity, card, section, setting_card, setting_row, switch};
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
            Page::General => "装着と通知音",
            Page::Tools => "ツール",
            Page::About => "情報",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Page::Home => icons::HOME,
            Page::Sound => icons::EQUALIZER,
            Page::Touch => icons::TOUCH_POINTER,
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
    pub(crate) fn page_body(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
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
            widgets::info_bar(ui, Severity::Info, true, "", &n, false, |_| {});
            shown = true;
        }
        if let Some(e) = self.error.clone() {
            if widgets::info_bar(ui, Severity::Error, false, "エラー", &e, true, |_| {}) {
                self.error = None;
            }
            shown = true;
        }
        if self.page != Page::Home && self.page != Page::About {
            match self.conn {
                Connection::Disconnected => {
                    let mut connect = false;
                    widgets::info_bar(ui, Severity::Warning, false, "未接続", "イヤホンに接続していません。", false, |ui| {
                        connect = widgets::button(ui, Kind::Accent, None, "接続").clicked();
                    });
                    if connect {
                        self.connect();
                    }
                    shown = true;
                }
                Connection::Connecting(_) => {
                    widgets::info_bar(ui, Severity::Info, true, "", "イヤホンに接続しています…", false, |_| {});
                    shown = true;
                }
                Connection::Connected(_) => {}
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
        section(ui, "ノイズコントロール");
        self.noise_card(ui);
        section(ui, "クイック設定");
        self.game_mode_card(ui);
        self.dolby_card(ui);
    }

    /// Device name, connection, and the three battery levels.
    fn device_card(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let (dot, mut line) = self.status_text(&p);
        if let (true, Some(fw)) = (self.connected(), &self.state.firmware) {
            line += &format!("　·　ファームウェア {}", fw.version);
        }
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            egui::Sides::new().shrink_left().height(64.0).spacing(16.0).show(
                ui,
                |ui| {
                    widgets::icon_badge(ui, icons::EARBUD, 56.0, p.accent);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(theme::caption("SOUNDPEATS").color(p.text_secondary));
                        ui.label(theme::subtitle("Air6 Pro").color(p.text));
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
                    Connection::Connecting(_) => {
                        ui.add(egui::Spinner::new().size(20.0).color(p.accent));
                    }
                    Connection::Disconnected => {
                        if widgets::button(ui, Kind::Accent, Some(icons::BLUETOOTH), "接続").clicked() {
                            self.connect();
                        }
                        self.link_combo(ui);
                    }
                },
            );
            ui.add_space(4.0);
            widgets::divider(ui);
            ui.add_space(12.0);
            match self.conn {
                Connection::Connected(_) => self.battery_tiles(ui),
                Connection::Connecting(_) => {
                    ui.label(theme::body("イヤホンに接続しています。しばらくお待ちください。").color(p.text_secondary));
                }
                Connection::Disconnected => {
                    ui.label(theme::body("イヤホンに接続していません。").color(p.text));
                    ui.label(
                        theme::caption("イヤホンをケースから出し、この PC とペアリングされていることを確かめてから「接続」を押してください。")
                            .color(p.text_secondary),
                    );
                }
            }
            ui.add_space(4.0);
        });
    }

    fn battery_tiles(&self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let items = [
            ("左イヤホン", self.state.battery_left),
            ("右イヤホン", self.state.battery_right),
            ("充電ケース", self.state.battery_case),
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
            let modes = [
                (NoiseControl::Off, icons::HEADPHONE, "オフ"),
                (NoiseControl::Anc, icons::QUIET, "ノイズキャンセリング"),
                (NoiseControl::Transparency, icons::EAR, "外音取り込み"),
            ];
            let tiles: Vec<_> = modes.iter().map(|m| (m.1, m.2)).collect();
            let selected = modes.iter().position(|m| Some(m.0) == self.state.noise_control);
            let picked = ui.add_enabled_ui(connected, |ui| widgets::mode_tiles(ui, &tiles, selected)).inner;
            if let Some(i) = picked {
                let mode = modes[i].0;
                self.state.noise_control = Some(mode);
                self.send(Command::SetNoiseControl(mode));
            }

            let (scenes, name, transparency): (&[(u8, bool)], fn(u8) -> Option<&'static str>, bool) = match self.state.noise_control {
                Some(NoiseControl::Anc) => (&self.state.anc_scenes, anc_scene_name, false),
                Some(NoiseControl::Transparency) => (&self.state.transparency_scenes, transparency_scene_name, true),
                _ => (&[], anc_scene_name, false),
            };
            let mut picked = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.add_sized([56.0, 32.0], egui::Label::new(theme::caption("シーン").color(p.text_secondary)));
                if self.state.noise_control == Some(NoiseControl::Off) {
                    ui.label(theme::caption("ノイズコントロールがオフのときは選べません").color(p.text_tertiary));
                } else if scenes.is_empty() {
                    ui.label(theme::caption("—").color(p.text_tertiary));
                }
                ui.add_enabled_ui(connected, |ui| {
                    for &(id, active) in scenes {
                        let label = name(id).map_or_else(|| format!("0x{id:02X}"), str::to_string);
                        if widgets::chip(ui, &label, active).on_hover_text(format!("ID 0x{id:02X}")).clicked() && !active {
                            picked = Some(id);
                        }
                    }
                });
            });
            if let Some(id) = picked {
                if transparency {
                    set_active(&mut self.state.transparency_scenes, id);
                    self.send(Command::SetTransparencyScene(id));
                } else {
                    set_active(&mut self.state.anc_scenes, id);
                    self.send(Command::SetAncScene(id));
                }
            }
        });
    }

    fn game_mode_card(&mut self, ui: &mut Ui) {
        let ldac_on = self.state.ldac == Some(true);
        let desc = if ldac_on { "LDAC がオンのあいだは使えません" } else { "音の遅れを小さくします（動画やゲーム向け）" };
        let enabled = self.connected() && !ldac_on;
        setting_card(ui, icons::GAME, "ゲームモード", Some(desc), |ui| {
            if let Some(on) = switch(ui, enabled, self.state.game_mode) {
                self.state.game_mode = Some(on);
                self.send(Command::SetGameMode(on));
            }
        });
    }

    fn dolby_card(&mut self, ui: &mut Ui) {
        let connected = self.connected();
        setting_card(ui, icons::AUDIO, "Dolby Audio", Some("Dolby の音響効果を使います"), |ui| {
            if let Some(on) = switch(ui, connected, self.state.dolby) {
                self.state.dolby = Some(on);
                self.send(Command::SetDolby(on));
            }
        });
    }

    // --- Sound ----------------------------------------------------------------------------

    fn sound_page(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        section(ui, "オーディオ");
        self.dolby_card(ui);
        self.game_mode_card(ui);

        section(ui, "イコライザー");
        let has_eq = self.state.has_eq();
        setting_card(ui, icons::EQUALIZER, "プリセット", Some("イヤホン本体のイコライザー（Qualcomm）"), |ui| {
            ui.add_enabled_ui(connected && has_eq, |ui| {
                let selected = self.state.eq_selected;
                let mut picked = None;
                egui::ComboBox::from_id_salt("eq")
                    .width(200.0)
                    .selected_text(selected.map_or_else(|| "—".to_string(), eq_preset_name))
                    .show_ui(ui, |ui| {
                        for &preset in &self.state.eq_presets {
                            if ui.selectable_label(Some(preset) == selected, eq_preset_name(preset)).clicked() && Some(preset) != selected {
                                picked = Some(preset);
                            }
                        }
                    });
                if let Some(preset) = picked {
                    self.state.eq_selected = Some(preset);
                    self.send(Command::SetEqPreset(preset));
                }
            });
        });

        if self.state.eq_selected == Some(qtil::PRESET_USER) && !self.state.eq_bands.is_empty() {
            self.eq_card(ui, connected);
        } else if has_eq {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::caption("「ユーザー設定」を選ぶと、5 つの帯域を自分で調整できます。").color(p.text_secondary));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ok = connected && self.state.eq_presets.contains(&qtil::PRESET_USER);
                        if ui.add_enabled_ui(ok, |ui| widgets::button(ui, Kind::Standard, None, "ユーザー設定にする")).inner.clicked() {
                            self.state.eq_selected = Some(qtil::PRESET_USER);
                            self.send(Command::SetEqPreset(qtil::PRESET_USER));
                        }
                    });
                });
            });
        }
        ui.add_space(8.0);
        ui.label(
            theme::caption(
                "公式アプリのイコライザー（プリセットはサーバーから配信）とは別の仕組みです。プリセット 1〜9 の名前は分かっていません。",
            )
            .color(p.text_tertiary),
        );
    }

    /// Graph of the five user EQ bands; a band is sent when its drag ends.
    fn eq_card(&mut self, ui: &mut Ui, connected: bool) {
        let p = Palette::of(ui.ctx());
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
                        self.state.eq_bands[e.band].gain_raw = (e.gain * 60.0).round() as i16;
                        self.send(Command::SetEqGain(band.index, e.gain));
                    }
                } else {
                    self.eq_drag = Some((band.index, e.gain));
                }
            }
            widgets::divider(ui);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(theme::caption("点を上下にドラッグして調整します（±12 dB）").color(p.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let flat = self.state.eq_bands.iter().all(|b| b.gain_raw == 0);
                    let ok = connected && !flat;
                    if ui.add_enabled_ui(ok, |ui| widgets::button(ui, Kind::Standard, Some(icons::REFRESH), "フラットに戻す")).inner.clicked() {
                        for b in &mut self.state.eq_bands {
                            if b.gain_raw != 0 {
                                b.gain_raw = 0;
                                let index = b.index;
                                if !self.demo {
                                    self.ctl.send(Command::SetEqGain(index, 0.0));
                                }
                            }
                        }
                    }
                });
            });
        });
    }

    // --- Touch ----------------------------------------------------------------------------

    fn touch_page(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        setting_card(ui, icons::TOUCH, "タッチ操作を無効にする", Some("イヤホンに触れても反応しないようにします"), |ui| {
            if let Some(on) = switch(ui, connected, self.state.touch_disabled) {
                self.state.touch_disabled = Some(on);
                self.send(Command::SetTouchDisabled(on));
            }
        });

        section(ui, "ジェスチャーの割り当て");
        if self.state.key_mapping.is_empty() {
            card(ui, |ui| {
                ui.label(theme::body("割り当てを読み込んでいません").color(p.text_secondary));
            });
            return;
        }
        let mut change = None;
        let mut side = |ui: &mut Ui, left: bool| {
            card(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.label(theme::icon(icons::EARBUD, 18.0).color(p.accent));
                    ui.label(theme::body_strong(if left { "左イヤホン" } else { "右イヤホン" }).color(p.text));
                });
                ui.add_space(2.0);
                widgets::divider(ui);
                ui.add_enabled_ui(connected, |ui| {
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
                                        for a in 1..=8u8 {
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
        if let Some((g, a)) = change {
            if let Some(entry) = self.state.key_mapping.iter_mut().find(|e| e.0 == g) {
                entry.1 = a;
            }
            self.send(Command::SetKeyMapping(g, a));
        }
    }

    // --- Connection -----------------------------------------------------------------------

    fn connection_page(&mut self, ui: &mut Ui) {
        let connected = self.connected();
        section(ui, "この PC との接続");
        let (header, desc) = match self.conn {
            Connection::Connected(k) => ("接続中", format!("{} で接続しています", link_name(k))),
            Connection::Connecting(k) => ("接続しています…", format!("{} で接続しています", link_name(k))),
            Connection::Disconnected => ("未接続", "イヤホンに接続していません".to_string()),
        };
        setting_card(ui, icons::BLUETOOTH, header, Some(&desc), |ui| match self.conn {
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
                    if widgets::button(ui, Kind::Standard, Some(icons::REFRESH), "再読み込み").clicked() {
                        self.send(Command::Refresh);
                    }
                });
            }
        });
        setting_card(ui, icons::LINK, "接続方式", Some("切断しているときだけ変えられます"), |ui| self.link_combo(ui));

        section(ui, "イヤホンの接続設定");
        setting_card(
            ui,
            icons::DEVICES,
            "マルチポイント接続",
            Some("2 台の機器に同時に接続します。LDAC とは同時に使えません。切り替えるとイヤホンが再起動します"),
            |ui| {
                if let Some(on) = switch(ui, connected, self.state.multipoint) {
                    self.confirm = Some(reboot_confirm(format!("マルチポイント接続を{}にします", on_off(on)), !on, Command::SetMultipoint(on)));
                }
            },
        );
        setting_card(
            ui,
            icons::MUSIC_NOTE,
            "LDAC",
            Some("高音質のコーデック（対応する Android スマホ向け）。切り替えるとイヤホンが再起動します"),
            |ui| {
                if let Some(on) = switch(ui, connected, self.state.ldac) {
                    self.confirm = Some(reboot_confirm(format!("LDAC を{}にします", on_off(on)), on, Command::SetLdac(on)));
                }
            },
        );
        setting_card(ui, icons::BLUETOOTH, "LE Audio", Some("Bluetooth LE Audio で接続します（実機ではまだ試していません）"), |ui| {
            if let Some(on) = switch(ui, connected, self.state.le_audio) {
                self.confirm = Some(Confirm {
                    title: format!("LE Audio を{}にします", on_off(on)),
                    points: vec![
                        "この切り替えはまだ実機で試していません。".into(),
                        "Windows やスマホとの接続のしかたが変わる可能性があります。".into(),
                    ],
                    command: Command::SetLeAudio(on),
                });
            }
        });
    }

    fn link_combo(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.conn == Connection::Disconnected, |ui| {
            egui::ComboBox::from_id_salt("link").width(170.0).selected_text(link_name(self.link)).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.link, LinkKind::Ble, link_name(LinkKind::Ble));
                ui.selectable_value(&mut self.link, LinkKind::Spp, link_name(LinkKind::Spp));
            });
        });
    }

    // --- Wearing and prompts ----------------------------------------------------------------

    fn general_page(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();
        section(ui, "装着");
        setting_card(ui, icons::EAR, "装着検出", Some("イヤホンを耳に着けているかどうかを検出します"), |ui| {
            if let Some(on) = switch(ui, connected, self.state.wear_detection) {
                self.state.wear_detection = Some(on);
                self.send(Command::SetWearDetection(on));
            }
        });

        section(ui, "通知音");
        setting_card(ui, icons::VOLUME, "音量", Some("通知音と音声ガイドの大きさ"), |ui| {
            ui.add_enabled_ui(connected && self.state.prompt_volume.is_some(), |ui| {
                let shown = self.prompt_drag.or(self.state.prompt_volume);
                ui.add_sized(
                    [44.0, 32.0],
                    egui::Label::new(theme::body(shown.map_or("—".to_string(), |v| format!("{v} %"))).color(p.text_secondary)),
                );
                let mut v = shown.unwrap_or(0) as f32;
                let r = widgets::slider(ui, &mut v, 0.0..=100.0, 1.0, 220.0);
                let v = v as u8;
                if r.dragged() {
                    self.prompt_drag = Some(v);
                } else if r.drag_stopped() || r.clicked() || (r.changed() && !r.is_pointer_button_down_on()) {
                    self.prompt_drag = None;
                    if Some(v) != self.state.prompt_volume {
                        self.state.prompt_volume = Some(v);
                        self.send(Command::SetPromptVolume(v));
                    }
                } else if r.changed() {
                    self.prompt_drag = Some(v);
                }
            });
        });
        setting_card(ui, icons::LANGUAGE, "言語", Some("音声ガイドの言語"), |ui| {
            ui.add_enabled_ui(connected && self.state.voice_language.is_some(), |ui| {
                let current = self.state.voice_language;
                let mut picked = None;
                egui::ComboBox::from_id_salt("lang").width(170.0).selected_text(current.map_or("—", language_name)).show_ui(ui, |ui| {
                    for &(code, _) in proto::VOICE_LANGUAGES {
                        if ui.selectable_label(Some(code) == current, language_name(code)).clicked() && Some(code) != current {
                            picked = Some(code);
                        }
                    }
                });
                // English and Japanese were checked on the Air6 Pro (2026-12-11); the others may
                // not be on the earbuds (the app gets the list per model from its server).
                if let Some(code) = picked {
                    if VERIFIED_LANGUAGES.contains(&code) {
                        self.state.voice_language = Some(code);
                        self.send(Command::SetVoiceLanguage(code));
                    } else {
                        self.confirm = Some(Confirm {
                            title: format!("音声ガイドの言語を「{}」にします", language_name(code)),
                            points: vec![
                                "Air6 Pro で確かめたのは English と日本語だけです。".into(),
                                "イヤホンに入っていない言語を選んだときの動きは分かりません（公式アプリは機種ごとに選べる言語をサーバーから取ってきます）。".into(),
                                "うまくいかなければ「English」か「日本語」に戻してください。".into(),
                            ],
                            command: Command::SetVoiceLanguage(code),
                        });
                    }
                }
            });
        });
    }

    // --- Tools ----------------------------------------------------------------------------

    fn tools_page(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let connected = self.connected();

        // Find the earbuds.
        let ringing: Vec<&str> = [("左", self.state.ring_left), ("右", self.state.ring_right)]
            .iter()
            .filter(|r| r.1 == Some(true))
            .map(|r| r.0)
            .collect();
        let desc = if ringing.is_empty() {
            "大きな音を鳴らして、イヤホンのある場所を知らせます。耳から外して使ってください".to_string()
        } else {
            format!("{}のイヤホンが鳴っています", ringing.join("・"))
        };
        setting_card(ui, icons::RINGER, "イヤホンを探す", Some(&desc), |ui| {
            // Right-to-left: the right earbud's button comes first.
            for (left, label, state) in [(false, "右", self.state.ring_right), (true, "左", self.state.ring_left)] {
                ui.add_enabled_ui(connected && state.is_some(), |ui| {
                    if state == Some(true) {
                        if widgets::button(ui, Kind::Accent, Some(icons::CANCEL), &format!("{label}を止める")).clicked() {
                            self.set_ring(left, false);
                            self.send(Command::SetRing { left, on: false });
                        }
                    } else if widgets::button(ui, Kind::Standard, Some(icons::RINGER), &format!("{label}を鳴らす")).clicked() {
                        self.confirm = Some(Confirm {
                            title: format!("{label}のイヤホンを鳴らします"),
                            points: vec!["大きな音が鳴ります。耳から外してから鳴らしてください。".into(), "「止める」で止まります。".into()],
                            command: Command::SetRing { left, on: true },
                        });
                    }
                });
            }
        });

        // Fit test, with the last result below.
        card(ui, |ui| {
            setting_row(ui, icons::RULER, "フィット感検出", Some("イヤーチップが耳に合っているかを、テスト音で測ります"), |ui| {
                ui.add_enabled_ui(connected, |ui| {
                    if self.state.fit_testing {
                        if widgets::button(ui, Kind::Standard, None, "止める").clicked() {
                            self.send(Command::FitTest(false));
                        }
                        ui.label(theme::body("測定しています…").color(p.text_secondary));
                        ui.add(egui::Spinner::new().size(16.0).color(p.accent));
                    } else if widgets::button(ui, Kind::Standard, Some(icons::PLAY), "測定を始める").clicked() {
                        self.confirm = Some(Confirm {
                            title: "フィット感検出を始めます".into(),
                            points: vec![
                                "両耳にイヤホンを正しく着けてください。".into(),
                                "音楽や動画を止め、静かな場所で測ってください（テスト音が鳴ります）。".into(),
                                "結果は数秒で出ます。".into(),
                            ],
                            command: Command::FitTest(true),
                        });
                    }
                });
            });
            if let Some((l, r)) = self.state.fit {
                ui.add_space(8.0);
                widgets::divider(ui);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    ui.label(theme::caption("前回の結果").color(p.text_secondary));
                    ui.add_space(12.0);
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

        // Water drainage.
        setting_card(
            ui,
            icons::DROP,
            "排水機能",
            Some("スピーカーから音を鳴らして、入った水を押し出します。耳から外して使い、終わったらオフにしてください"),
            |ui| {
                if let Some(on) = switch(ui, connected, self.state.drainage) {
                    if on {
                        self.confirm = Some(Confirm {
                            title: "排水機能をオンにします".into(),
                            points: vec![
                                "公式アプリの「排水機能」と同じ設定です。スピーカーから音を鳴らして水を押し出します。".into(),
                                "耳から外してから使ってください。終わったらオフにしてください。".into(),
                            ],
                            command: Command::SetDrainage(true),
                        });
                    } else {
                        self.state.drainage = Some(false);
                        self.send(Command::SetDrainage(false));
                    }
                }
            },
        );
    }

    fn set_ring(&mut self, left: bool, on: bool) {
        if left {
            self.state.ring_left = Some(on);
        } else {
            self.state.ring_right = Some(on);
        }
    }

    // --- About ----------------------------------------------------------------------------

    fn about_page(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        section(ui, "デバイス");
        let address = self.address.map_or("—".to_string(), peats::format_address);
        let firmware = self.state.firmware.as_ref().map_or("—".to_string(), |f| format!("{}（{}）", f.version, f.code));
        let link = match self.conn {
            Connection::Connected(k) | Connection::Connecting(k) => link_name(k).to_string(),
            Connection::Disconnected => "未接続".into(),
        };
        let rows = [
            ("モデル", "SOUNDPEATS Air6 Pro".to_string()),
            ("ファームウェア", firmware),
            ("Bluetooth アドレス", address),
            ("接続方式", link),
        ];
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

        section(ui, "このアプリについて");
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(theme::body_strong(format!("soundpeats-pc {}", env!("CARGO_PKG_VERSION"))).color(p.text));
            ui.label(
                theme::caption("SOUNDPEATS 公式 Android アプリの通信を解析して作った、非公式の Windows 用アプリです。").color(p.text_secondary),
            );
        });
        ui.add_space(4.0);
        self.update_card(ui);

        section(ui, "表示名について");
        card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for text in [
                "ノイズキャンセリングのシーン名は公式アプリの表示から、外音取り込みのシーン名は同じ開発元の別機種（H3）の設定から付けています。",
                "イコライザーは Qualcomm 標準のもの（イヤホン本体にあり、読み書きできる）です。公式アプリのイコライザー（プリセットはサーバー配信）とは別の仕組みで、プリセット 1〜9 の名前は分かりません。",
                "マルチポイント接続・LDAC の切り替えではイヤホンが再起動します。このアプリは自動で接続し直します。",
            ] {
                ui.label(theme::caption(text).color(p.text_secondary));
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

/// Confirmation for the multipoint/LDAC switch. `ldac_after` is the LDAC state the change leads to.
pub(crate) fn reboot_confirm(title: String, ldac_after: bool, command: Command) -> Confirm {
    let mut points = vec![
        "イヤホンが再起動し、10秒ほど切断されます（このアプリは自動で再接続します）。".to_string(),
        "スマホなど、ほかの機器もいったん切断されます。".to_string(),
    ];
    if ldac_after {
        points.push("LDAC がオン、マルチポイント接続がオフになります（同時には使えません）。".into());
        points.push("LDAC がオンのあいだはゲームモードを使えません。".into());
        points.push(
            "Windows は標準では LDAC に対応していないので、PC で聴く音は変わらない見込みです（LDAC 対応の Android スマホ向けの設定です）。"
                .into(),
        );
    } else {
        points.push("マルチポイント接続がオン、LDAC がオフになります。".into());
    }
    Confirm { title, points, command }
}

fn set_active(scenes: &mut [(u8, bool)], id: u8) {
    for s in scenes.iter_mut() {
        s.1 = s.0 == id;
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "オン" } else { "オフ" }
}

/// Short ANC scene labels. Names follow the official app's list for the Air6 Pro
/// (アダプティブノイズキャンセリング, 室内…, 屋外…, 屋外交通, 風切り音低減モード), which is in the
/// same order as the ids the earbuds report.
fn anc_scene_name(id: u8) -> Option<&'static str> {
    match id {
        0x11 => Some("アダプティブ"),
        0x12 => Some("室内"),
        0x13 => Some("屋外"),
        0x14 => Some("屋外交通"),
        0x16 => Some("風切り音低減"),
        _ => None,
    }
}

fn transparency_scene_name(id: u8) -> Option<&'static str> {
    match id {
        0x01 => Some("音声強調"),
        0x02 => Some("標準"),
        _ => None,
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

/// Prompt languages checked on the Air6 Pro: English and Japanese.
const VERIFIED_LANGUAGES: &[u8] = &[0, 3];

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
