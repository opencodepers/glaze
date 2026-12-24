//! GitHub Primer design system port for the native egui editor.
//!
//! The values here come from `@primer/primitives` 11.10.1 (functional light and
//! dark themes, base typography, spacing and radius tokens) and
//! `@primer/octicons` 19.44.0 (SVG paths under `assets/octicons`). Primer React
//! components are reproduced as native egui widgets so the editor stays a single
//! Rust binary on Linux, macOS and Windows.

use crate::primer_icons;
use eframe::egui::style::{HandleShape, Selection, WidgetVisuals, Widgets};
use eframe::egui::{
    self, Align2, Color32, Context, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Galley, Id, Margin, Pos2, Rect, Response, Rounding, Sense, Shadow, Stroke, Style, TextStyle,
    Ui, Vec2, Visuals,
};
use std::path::PathBuf;
use std::sync::Arc;

// ---- Tokens -----------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "system" | "auto" => Some(Self::System),
            "light" | "day" => Some(Self::Light),
            "dark" | "night" => Some(Self::Dark),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn resolve(self, system_dark: bool) -> PrimerTheme {
        match self {
            Self::System => {
                if system_dark {
                    PrimerTheme::Dark
                } else {
                    PrimerTheme::Light
                }
            }
            Self::Light => PrimerTheme::Light,
            Self::Dark => PrimerTheme::Dark,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimerTheme {
    Light,
    Dark,
}

impl PrimerTheme {
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    pub fn as_str(self) -> &'static str {
        if self.is_dark() {
            "dark"
        } else {
            "light"
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Self::Light => Palette::light(),
            Self::Dark => Palette::dark(),
        }
    }
}

/// Primer functional colour roles plus the canvas roles derived from them.
/// Hex values match `@primer/primitives` 11.10.1 `functional/themes/light.css`
/// and `dark.css`; alpha hex values use the CSS alpha channel.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub theme: PrimerTheme,

    // Foreground roles.
    pub fg_default: Color32,
    pub fg_muted: Color32,
    pub fg_on_emphasis: Color32,
    pub fg_accent: Color32,
    pub fg_success: Color32,
    pub fg_attention: Color32,
    pub fg_danger: Color32,
    pub fg_disabled: Color32,
    pub fg_done: Color32,
    pub fg_neutral: Color32,

    // Background roles.
    pub bg_default: Color32,
    pub bg_muted: Color32,
    pub bg_inset: Color32,
    pub bg_emphasis: Color32,
    pub bg_inverse: Color32,
    pub bg_accent_muted: Color32,
    pub bg_accent_emphasis: Color32,
    pub bg_success_muted: Color32,
    pub bg_success_emphasis: Color32,
    pub bg_attention_muted: Color32,
    pub bg_danger_muted: Color32,
    pub bg_danger_emphasis: Color32,
    pub bg_disabled: Color32,
    pub bg_neutral_muted: Color32,
    pub bg_done_muted: Color32,
    pub bg_overlay: Color32,

    // Border roles.
    pub border_default: Color32,
    pub border_muted: Color32,
    pub border_emphasis: Color32,
    pub border_disabled: Color32,
    pub border_accent_emphasis: Color32,
    pub border_accent_muted: Color32,
    pub border_success_emphasis: Color32,
    pub border_danger_emphasis: Color32,
    pub border_danger_muted: Color32,
    pub border_attention_emphasis: Color32,
    pub border_translucent: Color32,

    // Control and button roles.
    pub control_bg_rest: Color32,
    pub control_bg_hover: Color32,
    pub control_bg_active: Color32,
    pub control_bg_selected: Color32,
    pub control_bg_disabled: Color32,
    pub control_fg_rest: Color32,
    pub control_fg_disabled: Color32,
    pub control_border_rest: Color32,
    pub control_border_emphasis: Color32,
    pub control_border_disabled: Color32,
    pub control_checked_bg: Color32,
    pub control_checked_hover: Color32,
    pub control_checked_active: Color32,
    pub control_track_rest: Color32,
    pub control_track_hover: Color32,
    pub control_track_active: Color32,
    pub control_knob_rest: Color32,
    pub button_primary_bg: Color32,
    pub button_primary_hover: Color32,
    pub button_primary_active: Color32,
    pub button_danger_hover: Color32,
    pub button_danger_active: Color32,
    pub button_invisible_hover: Color32,

    // Focus, selection and navigation.
    pub focus_outline: Color32,
    pub selection_bg: Color32,
    pub underline_active: Color32,
    pub tooltip_bg: Color32,
    pub tooltip_fg: Color32,

    // Derived canvas chrome role values (still built from Primer neutrals/accents).
    pub canvas_bg: Color32,
    pub canvas_grid: Color32,
    pub node_bg: Color32,
    pub node_header: Color32,
    pub node_border: Color32,
    pub node_selected: Color32,
    pub node_error: Color32,
    pub wire: Color32,
    pub wire_pending: Color32,
    pub port_missing: Color32,
    pub code_bg: Color32,
    pub shadow_floating: Shadow,
    pub shadow_resting: Shadow,
}

