//! Look of the GUI, modelled on Windows 11 (Fluent Design): neutral layers and cards,
//! the Windows accent color, 4 px corners on controls and 8 px on dialogs and menus,
//! and the Windows type ramp (Caption 12 / Body 14 / Subtitle 20 / Title 28) set in
//! Yu Gothic UI, the Japanese UI font of Windows. Icons come from Segoe Fluent Icons.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Margin, RichText, Shadow, Stroke,
    Style, TextStyle, Theme, Vec2, Visuals,
};

/// Font family names registered by [`install_fonts`].
const SEMIBOLD: &str = "semibold";
const ICONS: &str = "icons";

/// Colors for one theme. Values follow the WinUI theme resources (dark / light).
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    /// Window background, behind the navigation pane.
    pub window: Color32,
    /// Content area (a layer above the window background).
    pub layer: Color32,
    pub layer_stroke: Color32,
    pub card: Color32,
    pub card_stroke: Color32,
    /// Buttons, combo boxes and other controls.
    pub control: Color32,
    pub control_hover: Color32,
    pub control_pressed: Color32,
    pub control_stroke: Color32,
    /// Background of list and navigation items when hovered / selected.
    pub subtle_hover: Color32,
    pub subtle_selected: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    /// Text and glyphs drawn on an accent fill.
    pub on_accent: Color32,
    /// Strong neutral for toggle outlines, slider rails and the like.
    pub strong: Color32,
    /// Weak neutral for progress rails.
    pub rail: Color32,
    pub divider: Color32,
    pub success: Color32,
    pub caution: Color32,
    pub critical: Color32,
    pub info_bg: Color32,
    pub caution_bg: Color32,
    pub critical_bg: Color32,
    /// Menus and pop-ups.
    pub flyout: Color32,
    pub flyout_stroke: Color32,
}

impl Default for Palette {
    fn default() -> Self {
        Palette::dark(DEFAULT_ACCENT_DARK)
    }
}

/// Windows' default blue, as used in dark and light theme.
pub const DEFAULT_ACCENT_DARK: Color32 = Color32::from_rgb(0x60, 0xCD, 0xFF);
pub const DEFAULT_ACCENT_LIGHT: Color32 = Color32::from_rgb(0x00, 0x5F, 0xB8);

fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Palette {
    pub fn dark(accent: Color32) -> Self {
        Palette {
            dark: true,
            window: hex(0x202020),
            layer: hex(0x272727),
            layer_stroke: hex(0x1A1A1A),
            card: hex(0x2D2D2D),
            card_stroke: hex(0x1F1F1F),
            control: hex(0x383838),
            control_hover: hex(0x3E3E3E),
            control_pressed: hex(0x333333),
            control_stroke: hex(0x454545),
            subtle_hover: hex(0x2A2A2A),
            subtle_selected: hex(0x2E2E2E),
            text: hex(0xFFFFFF),
            text_secondary: hex(0xC5C5C5),
            text_tertiary: hex(0x9A9A9A),
            accent,
            accent_hover: accent.lerp_to_gamma(hex(0x2D2D2D), 0.12),
            on_accent: hex(0x000000),
            strong: hex(0x9A9A9A),
            rail: hex(0x454545),
            divider: hex(0x3A3A3A),
            success: hex(0x6CCB5F),
            caution: hex(0xFCE100),
            critical: hex(0xFF99A4),
            info_bg: hex(0x2D2D2D),
            caution_bg: hex(0x433519),
            critical_bg: hex(0x442726),
            flyout: hex(0x2C2C2C),
            flyout_stroke: hex(0x3F3F3F),
        }
    }

    pub fn light(accent: Color32) -> Self {
        Palette {
            dark: false,
            window: hex(0xF3F3F3),
            layer: hex(0xF9F9F9),
            layer_stroke: hex(0xE5E5E5),
            card: hex(0xFFFFFF),
            card_stroke: hex(0xE5E5E5),
            control: hex(0xFBFBFB),
            control_hover: hex(0xF6F6F6),
            control_pressed: hex(0xF0F0F0),
            control_stroke: hex(0xD6D6D6),
            subtle_hover: hex(0xEAEAEA),
            subtle_selected: hex(0xE6E6E6),
            text: hex(0x1A1A1A),
            text_secondary: hex(0x5F5F5F),
            text_tertiary: hex(0x8A8A8A),
            accent,
            accent_hover: accent.lerp_to_gamma(hex(0xFFFFFF), 0.15),
            on_accent: hex(0xFFFFFF),
            strong: hex(0x8A8A8A),
            rail: hex(0xE0E0E0),
            divider: hex(0xEAEAEA),
            success: hex(0x0F7B0F),
            caution: hex(0x9D5D00),
            critical: hex(0xC42B1C),
            info_bg: hex(0xF6F6F6),
            caution_bg: hex(0xFFF4CE),
            critical_bg: hex(0xFDE7E9),
            flyout: hex(0xFCFCFC),
            flyout_stroke: hex(0xE0E0E0),
        }
    }

    /// The palette of the current frame (set by [`Palette::install`]).
    pub fn of(ctx: &egui::Context) -> Palette {
        ctx.data(|d| d.get_temp(Id::unique(PALETTE_KEY))).unwrap_or_default()
    }

    /// Makes this palette the one [`Palette::of`] returns.
    pub fn install(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Id::unique(PALETTE_KEY), self));
    }

    /// Text color for a battery level / status.
    pub fn level_color(&self, percent: u8) -> Color32 {
        match percent {
            0..=19 => self.critical,
            20..=39 => self.caution,
            _ => self.success,
        }
    }
}

const PALETTE_KEY: &str = "soundpeats-palette";

/// Accent colors of the Windows theme: `(for dark theme, for light theme)`.
pub fn system_accent() -> (Color32, Color32) {
    #[cfg(windows)]
    {
        use windows::UI::ViewManagement::{UIColorType, UISettings};
        let read = || -> windows::core::Result<(Color32, Color32)> {
            let s = UISettings::new()?;
            let c = |t| s.GetColorValue(t).map(|c| Color32::from_rgb(c.R, c.G, c.B));
            Ok((c(UIColorType::AccentLight2)?, c(UIColorType::AccentDark1)?))
        };
        if let Ok(colors) = read() {
            return colors;
        }
    }
    (DEFAULT_ACCENT_DARK, DEFAULT_ACCENT_LIGHT)
}

/// egui style for one palette.
pub fn style(p: &Palette) -> Style {
    let mut style = Style::default();
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };

    let radius = CornerRadius::same(4);
    for (w, fill, fg) in [
        (&mut v.widgets.noninteractive, p.card, p.text),
        (&mut v.widgets.inactive, p.control, p.text),
        (&mut v.widgets.hovered, p.control_hover, p.text),
        (&mut v.widgets.active, p.control_pressed, p.text_secondary),
        (&mut v.widgets.open, p.control_pressed, p.text),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, p.control_stroke);
        w.fg_stroke = Stroke::new(1.0, fg);
        w.corner_radius = radius;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.divider);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);

    v.panel_fill = p.window;
    v.window_fill = p.flyout;
    v.window_stroke = Stroke::new(1.0, p.flyout_stroke);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    let shadow = Color32::from_black_alpha(if p.dark { 110 } else { 40 });
    v.window_shadow = Shadow { offset: [0, 8], blur: 32, spread: 0, color: shadow };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: shadow };
    v.window_highlight_topmost = false;
    v.extreme_bg_color = p.control;
    v.faint_bg_color = p.card;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.weak_text_color = Some(p.text_secondary);
    v.warn_fg_color = p.caution;
    v.error_fg_color = p.critical;
    v.slider_trailing_fill = true;
    v.collapsing_header_frame = false;
    v.text_cursor.stroke = Stroke::new(1.5, p.accent);
    style.visuals = v;

    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(8.0, 8.0);
    s.button_padding = Vec2::new(12.0, 5.0);
    s.interact_size = Vec2::new(40.0, 32.0);
    s.combo_height = 320.0;
    s.menu_margin = Margin::same(4);
    s.window_margin = Margin::same(16);

    style.text_styles = [
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Heading, FontId::new(20.0, semibold())),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 0.4;
    style.animation_time = 0.12;
    style
}