fn c(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

fn ca(hex: u32, alpha: u8) -> Color32 {
    let rgb = c(hex);
    Color32::from_rgba_unmultiplied(rgb.r(), rgb.g(), rgb.b(), alpha)
}

impl Palette {
    pub fn light() -> Self {
        Self {
            theme: PrimerTheme::Light,
            fg_default: c(0x1f2328),
            fg_muted: c(0x59636e),
            fg_on_emphasis: c(0xffffff),
            fg_accent: c(0x0969da),
            fg_success: c(0x1a7f37),
            fg_attention: c(0x9a6700),
            fg_danger: c(0xd1242f),
            fg_disabled: c(0x818b98),
            fg_done: c(0x8250df),
            fg_neutral: c(0x59636e),
            bg_default: c(0xffffff),
            bg_muted: c(0xf6f8fa),
            bg_inset: c(0xf6f8fa),
            bg_emphasis: c(0x25292e),
            bg_inverse: c(0x25292e),
            bg_accent_muted: c(0xddf4ff),
            bg_accent_emphasis: c(0x0969da),
            bg_success_muted: c(0xdafbe1),
            bg_success_emphasis: c(0x1f883d),
            bg_attention_muted: c(0xfff8c5),
            bg_danger_muted: c(0xffebe9),
            bg_danger_emphasis: c(0xcf222e),
            bg_disabled: c(0xeff2f5),
            bg_neutral_muted: ca(0x818b98, 0x1f),
            bg_done_muted: c(0xfbefff),
            bg_overlay: c(0xffffff),
            border_default: c(0xd1d9e0),
            border_muted: ca(0xd1d9e0, 0xb3),
            border_emphasis: c(0x818b98),
            border_disabled: ca(0x818b98, 0x1a),
            border_accent_emphasis: c(0x0969da),
            border_accent_muted: ca(0x54aeff, 0x66),
            border_success_emphasis: c(0x1a7f37),
            border_danger_emphasis: c(0xcf222e),
            border_danger_muted: ca(0xff8182, 0x66),
            border_attention_emphasis: c(0x9a6700),
            border_translucent: ca(0x1f2328, 0x26),
            control_bg_rest: c(0xf6f8fa),
            control_bg_hover: c(0xeff2f5),
            control_bg_active: c(0xe6eaef),
            control_bg_selected: c(0xf6f8fa),
            control_bg_disabled: c(0xeff2f5),
            control_fg_rest: c(0x25292e),
            control_fg_disabled: c(0x818b98),
            control_border_rest: c(0xd1d9e0),
            control_border_emphasis: c(0x818b98),
            control_border_disabled: ca(0x818b98, 0x1a),
            control_checked_bg: c(0x0969da),
            control_checked_hover: c(0x0860ca),
            control_checked_active: c(0x0757ba),
            control_track_rest: c(0xe6eaef),
            control_track_hover: c(0xe0e6eb),
            control_track_active: c(0xdae0e7),
            control_knob_rest: c(0xffffff),
            button_primary_bg: c(0x1f883d),
            button_primary_hover: c(0x1c8139),
            button_primary_active: c(0x197935),
            button_danger_hover: c(0xcf222e),
            button_danger_active: c(0xa40e26),
            button_invisible_hover: ca(0x656c76, 0x1a),
            focus_outline: c(0x0969da),
            selection_bg: ca(0x0969da, 0x33),
            underline_active: c(0xfd8c73),
            tooltip_bg: c(0x25292e),
            tooltip_fg: c(0xffffff),
            canvas_bg: c(0xf6f8fa),
            canvas_grid: ca(0x1f2328, 0x12),
            node_bg: c(0xffffff),
            node_header: c(0xf6f8fa),
            node_border: c(0xd1d9e0),
            node_selected: c(0x0969da),
            node_error: c(0xcf222e),
            wire: c(0x59636e),
            wire_pending: c(0x0969da),
            port_missing: c(0xffffff),
            code_bg: c(0xf6f8fa),
            shadow_floating: Shadow {
                offset: Vec2::new(0.0, 8.0),
                blur: 18.0,
                spread: 1.0,
                color: Color32::from_rgba_unmultiplied(0x25, 0x29, 0x2e, 0x26),
            },
            shadow_resting: Shadow {
                offset: Vec2::new(0.0, 1.0),
                blur: 2.0,
                spread: 0.0,
                color: Color32::from_rgba_unmultiplied(0x1f, 0x23, 0x28, 0x14),
            },
        }
    }

    pub fn dark() -> Self {
        Self {
            theme: PrimerTheme::Dark,
            fg_default: c(0xf0f6fc),
            fg_muted: c(0x9198a1),
            fg_on_emphasis: c(0xffffff),
            fg_accent: c(0x4493f8),
            fg_success: c(0x3fb950),
            fg_attention: c(0xd29922),
            fg_danger: c(0xf85149),
            fg_disabled: c(0x656c76),
            fg_done: c(0xab7df8),
            fg_neutral: c(0x9198a1),
            bg_default: c(0x0d1117),
            bg_muted: c(0x151b23),
            bg_inset: c(0x010409),
            bg_emphasis: c(0x3d444d),
            bg_inverse: c(0xffffff),
            bg_accent_muted: ca(0x388bfd, 0x1a),
            bg_accent_emphasis: c(0x1f6feb),
            bg_success_muted: ca(0x2ea043, 0x26),
            bg_success_emphasis: c(0x238636),
            bg_attention_muted: ca(0xbb8009, 0x26),
            bg_danger_muted: ca(0xf85149, 0x1a),
            bg_danger_emphasis: c(0xda3633),
            bg_disabled: c(0x212830),
            bg_neutral_muted: ca(0x656c76, 0x33),
            bg_done_muted: ca(0xab7df8, 0x26),
            bg_overlay: c(0x010409),
            border_default: c(0x3d444d),
            border_muted: ca(0x3d444d, 0xb3),
            border_emphasis: c(0x656c76),
            border_disabled: ca(0x656c76, 0x1a),
            border_accent_emphasis: c(0x1f6feb),
            border_accent_muted: ca(0x388bfd, 0x66),
            border_success_emphasis: c(0x238636),
            border_danger_emphasis: c(0xda3633),
            border_danger_muted: ca(0xf85149, 0x66),
            border_attention_emphasis: c(0x9e6a03),
            border_translucent: ca(0xffffff, 0x26),
            control_bg_rest: c(0x212830),
            control_bg_hover: c(0x262c36),
            control_bg_active: c(0x2a313c),
            control_bg_selected: c(0x212830),
            control_bg_disabled: c(0x212830),
            control_fg_rest: c(0xf0f6fc),
            control_fg_disabled: c(0x656c76),
            control_border_rest: c(0x3d444d),
            control_border_emphasis: c(0x656c76),
            control_border_disabled: ca(0x656c76, 0x1a),
            control_checked_bg: c(0x1f6feb),
            control_checked_hover: c(0x2a7aef),
            control_checked_active: c(0x3685f3),
            control_track_rest: c(0x010409),
            control_track_hover: c(0x2a313c),
            control_track_active: c(0x2f3742),
            control_knob_rest: c(0x262c36),
            button_primary_bg: c(0x238636),
            button_primary_hover: c(0x29903b),
            button_primary_active: c(0x2e9a40),
            button_danger_hover: c(0xb62324),
            button_danger_active: c(0x8e1b1c),
            button_invisible_hover: ca(0x656c76, 0x33),
            focus_outline: c(0x1f6feb),
            selection_bg: ca(0x1f6feb, 0xb3),
            underline_active: c(0xf78166),
            tooltip_bg: c(0x3d444d),
            tooltip_fg: c(0xffffff),
            canvas_bg: c(0x010409),
            canvas_grid: ca(0xf0f6fc, 0x10),
            node_bg: c(0x151b23),
            node_header: c(0x212830),
            node_border: c(0x3d444d),
            node_selected: c(0x1f6feb),
            node_error: c(0xda3633),
            wire: c(0x9198a1),
            wire_pending: c(0x4493f8),
            port_missing: c(0x0d1117),
            code_bg: c(0x151b23),
            shadow_floating: Shadow {
                offset: Vec2::new(0.0, 12.0),
                blur: 24.0,
                spread: 1.0,
                color: Color32::from_rgba_unmultiplied(0x01, 0x04, 0x09, 0x99),
            },
            shadow_resting: Shadow {
                offset: Vec2::new(0.0, 1.0),
                blur: 2.0,
                spread: 0.0,
                color: Color32::from_rgba_unmultiplied(0x01, 0x04, 0x09, 0x99),
            },
        }
    }

    pub fn floating_shadow(&self) -> Shadow {
        self.shadow_floating
    }
}

// ---- Spacing and type scale -------------------------------------------------

/// Primer 4px spacing scale (base-size tokens 4, 8, 12, 16, 20, 24, 32).
pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_5: f32 = 20.0;
pub const SPACE_6: f32 = 24.0;
pub const SPACE_8: f32 = 32.0;

/// Primer radius scale: 3px small, 6px medium/default, 12px large.
pub const RADIUS_SMALL: f32 = 3.0;
pub const RADIUS_MEDIUM: f32 = 6.0;
pub const RADIUS_LARGE: f32 = 12.0;

/// Primer type scale tokens: 12, 14, 16, 20, 32, 40 px.
pub const TEXT_XS: f32 = 12.0;
pub const TEXT_SM: f32 = 14.0;
pub const TEXT_MD: f32 = 16.0;
pub const TEXT_LG: f32 = 20.0;
pub const TEXT_XL: f32 = 32.0;
pub const TEXT_DISPLAY: f32 = 40.0;

/// Primer control heights: small 28px, medium 32px, large 40px.
pub const CONTROL_SMALL: f32 = 28.0;
pub const CONTROL_MEDIUM: f32 = 32.0;
pub const CONTROL_LARGE: f32 = 40.0;

const THEME_ID: &str = "glaze.primer.theme";
const FONT_SEMIBOLD: &str = "primer-semibold";
const FONT_MEDIUM: &str = "primer-medium";

pub fn semibold_family() -> FontFamily {
    FontFamily::Name(FONT_SEMIBOLD.into())
}

pub fn medium_family() -> FontFamily {
    FontFamily::Name(FONT_MEDIUM.into())
}

pub fn semibold_font(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}

pub fn medium_font(size: f32) -> FontId {
    FontId::new(size, medium_family())
}

// ---- Fonts and theme application -------------------------------------------

fn first_existing(candidates: &[&str]) -> Option<Vec<u8>> {
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}

/// Install Primer's system font stack: Mona Sans (not bundled) falls back to
/// the platform UI sans and mono fonts, then to the fonts bundled with egui.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let default_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let sans_candidates = [
        // Windows Segoe UI, macOS SF Pro / Helvetica, Linux Noto / Liberation / DejaVu.
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/Library/Fonts/Arial.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    ];
    let semibold_candidates = [
        "C:\\Windows\\Fonts\\segoeuib.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/Library/Fonts/Arial Bold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    ];
    let medium_candidates = [
        "C:\\Windows\\Fonts\\seguisb.ttf",
        "C:\\Windows\\Fonts\\segoeuib.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    let mono_candidates = [
        "C:\\Windows\\Fonts\\consola.ttf",
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    ];

    let mut prop_stack = Vec::new();
    if let Some(bytes) = first_existing(&sans_candidates) {
        fonts
            .font_data
            .insert("PrimerSans".to_string(), FontData::from_owned(bytes));
        prop_stack.push("PrimerSans".to_string());
    }
    prop_stack.extend(default_prop.clone());

    let mut semibold_stack = Vec::new();
    if let Some(bytes) = first_existing(&semibold_candidates) {
        fonts
            .font_data
            .insert("PrimerSemibold".to_string(), FontData::from_owned(bytes));
        semibold_stack.push("PrimerSemibold".to_string());
    }
    semibold_stack.extend(prop_stack.clone());

    let mut medium_stack = Vec::new();
    if let Some(bytes) = first_existing(&medium_candidates) {
        fonts
            .font_data
            .insert("PrimerMedium".to_string(), FontData::from_owned(bytes));
        medium_stack.push("PrimerMedium".to_string());
    }
    medium_stack.extend(prop_stack.clone());

    let mut mono_stack = Vec::new();
    if let Some(bytes) = first_existing(&mono_candidates) {
        fonts
            .font_data
            .insert("PrimerMono".to_string(), FontData::from_owned(bytes));
        mono_stack.push("PrimerMono".to_string());
    }
    mono_stack.extend(default_mono);

    fonts.families.insert(FontFamily::Proportional, prop_stack);
    fonts.families.insert(FontFamily::Monospace, mono_stack);
    fonts
        .families
        .insert(FontFamily::Name(FONT_SEMIBOLD.into()), semibold_stack);
    fonts
        .families
        .insert(FontFamily::Name(FONT_MEDIUM.into()), medium_stack);
    ctx.set_fonts(fonts);
}