pub fn semibold() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

fn icon_family() -> FontFamily {
    FontFamily::Name(ICONS.into())
}

// --- Type ramp --------------------------------------------------------------------------

pub fn caption(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::proportional(12.0))
}

pub fn body(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::proportional(14.0))
}

pub fn body_strong(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::new(14.0, semibold()))
}

pub fn subtitle(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::new(20.0, semibold()))
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).font(FontId::new(28.0, semibold()))
}

/// A Segoe Fluent Icons glyph (see `icons.rs`).
pub fn icon(glyph: &str, size: f32) -> RichText {
    RichText::new(glyph).font(icon_font(size))
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, icon_family())
}

pub fn strong_font(size: f32) -> FontId {
    FontId::new(size, semibold())
}

// --- Fonts --------------------------------------------------------------------------------

fn fonts_dir() -> PathBuf {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    Path::new(&windir).join("Fonts")
}

/// First font of `candidates` (`file`, face index in a .ttc) found in the Windows font folder.
fn load_font(candidates: &[(&str, u32)]) -> Option<FontData> {
    let dir = fonts_dir();
    candidates
        .iter()
        .find_map(|&(file, index)| std::fs::read(dir.join(file)).ok().map(|bytes| FontData::from_blob(Arc::new(bytes), index)))
}

/// egui's built-in fonts have no Japanese glyphs, so the Windows UI fonts are loaded:
/// Yu Gothic UI Regular / Semibold for all text (Latin included, so both share one
/// baseline), and Segoe Fluent Icons (Windows 11; Segoe MDL2 Assets on Windows 10).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();

    let regular = load_font(&[("YuGothM.ttc", 1), ("meiryo.ttc", 0), ("msgothic.ttc", 0), ("NotoSansJP-VF.ttf", 0)]);
    let semibold_font = load_font(&[("YuGothB.ttc", 2), ("meiryob.ttc", 0)]);
    let icons = load_font(&[("SegoeIcons.ttf", 0), ("segmdl2.ttf", 0)]);

    let mut text = Vec::new();
    if let Some(f) = regular {
        fonts.font_data.insert("ui-regular".into(), Arc::new(f));
        text.push("ui-regular".to_string());
    }
    text.extend(defaults.iter().cloned());

    let mut strong = Vec::new();
    if let Some(f) = semibold_font {
        fonts.font_data.insert("ui-semibold".into(), Arc::new(f));
        strong.push("ui-semibold".to_string());
    }
    strong.extend(text.iter().cloned());

    let mut glyphs = Vec::new();
    if let Some(f) = icons {
        fonts.font_data.insert("ui-icons".into(), Arc::new(f));
        glyphs.push("ui-icons".to_string());
    }
    glyphs.extend(text.iter().cloned());

    fonts.families.insert(FontFamily::Proportional, text.clone());
    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    if text.first().is_some_and(|f| f == "ui-regular") {
        mono.push("ui-regular".into());
    }
    fonts.families.insert(semibold(), strong);
    fonts.families.insert(icon_family(), glyphs);
    ctx.set_fonts(fonts);
}

/// Installs both theme styles. `force` overrides the system light/dark setting.
pub fn install_styles(ctx: &egui::Context, accents: (Color32, Color32), force: Option<Theme>) {
    ctx.set_style_of(Theme::Dark, style(&Palette::dark(accents.0)));
    ctx.set_style_of(Theme::Light, style(&Palette::light(accents.1)));
    if let Some(t) = force {
        ctx.set_theme(t);
    }
}