fn widget_visuals(
    bg_fill: Color32,
    weak_bg_fill: Color32,
    border: Color32,
    fg: Color32,
) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill,
        weak_bg_fill,
        bg_stroke: Stroke::new(1.0_f32, border),
        rounding: Rounding::same(RADIUS_MEDIUM),
        fg_stroke: Stroke::new(1.0_f32, fg),
        expansion: 0.0,
    }
}

pub fn visuals(theme: PrimerTheme) -> Visuals {
    let p = theme.palette();
    let mut v = if theme.is_dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.dark_mode = theme.is_dark();
    v.override_text_color = Some(p.fg_default);
    v.panel_fill = p.bg_default;
    v.window_fill = p.bg_overlay;
    v.window_stroke = Stroke::new(1.0_f32, p.border_default);
    v.window_rounding = Rounding::same(RADIUS_LARGE);
    v.menu_rounding = Rounding::same(RADIUS_MEDIUM);
    v.window_shadow = p.floating_shadow();
    v.popup_shadow = p.floating_shadow();
    v.extreme_bg_color = p.bg_default;
    v.faint_bg_color = p.bg_muted;
    v.code_bg_color = p.code_bg;
    v.warn_fg_color = p.fg_attention;
    v.error_fg_color = p.fg_danger;
    v.hyperlink_color = p.fg_accent;
    v.selection = Selection {
        bg_fill: p.selection_bg,
        stroke: Stroke::new(1.0_f32, p.fg_default),
    };
    v.widgets = Widgets {
        noninteractive: widget_visuals(p.bg_default, p.bg_default, p.border_default, p.fg_default),
        inactive: widget_visuals(
            p.control_bg_rest,
            p.control_bg_rest,
            p.control_border_rest,
            p.control_fg_rest,
        ),
        hovered: widget_visuals(
            p.control_bg_hover,
            p.control_bg_hover,
            p.control_border_rest,
            p.fg_default,
        ),
        active: widget_visuals(
            p.control_bg_active,
            p.control_bg_active,
            p.control_border_emphasis,
            p.fg_default,
        ),
        open: widget_visuals(
            p.control_bg_active,
            p.control_bg_active,
            p.control_border_emphasis,
            p.fg_default,
        ),
    };
    v.slider_trailing_fill = true;
    v.handle_shape = HandleShape::Circle;
    v.interact_cursor = Some(CursorIcon::PointingHand);
    v.striped = false;
    v
}

fn base_style(theme: PrimerTheme) -> Style {
    let mut style = Style {
        visuals: visuals(theme),
        ..Style::default()
    };
    style.spacing.item_spacing = Vec2::new(SPACE_2, SPACE_2);
    style.spacing.button_padding = Vec2::new(SPACE_3, 6.0);
    style.spacing.window_margin = Margin::same(SPACE_4);
    style.spacing.menu_margin = Margin::same(SPACE_1);
    style.spacing.indent = SPACE_4;
    style.spacing.interact_size = Vec2::new(CONTROL_MEDIUM, CONTROL_MEDIUM);
    style.spacing.slider_width = 120.0;
    style.spacing.slider_rail_height = 6.0;
    style.spacing.combo_width = 100.0;
    style.spacing.text_edit_width = 160.0;
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.floating_width = 4.0;
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(TEXT_SM, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(TEXT_SM, medium_family()));
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(TEXT_XS, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::new(TEXT_MD, semibold_family()));
    style.animation_time = 0.08;
    style
}

/// Apply Primer tokens, typography and component visuals to an egui context.
pub fn apply(ctx: &Context, theme: PrimerTheme) {
    ctx.set_style(base_style(theme));
    ctx.data_mut(|d| d.insert_temp(Id::new(THEME_ID), theme));
    sync_thread_palette(ctx);
}

/// Current Primer theme, recorded by [`apply`].
pub fn active_theme(ctx: &Context) -> PrimerTheme {
    ctx.data_mut(|d| d.get_temp::<PrimerTheme>(Id::new(THEME_ID)))
        .unwrap_or(PrimerTheme::Light)
}

/// Current Primer palette. Widget helpers and the canvas read this.
pub fn palette(ctx: &Context) -> Palette {
    active_theme(ctx).palette()
}

/// Palette of the current UI. Handy inside panels and windows.
pub fn pal(ui: &Ui) -> Palette {
    palette(ui.ctx())
}

pub fn system_is_dark(ctx: &Context) -> bool {
    matches!(ctx.system_theme(), Some(egui::Theme::Dark))
}

// ---- Settings persistence ---------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UiSettings {
    pub theme: ThemeMode,
    /// Evaluation device preference: Auto, CPU or GPU.
    #[serde(default)]
    pub eval_device: glaze_core::eval::EvalDevice,
    /// Streamed evaluation spill folder. Empty uses GLAZE_SPILL_DIR, then the
    /// system temp folder (v2.9.0).
    #[serde(default)]
    pub spill_dir: String,
    /// CPU threads for parallel graph evaluation. 0 means Default (GLAZE_THREADS,
    /// then all available CPU threads). Added in v3.0.0.
    #[serde(default)]
    pub threads: usize,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            eval_device: glaze_core::eval::EvalDevice::Auto,
            spill_dir: String::new(),
            threads: 0,
        }
    }
}

fn theme_serde() -> serde_json::Value {
    serde_json::json!({ "theme": "system", "eval_device": "auto", "spill_dir": "", "threads": 0 })
}

pub fn settings_path() -> PathBuf {
    if let Ok(path) = std::env::var("GLAZE_SETTINGS_PATH") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    let base = if cfg!(target_os = "windows") {
        std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
    } else if cfg!(target_os = "macos") {
        std::env::var("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support"))
            .unwrap_or_else(|_| std::env::temp_dir())
    } else {
        std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|_| std::env::temp_dir())
    };
    base.join("glaze").join("settings.json")
}

pub fn load_settings() -> UiSettings {
    let path = settings_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return UiSettings::default();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return UiSettings::default();
    };
    parse_settings(&value)
}

/// Parse a settings JSON value, falling back to defaults for missing or unknown keys.
pub(crate) fn parse_settings(value: &serde_json::Value) -> UiSettings {
    let theme = value
        .get("theme")
        .and_then(|v| v.as_str())
        .and_then(ThemeMode::parse)
        .unwrap_or(ThemeMode::System);
    let eval_device = value
        .get("eval_device")
        .and_then(|v| v.as_str())
        .and_then(glaze_core::eval::EvalDevice::parse)
        .unwrap_or(glaze_core::eval::EvalDevice::Auto);
    let spill_dir = value
        .get("spill_dir")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let threads = value
        .get("threads")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .clamp(0, 256) as usize;
    UiSettings {
        theme,
        eval_device,
        spill_dir,
        threads,
    }
}

pub fn save_settings(settings: &UiSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create settings folder: {e}"))?;
    }
    let value = serde_json::to_value(settings)
        .unwrap_or_else(|_| theme_serde())
        .as_object()
        .cloned()
        .map(|mut m| {
            m.insert(
                "theme".to_string(),
                serde_json::Value::String(settings.theme.as_str().to_string()),
            );
            m.insert(
                "eval_device".to_string(),
                serde_json::Value::String(settings.eval_device.as_str().to_string()),
            );
            m.insert(
                "spill_dir".to_string(),
                serde_json::Value::String(settings.spill_dir.clone()),
            );
            m.insert(
                "threads".to_string(),
                serde_json::Value::Number(serde_json::Number::from(settings.threads)),
            );
            serde_json::Value::Object(m)
        })
        .unwrap_or_else(theme_serde);
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("cannot write settings: {e}"))
}

// ---- Octicons ---------------------------------------------------------------

fn decode_icon_png(bytes: &[u8]) -> Option<egui::ColorImage> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    let bytes = &buffer[..info.buffer_size()];
    let size = [info.width as usize, info.height as usize];
    match info.color_type {
        png::ColorType::Rgba => Some(egui::ColorImage::from_rgba_unmultiplied(size, bytes)),
        png::ColorType::Rgb => Some(egui::ColorImage::from_rgb(size, bytes)),
        _ => None,
    }
}

/// Load an Octicon as a white 64px texture. Tint it when drawing or use
/// [`icon_image`] / [`paint_icon`].
pub fn icon_texture(ctx: &Context, name: &str) -> Option<egui::TextureHandle> {
    let id = Id::new(("glaze.primer.icon", name));
    if let Some(tex) = ctx.data_mut(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(tex);
    }
    let bytes = primer_icons::png(name)?;
    let image = decode_icon_png(bytes)?;
    let tex = ctx.load_texture(
        format!("primer-octicon-{name}"),
        image,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

/// Paint a Primer Octicon into `rect` with a token colour.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, name: &str, color: Color32) {
    if let Some(tex) = icon_texture(painter.ctx(), name) {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
    }
}

/// An Octicon image widget, tinted with a Primer colour.
pub fn icon_image<'a>(ctx: &Context, name: &str, size: f32, color: Color32) -> egui::Image<'a> {
    if let Some(tex) = icon_texture(ctx, name) {
        egui::Image::new((tex.id(), Vec2::splat(size))).tint(color)
    } else {
        egui::Image::new((egui::TextureId::Managed(0), Vec2::splat(size))).tint(color)
    }
}

// ---- Text helpers -----------------------------------------------------------

pub fn heading(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    ui.label(
        egui::RichText::new(text)
            .font(semibold_font(TEXT_MD))
            .color(p.fg_default),
    )
}

pub fn subheading(ui: &mut Ui, text: &str) -> Response {
    let p = pal(ui);
    ui.label(
        egui::RichText::new(text)
            .font(semibold_font(TEXT_SM))
            .color(p.fg_default),
    )
}

pub fn caption(ui: &mut Ui, text: impl Into<String>) -> Response {
    let p = pal(ui);
    ui.label(
        egui::RichText::new(text.into())
            .font(FontId::new(TEXT_XS, FontFamily::Proportional))
            .color(p.fg_muted),
    )
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    let p = pal(ui);
    ui.label(
        egui::RichText::new(text.into())
            .font(FontId::new(TEXT_SM, FontFamily::Proportional))
            .color(p.fg_muted),
    )
}

pub fn mono(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    ui.label(
        egui::RichText::new(text.into())
            .font(FontId::new(12.5, FontFamily::Monospace))
            .color(color),
    )
}

/// A framed panel heading row with a leading Octicon and optional right content.
pub fn panel_header(ui: &mut Ui, icon: &str, title: &str) {
    let p = pal(ui);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        paint_icon(ui.painter(), rect, icon, p.fg_muted);
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(title)
                .font(semibold_font(TEXT_SM))
                .color(p.fg_default),
        );
    });
}

// ---- Buttons, tabs, toggles and other Primer components ---------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Default,
    Primary,
    Danger,
    Invisible,
}

#[derive(Debug, Clone, Copy)]
struct ButtonSpec {
    kind: ButtonKind,
    small: bool,
    enabled: bool,
}

fn paint_button(ui: &mut Ui, label: &str, icon: Option<&str>, spec: ButtonSpec) -> Response {
    let p = pal(ui);
    let font = if spec.small {
        FontId::new(TEXT_XS, medium_family())
    } else {
        FontId::new(TEXT_SM, medium_family())
    };
    let icon_size = if spec.small { 12.0 } else { 16.0 };
    let height = if spec.small {
        CONTROL_SMALL
    } else {
        CONTROL_MEDIUM
    };
    let pad_x = if label.is_empty() {
        if spec.small {
            7.0
        } else {
            8.0
        }
    } else if spec.small {
        SPACE_2
    } else {
        SPACE_3
    };
    let fg = if !spec.enabled {
        p.fg_disabled
    } else {
        match spec.kind {
            ButtonKind::Primary => p.fg_on_emphasis,
            ButtonKind::Danger => p.fg_danger,
            ButtonKind::Default | ButtonKind::Invisible => p.control_fg_rest,
        }
    };
    let galley: Arc<Galley> = if label.is_empty() {
        ui.painter().layout_no_wrap(String::new(), font.clone(), fg)
    } else {
        ui.painter()
            .layout_no_wrap(label.to_owned(), font.clone(), fg)
    };
    let text_w = if label.is_empty() {
        0.0
    } else {
        galley.size().x
    };
    let gap = if icon.is_some() && !label.is_empty() {
        SPACE_2
    } else {
        0.0
    };
    let icon_w = if icon.is_some() { icon_size } else { 0.0 };
    let width = if label.is_empty() {
        height
    } else {
        (pad_x * 2.0 + icon_w + gap + text_w).max(height)
    };
    let sense = if spec.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    let hovered = spec.enabled && response.hovered();
    let pressed = spec.enabled && response.is_pointer_button_down_on();
    let rounding = Rounding::same(RADIUS_MEDIUM);

    let (bg, border) = if !spec.enabled {
        match spec.kind {
            ButtonKind::Primary => (ca(0x95d8a6, 0x66), p.border_translucent),
            ButtonKind::Danger => (p.control_bg_disabled, p.border_disabled),
            ButtonKind::Default => (p.control_bg_disabled, p.border_disabled),
            ButtonKind::Invisible => (Color32::TRANSPARENT, Color32::TRANSPARENT),
        }
    } else {
        match spec.kind {
            ButtonKind::Primary => (
                if pressed {
                    p.button_primary_active
                } else if hovered {
                    p.button_primary_hover
                } else {
                    p.button_primary_bg
                },
                p.border_translucent,
            ),
            ButtonKind::Danger => {
                if pressed {
                    (p.button_danger_active, p.button_danger_active)
                } else if hovered {
                    (p.button_danger_hover, p.button_danger_hover)
                } else {
                    (p.control_bg_rest, p.control_border_rest)
                }
            }
            ButtonKind::Default => {
                if pressed {
                    (p.control_bg_active, p.control_border_emphasis)
                } else if hovered {
                    (p.control_bg_hover, p.control_border_rest)
                } else {
                    (p.control_bg_rest, p.control_border_rest)
                }
            }
            ButtonKind::Invisible => {
                if pressed {
                    (p.control_bg_active, Color32::TRANSPARENT)
                } else if hovered {
                    (p.button_invisible_hover, Color32::TRANSPARENT)
                } else {
                    (Color32::TRANSPARENT, Color32::TRANSPARENT)
                }
            }
        }
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, rounding, bg);
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, border));
    }
    if spec.enabled && response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            Rounding::same(RADIUS_MEDIUM + 2.0),
            Stroke::new(2.0_f32, p.focus_outline),
        );
    }
    let content_w = icon_w + gap + text_w;
    let mut x = rect.center().x - content_w * 0.5;
    if let Some(icon_name) = icon {
        let icon_rect = Rect::from_center_size(
            Pos2::new(x + icon_w * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        paint_icon(painter, icon_rect, icon_name, fg);
        x += icon_w + gap;
    }
    if !label.is_empty() {
        painter.galley(
            Pos2::new(x, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    }
    response
}

pub fn button(ui: &mut Ui, label: &str) -> Response {
    paint_button(
        ui,
        label,
        None,
        ButtonSpec {
            kind: ButtonKind::Default,
            small: false,
            enabled: true,
        },
    )
}

pub fn button_with_icon(ui: &mut Ui, label: &str, icon: &str) -> Response {
    paint_button(
        ui,
        label,
        Some(icon),
        ButtonSpec {
            kind: ButtonKind::Default,
            small: false,
            enabled: true,
        },
    )
}

pub fn button_enabled(ui: &mut Ui, enabled: bool, label: &str, icon: Option<&str>) -> Response {
    paint_button(
        ui,
        label,
        icon,
        ButtonSpec {
            kind: ButtonKind::Default,
            small: false,
            enabled,
        },
    )
}

pub fn small_button(ui: &mut Ui, label: &str) -> Response {
    paint_button(
        ui,
        label,
        None,
        ButtonSpec {
            kind: ButtonKind::Default,
            small: true,
            enabled: true,
        },
    )
}

pub fn small_button_icon(ui: &mut Ui, label: &str, icon: &str) -> Response {
    paint_button(
        ui,
        label,
        Some(icon),
        ButtonSpec {
            kind: ButtonKind::Default,
            small: true,
            enabled: true,
        },
    )
}

pub fn small_button_icon_enabled(
    ui: &mut Ui,
    enabled: bool,
    label: &str,
    icon: &str,
) -> Response {
    paint_button(
        ui,
        label,
        Some(icon),
        ButtonSpec {
            kind: ButtonKind::Default,
            small: true,
            enabled,
        },
    )
}

pub fn small_button_enabled(
    ui: &mut Ui,
    enabled: bool,
    label: &str,
    icon: Option<&str>,
) -> Response {
    paint_button(
        ui,
        label,
        icon,
        ButtonSpec {
            kind: ButtonKind::Default,
            small: true,
            enabled,
        },
    )
}

pub fn primary_button(ui: &mut Ui, label: &str, icon: Option<&str>) -> Response {
    paint_button(
        ui,
        label,
        icon,
        ButtonSpec {
            kind: ButtonKind::Primary,
            small: false,
            enabled: true,
        },
    )
}

pub fn primary_button_enabled(
    ui: &mut Ui,
    enabled: bool,
    label: &str,
    icon: Option<&str>,
) -> Response {
    paint_button(
        ui,
        label,
        icon,
        ButtonSpec {
            kind: ButtonKind::Primary,
            small: false,
            enabled,
        },
    )
}

pub fn danger_button(ui: &mut Ui, label: &str, icon: Option<&str>) -> Response {
    paint_button(
        ui,
        label,
        icon,
        ButtonSpec {
            kind: ButtonKind::Danger,
            small: false,
            enabled: true,
        },
    )
}

pub fn invisible_button(ui: &mut Ui, label: &str, icon: Option<&str>) -> Response {
    paint_button(
        ui,
        label,
        icon,
        ButtonSpec {
            kind: ButtonKind::Invisible,
            small: false,
            enabled: true,
        },
    )
}

pub fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    paint_button(
        ui,
        "",
        Some(icon),
        ButtonSpec {
            kind: ButtonKind::Invisible,
            small: false,
            enabled: true,
        },
    )
    .on_hover_text(tooltip)
}

pub fn icon_button_small(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    paint_button(
        ui,
        "",
        Some(icon),
        ButtonSpec {
            kind: ButtonKind::Invisible,
            small: true,
            enabled: true,
        },
    )
    .on_hover_text(tooltip)
}

pub fn icon_button_enabled(ui: &mut Ui, enabled: bool, icon: &str, tooltip: &str) -> Response {
    paint_button(
        ui,
        "",
        Some(icon),
        ButtonSpec {
            kind: ButtonKind::Invisible,
            small: true,
            enabled,
        },
    )
    .on_hover_text(tooltip)
}

pub fn icon_button_medium_enabled(
    ui: &mut Ui,
    enabled: bool,
    icon: &str,
    tooltip: &str,
) -> Response {
    paint_button(
        ui,
        "",
        Some(icon),
        ButtonSpec {
            kind: ButtonKind::Invisible,
            small: false,
            enabled,
        },
    )
    .on_hover_text(tooltip)
}

/// Rating star button: filled stars use Primer attention colour.
pub fn rating_button(ui: &mut Ui, filled: bool, tooltip: &str) -> Response {
    let p = pal(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
    let hovered = response.hovered();
    if hovered || response.is_pointer_button_down_on() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, Rounding::same(RADIUS_SMALL), p.button_invisible_hover);
    }
    let fg = if filled {
        p.fg_attention
    } else if hovered {
        p.fg_default
    } else {
        p.fg_muted
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
    paint_icon(
        ui.painter(),
        icon_rect,
        if filled { "star-fill-16" } else { "star-16" },
        fg,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            Rounding::same(RADIUS_SMALL),
            Stroke::new(1.5_f32, p.focus_outline),
        );
    }
    response.on_hover_text(tooltip)
}

/// Dense 20px icon button for table rows, layer stacks and rating rows.
pub fn tiny_icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    tiny_icon_button_enabled(ui, true, icon, tooltip)
}

pub fn tiny_icon_button_enabled(ui: &mut Ui, enabled: bool, icon: &str, tooltip: &str) -> Response {
    let p = pal(ui);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(20.0), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    if hovered || pressed || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            Rounding::same(RADIUS_SMALL),
            if pressed {
                p.control_bg_active
            } else {
                p.button_invisible_hover
            },
        );
    }
    let fg = if !enabled {
        p.fg_disabled
    } else if hovered || response.has_focus() {
        p.fg_default
    } else {
        p.fg_muted
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
    paint_icon(ui.painter(), icon_rect, icon, fg);
    if enabled && response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            Rounding::same(RADIUS_SMALL),
            Stroke::new(1.5_f32, p.focus_outline),
        );
    }
    response.on_hover_text(tooltip)
}

/// Primer UnderlineNav tab. The active tab uses the accent underline colour.
pub fn tab(ui: &mut Ui, selected: bool, label: &str, icon: &str) -> Response {
    let p = pal(ui);
    let font = FontId::new(TEXT_SM, medium_family());
    let fg = if selected { p.fg_default } else { p.fg_muted };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let gap = SPACE_2;
    let width = SPACE_3 * 2.0 + 16.0 + gap + galley.size().x;
    let height = 36.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height() - 2.0)),
            Rounding::same(RADIUS_MEDIUM),
            p.bg_neutral_muted,
        );
    } else if hovered {
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height() - 2.0)),
            Rounding::same(RADIUS_MEDIUM),
            p.button_invisible_hover,
        );
    }
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + SPACE_3 + 8.0, rect.center().y),
        Vec2::splat(16.0),
    );
    paint_icon(painter, icon_rect, icon, fg);
    painter.galley(
        Pos2::new(
            rect.left() + SPACE_3 + 16.0 + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    if selected {
        painter.line_segment(
            [
                Pos2::new(rect.left() + SPACE_2, rect.bottom() - 1.0),
                Pos2::new(rect.right() - SPACE_2, rect.bottom() - 1.0),
            ],
            Stroke::new(2.0_f32, p.underline_active),
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            Rounding::same(RADIUS_MEDIUM),
            Stroke::new(2.0_f32, p.focus_outline),
        );
    }
    response
}

/// Primer ActionList row: full-width, left-aligned 28px list item.
pub fn list_button(ui: &mut Ui, text: &str, mono: bool) -> Response {
    let p = pal(ui);
    let font = if mono {
        FontId::new(12.5, FontFamily::Monospace)
    } else {
        FontId::new(TEXT_SM, FontFamily::Proportional)
    };
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, CONTROL_SMALL), Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let painter = ui.painter();
    if pressed {
        painter.rect_filled(rect, Rounding::same(RADIUS_MEDIUM), p.control_bg_active);
    } else if hovered {
        painter.rect_filled(rect, Rounding::same(RADIUS_MEDIUM), p.bg_neutral_muted);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            Rounding::same(RADIUS_MEDIUM),
            Stroke::new(2.0_f32, p.focus_outline),
        );
    }
    let fg = if hovered || pressed {
        p.fg_default
    } else {
        p.fg_muted
    };
    let galley = painter.layout_no_wrap(text.to_owned(), font, fg);
    painter.galley(
        Pos2::new(
            rect.left() + SPACE_2,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    response
}

/// Primer ToggleSwitch. Toggles `value` on click and returns true when changed.
pub fn toggle(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    let p = pal(ui);
    let font = FontId::new(TEXT_SM, FontFamily::Proportional);
    let galley = if label.is_empty() {
        None
    } else {
        Some(
            ui.painter()
                .layout_no_wrap(label.to_owned(), font, p.fg_default),
        )
    };
    let track_w = 32.0;
    let track_h = 20.0;
    let label_w = galley.as_ref().map(|g| g.size().x + SPACE_2).unwrap_or(0.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(track_w + label_w, 24.0), Sense::click());
    let hovered = response.hovered();
    let track_rect = Rect::from_min_size(
        Pos2::new(rect.left(), rect.center().y - track_h * 0.5),
        Vec2::new(track_w, track_h),
    );
    let painter = ui.painter();
    let track_color = if *value {
        if response.is_pointer_button_down_on() {
            p.control_checked_active
        } else if hovered {
            p.control_checked_hover
        } else {
            p.control_checked_bg
        }
    } else if hovered {
        p.control_track_active
    } else {
        p.control_track_rest
    };
    painter.rect_filled(track_rect, Rounding::same(10.0), track_color);
    painter.rect_stroke(
        track_rect,
        Rounding::same(10.0),
        Stroke::new(1.0_f32, p.control_border_rest),
    );
    let knob_x = if *value {
        track_rect.right() - 10.0
    } else {
        track_rect.left() + 10.0
    };
    let knob_center = Pos2::new(knob_x, track_rect.center().y);
    let knob_fill = if *value {
        p.control_knob_rest
    } else {
        p.fg_muted
    };
    painter.circle_filled(knob_center, 8.0, p.control_knob_rest);
    painter.circle_filled(knob_center, 5.5, knob_fill);
    if let Some(galley) = galley {
        painter.galley(
            Pos2::new(
                track_rect.right() + SPACE_2,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            p.fg_default,
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            Rounding::same(RADIUS_MEDIUM),
            Stroke::new(2.0_f32, p.focus_outline),
        );
    }
    if response.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

/// Primer TextInput: 32px high, default background, control border, 6px radius.
/// Primer checkbox: 16px square, accent fill when checked and an Octicon check mark.
pub fn checkbox(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    let p = pal(ui);
    let mut changed = false;
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::click());
        let hovered = response.hovered();
        let checked = *value;
        let fill = if checked {
            if response.is_pointer_button_down_on() {
                p.control_checked_active
            } else if hovered {
                p.control_checked_hover
            } else {
                p.control_checked_bg
            }
        } else if response.is_pointer_button_down_on() {
            p.control_bg_active
        } else if hovered {
            p.control_bg_hover
        } else {
            p.control_bg_rest
        };
        let border = if checked {
            fill
        } else if hovered {
            p.control_border_emphasis
        } else {
            p.control_border_rest
        };
        let rounding = Rounding::same(RADIUS_SMALL);
        ui.painter().rect_filled(rect, rounding, fill);
        ui.painter()
            .rect_stroke(rect, rounding, Stroke::new(1.0_f32, border));
        if checked {
            let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(12.0));
            paint_icon(ui.painter(), icon_rect, "check-16", p.fg_on_emphasis);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                Rounding::same(RADIUS_SMALL + 2.0),
                Stroke::new(1.5_f32, p.focus_outline),
            );
        }
        let label_resp = ui.label(
            egui::RichText::new(label)
                .font(FontId::new(TEXT_SM, FontFamily::Proportional))
                .color(p.fg_default),
        );
        if response.clicked() || label_resp.clicked() {
            *value = !checked;
            changed = true;
        }
    });
    changed
}

pub fn text_edit(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    text_edit_enabled(ui, true, value, hint, width)
}

pub fn text_edit_enabled(
    ui: &mut Ui,
    enabled: bool,
    value: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    ui.add_enabled(
        enabled,
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(width)
            .margin(Margin::symmetric(SPACE_2 + 2.0, 6.0))
            .font(FontId::new(TEXT_SM, FontFamily::Proportional)),
    )
}

/// Primer ProgressBar: 8px track, 4px radius, accent fill.
pub fn progress_bar(ui: &mut Ui, fraction: f32, width: f32) -> Response {
    let p = pal(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(4.0), p.bg_neutral_muted);
    let fill_w = (fraction.clamp(0.0, 1.0) * rect.width()).max(0.0);
    if fill_w > 0.0 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
        painter.rect_filled(fill, Rounding::same(4.0), p.bg_accent_emphasis);
    }
    response
}

/// Primer Label / Counter pill.
pub fn badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    let font = FontId::new(TEXT_XS, medium_family());
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let size = Vec2::new(galley.size().x + SPACE_2, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(10.0), bg);
    painter.rect_stroke(
        rect,
        Rounding::same(10.0),
        Stroke::new(1.0_f32, fg.gamma_multiply(0.35)),
    );
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    response
}

/// Primer bordered card surface.
pub fn card_frame() -> egui::Frame {
    let p = pal_from_ctx();
    egui::Frame::none()
        .fill(p.bg_default)
        .stroke(Stroke::new(1.0_f32, p.border_default))
        .rounding(Rounding::same(RADIUS_MEDIUM))
        .inner_margin(Margin::same(SPACE_4))
}

/// Thread-local palette used by frame helpers that do not take a `Ui`.
fn pal_from_ctx() -> Palette {
    CURRENT_PALETTE.with(|p| p.get())
}

thread_local! {
    static CURRENT_PALETTE: std::cell::Cell<Palette> = std::cell::Cell::new(Palette::light());
}

/// Dialog frame: 12px radius, overlay background, 1px border and floating shadow.
pub fn dialog_frame(ctx: &Context) -> egui::Frame {
    let p = palette(ctx);
    egui::Frame::window(&ctx.style())
        .fill(p.bg_overlay)
        .stroke(Stroke::new(1.0_f32, p.border_default))
        .rounding(Rounding::same(RADIUS_LARGE))
        .inner_margin(Margin::same(SPACE_4))
        .shadow(p.floating_shadow())
}

/// Card frame bound to the active UI palette.
pub fn card(ui: &Ui) -> egui::Frame {
    let p = pal(ui);
    egui::Frame::none()
        .fill(p.bg_default)
        .stroke(Stroke::new(1.0_f32, p.border_default))
        .rounding(Rounding::same(RADIUS_MEDIUM))
        .inner_margin(Margin::same(SPACE_4))
}

pub fn thin_rule(ui: &mut Ui) {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, p.border_default),
    );
}

pub fn hspace(ui: &mut Ui, px: f32) {
    ui.add_space(px);
}

pub fn thin_vrule(ui: &mut Ui) {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 20.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0_f32, p.border_default),
    );
}

/// Primer category colour role for node headers and palette groups.
pub fn category_color(p: &Palette, cat: glaze_core::nodes::NodeCategory) -> Color32 {
    use glaze_core::nodes::NodeCategory as C;
    match cat {
        C::Generator => p.fg_accent,
        C::Mask => p.fg_attention,
        C::Filter => p.fg_done,
        C::Adjustment => p.fg_attention,
        C::Operation => p.fg_success,
        C::Color => p.fg_done,
        C::Post => p.fg_danger,
        C::Pbr => p.fg_success,
    }
}

/// Tinted header surface built from a Primer neutral and a category colour.
pub fn tint(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 * (1.0 - t) + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * (1.0 - t) + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * (1.0 - t) + b.b() as f32 * t).round() as u8,
    )
}

/// Make `CURRENT_PALETTE` mirror the active theme for helpers without a `Ui`.
pub fn sync_thread_palette(ctx: &Context) {
    let p = palette(ctx);
    CURRENT_PALETTE.with(|cell| cell.set(p));
}

/// Draw an inline notice banner (Primer flash / banner style).
pub fn notice(ui: &mut Ui, kind: NoticeKind, text: &str) {
    let p = pal(ui);
    let (fg, bg, border, icon) = match kind {
        NoticeKind::Info => (
            p.fg_accent,
            p.bg_accent_muted,
            p.border_accent_muted,
            "info-16",
        ),
        NoticeKind::Success => (
            p.fg_success,
            p.bg_success_muted,
            p.border_success_emphasis,
            "check-circle-16",
        ),
        NoticeKind::Warning => (
            p.fg_attention,
            p.bg_attention_muted,
            p.border_attention_emphasis,
            "alert-16",
        ),
        NoticeKind::Danger => (
            p.fg_danger,
            p.bg_danger_muted,
            p.border_danger_muted,
            "x-circle-16",
        ),
    };
    let font = FontId::new(TEXT_XS, FontFamily::Proportional);
    let max_w = (ui.available_width() - SPACE_6 - SPACE_2).max(80.0);
    let galley = ui.painter().layout(text.to_owned(), font, fg, max_w);
    let height = (galley.size().y + SPACE_2 * 2.0).max(32.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(RADIUS_MEDIUM), bg);
    painter.rect_stroke(
        rect,
        Rounding::same(RADIUS_MEDIUM),
        Stroke::new(1.0_f32, border),
    );
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + SPACE_3, rect.top() + SPACE_2 + 2.0),
        Vec2::splat(16.0),
    );
    paint_icon(painter, icon_rect, icon, fg);
    painter.galley(
        Pos2::new(rect.left() + SPACE_3 + 16.0 + SPACE_2, rect.top() + SPACE_2),
        galley,
        fg,
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Warning,
    Danger,
}

impl Palette {
    /// Parse a CSS hex colour such as `#0969da` for screenshot/test use.
    pub fn from_hex(value: &str) -> Option<Color32> {
        let s = value.trim().trim_start_matches('#');
        if s.len() != 6 && s.len() != 8 {
            return None;
        }
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        let a = if s.len() == 8 {
            u8::from_str_radix(&s[6..8], 16).ok()?
        } else {
            255
        };
        Some(Color32::from_rgba_unmultiplied(r, g, b, a))
    }
}

// Keep Align2 imported for downstream users of this module.
#[allow(dead_code)]
fn _align_anchor() -> Align2 {
    Align2::LEFT_TOP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_primer_primitives_light_and_dark() {
        let l = Palette::light();
        assert_eq!(l.fg_default, c(0x1f2328));
        assert_eq!(l.bg_default, c(0xffffff));
        assert_eq!(l.bg_muted, c(0xf6f8fa));
        assert_eq!(l.border_default, c(0xd1d9e0));
        assert_eq!(l.fg_accent, c(0x0969da));
        assert_eq!(l.fg_danger, c(0xd1242f));
        assert_eq!(l.fg_success, c(0x1a7f37));
        assert_eq!(l.underline_active, c(0xfd8c73));
        assert_eq!(l.focus_outline, c(0x0969da));

        let d = Palette::dark();
        assert_eq!(d.fg_default, c(0xf0f6fc));
        assert_eq!(d.bg_default, c(0x0d1117));
        assert_eq!(d.bg_muted, c(0x151b23));
        assert_eq!(d.bg_inset, c(0x010409));
        assert_eq!(d.border_default, c(0x3d444d));
        assert_eq!(d.fg_accent, c(0x4493f8));
        assert_eq!(d.fg_danger, c(0xf85149));
        assert_eq!(d.fg_success, c(0x3fb950));
        assert_eq!(d.underline_active, c(0xf78166));
        assert_eq!(d.focus_outline, c(0x1f6feb));
    }

    #[test]
    fn evaluation_device_setting_parses_and_defaults_to_auto() {
        use glaze_core::eval::EvalDevice;
        let auto = parse_settings(&serde_json::json!({}));
        assert_eq!(auto.theme, ThemeMode::System);
        assert_eq!(auto.eval_device, EvalDevice::Auto);
        let gpu = parse_settings(&serde_json::json!({ "theme": "dark", "eval_device": "gpu" }));
        assert_eq!(gpu.theme, ThemeMode::Dark);
        assert_eq!(gpu.eval_device, EvalDevice::Gpu);
        let cpu = parse_settings(&serde_json::json!({ "theme": "light", "eval_device": "cpu" }));
        assert_eq!(cpu.eval_device, EvalDevice::Cpu);
        let bad = parse_settings(&serde_json::json!({ "eval_device": "tpu" }));
        assert_eq!(bad.eval_device, EvalDevice::Auto);
        let saved = serde_json::json!(UiSettings {
            theme: ThemeMode::Light,
            eval_device: EvalDevice::Gpu,
            spill_dir: String::new(),
            threads: 0,
        });
        assert_eq!(saved["eval_device"], "gpu");
    }

    #[test]
    fn mode_parsing_and_system_resolution() {
        assert_eq!(ThemeMode::parse("system"), Some(ThemeMode::System));
        assert_eq!(ThemeMode::parse("Light"), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::parse("dark"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::parse("nope"), None);
        assert_eq!(ThemeMode::System.resolve(false), PrimerTheme::Light);
        assert_eq!(ThemeMode::System.resolve(true), PrimerTheme::Dark);
        assert_eq!(ThemeMode::Light.resolve(true), PrimerTheme::Light);
        assert_eq!(ThemeMode::Dark.resolve(false), PrimerTheme::Dark);
    }

    #[test]
    fn type_and_spacing_scales_are_primer_values() {
        assert_eq!(
            (TEXT_XS, TEXT_SM, TEXT_MD, TEXT_LG),
            (12.0, 14.0, 16.0, 20.0)
        );
        assert_eq!((TEXT_XL, TEXT_DISPLAY), (32.0, 40.0));
        assert_eq!((SPACE_1, SPACE_2, SPACE_3, SPACE_4), (4.0, 8.0, 12.0, 16.0));
        assert_eq!(
            (RADIUS_SMALL, RADIUS_MEDIUM, RADIUS_LARGE),
            (3.0, 6.0, 12.0)
        );
        assert_eq!(
            (CONTROL_SMALL, CONTROL_MEDIUM, CONTROL_LARGE),
            (28.0, 32.0, 40.0)
        );
    }

    #[test]
    fn all_used_octicons_are_embedded() {
        for name in [
            "workflow-16",
            "plus-16",
            "file-directory-16",
            "download-16",
            "undo-16",
            "redo-16",
            "upload-16",
            "apps-16",
            "stack-16",
            "plug-16",
            "book-16",
            "table-16",
            "gear-16",
            "sun-16",
            "moon-16",
            "device-desktop-16",
            "star-16",
            "star-fill-16",
            "heart-16",
            "heart-fill-16",
            "trash-16",
            "mute-16",
            "unmute-16",
            "eye-16",
            "play-16",
            "stop-16",
            "sync-16",
            "x-16",
            "chevron-left-16",
            "chevron-right-16",
            "chevron-up-16",
            "chevron-down-16",
            "alert-16",
            "check-circle-16",
            "info-16",
            "x-circle-16",
            "package-16",
        ] {
            assert!(primer_icons::png(name).is_some(), "missing Octicon {name}");
        }
    }
}
