//! Design tokens: the React build's tokens.css ("Porcelain" light / dark) with the PM blue
//! accent (`data-accent="custom"` in app.css), plus fonts and the global egui style.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};

use crate::settings::Theme;

static DARK: AtomicBool = AtomicBool::new(false);

pub fn dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// `rgb(r g b / a)` as CSS writes it.
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    rgba(r, g, b, a)
}

/// Multiply a colour's opacity (e.g. a disabled control).
pub fn fade(c: Color32, k: f32) -> Color32 {
    c.gamma_multiply(k.clamp(0.0, 1.0))
}

/// `a` over `b`, both possibly translucent (premultiplied "over").
pub fn over(a: Color32, b: Color32) -> Color32 {
    let k = 1.0 - a.a() as f32 / 255.0;
    let m = |x: u8, y: u8| (x as f32 + y as f32 * k).round().min(255.0) as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// CSS `color-mix(in srgb, a p%, b)`.
pub fn mix(a: Color32, p: f32, b: Color32) -> Color32 {
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied().map(|x| x as f32);
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied().map(|x| x as f32);
    let alpha = aa * p + ba * (1.0 - p);
    if alpha <= 0.0 {
        return Color32::TRANSPARENT;
    }
    // Premultiplied interpolation, as color-mix does.
    let ch = |x: f32, y: f32| ((x * aa * p + y * ba * (1.0 - p)) / alpha).round() as u8;
    Color32::from_rgba_unmultiplied(ch(ar, br), ch(ag, bg), ch(ab, bb), alpha.round() as u8)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub struct Tokens {
    pub ink: (u8, u8, u8),
    pub bg_canvas: Color32,
    pub surface_raised: Color32,
    pub surface_overlay: Color32,
    pub surface_inverse: Color32,
    pub state_hover: Color32,
    pub state_pressed: Color32,
    pub control_bg: Color32,
    pub control_bg_hover: Color32,
    pub control_bg_pressed: Color32,
    pub control_border: Color32,
    pub menu_hover: Color32,
    pub state_selected: Color32,
    pub state_selected_border: Color32,
    pub disabled_opacity: f32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub text_inverse: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub divider: Color32,
    pub input_bg: Color32,
    pub input_border: Color32,
    pub track_bg: Color32,
    pub switch_off: Color32,
    pub scrim: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub neutral: Color32,
    pub accent: Color32,
    pub accent_rgb: (u8, u8, u8),
    pub accent_solid: Color32,
    pub accent_solid_hover: Color32,
    pub accent_contrast: Color32,
    /// The frosted main panel's tint (`--panel-tint`).
    pub panel_tint: Color32,
    pub mesh_a: f32,
    pub mesh_b: f32,
    /// `.modal.glass-strong` tint.
    pub modal_tint: Color32,
    /// `--glass-tint-strong`: toasts, popovers, the selection bar.
    pub glass_strong: Color32,
    /// Top / middle (at 38–40 %) / bottom alpha of white in `--glass-sheen`.
    pub sheen: [f32; 3],
    /// Shadow colour base (rgb) for the light theme's tinted shadows.
    pub shadow_rgb: (u8, u8, u8),
    pub footer_shade: Color32,
    pub highlight_top: Color32,
}

impl Tokens {
    pub fn ink(&self, a: f32) -> Color32 {
        rgba(self.ink.0, self.ink.1, self.ink.2, a)
    }
    pub fn accent_a(&self, a: f32) -> Color32 {
        rgba(self.accent_rgb.0, self.accent_rgb.1, self.accent_rgb.2, a)
    }
    pub fn shadow(&self, a: f32) -> Color32 {
        rgba(self.shadow_rgb.0, self.shadow_rgb.1, self.shadow_rgb.2, a)
    }
}

static LIGHT_T: LazyLock<Tokens> = LazyLock::new(|| {
    let ink = (16, 20, 40);
    let i = |a: f32| rgba(16, 20, 40, a);
    let acc = (37, 99, 235);
    let a = |x: f32| rgba(37, 99, 235, x);
    Tokens {
        ink,
        bg_canvas: rgb(0xe6, 0xe8, 0xee),
        surface_raised: rgb(0xff, 0xff, 0xff),
        surface_overlay: rgb(0xff, 0xff, 0xff),
        surface_inverse: rgb(0x16, 0x18, 0x1e),
        state_hover: i(0.04),
        state_pressed: i(0.07),
        control_bg: i(0.045),
        control_bg_hover: i(0.07),
        control_bg_pressed: i(0.10),
        control_border: i(0.08),
        menu_hover: i(0.06),
        state_selected: a(0.10),
        state_selected_border: a(0.28),
        disabled_opacity: 0.45,
        text_primary: rgb(0x11, 0x13, 0x18),
        text_secondary: rgb(0x4a, 0x4f, 0x5c),
        text_tertiary: rgb(0x5e, 0x63, 0x73),
        text_inverse: rgb(0xf4, 0xf5, 0xf8),
        border_subtle: i(0.06),
        border_strong: i(0.17),
        divider: i(0.065),
        input_bg: rgba(255, 255, 255, 0.85),
        input_border: i(0.13),
        track_bg: i(0.075),
        switch_off: i(0.18),
        scrim: rgba(20, 24, 36, 0.28),
        success: rgb(0x0a, 0x7d, 0x50),
        warning: rgb(0x9a, 0x58, 0x00),
        danger: rgb(0xc4, 0x2f, 0x35),
        neutral: rgb(0x64, 0x69, 0x79),
        accent: rgb(0x25, 0x63, 0xeb),
        accent_rgb: acc,
        accent_solid: rgb(0x25, 0x63, 0xeb),
        accent_solid_hover: rgb(0x1d, 0x4e, 0xd8),
        accent_contrast: Color32::WHITE,
        panel_tint: rgba(251, 251, 253, 0.74),
        mesh_a: 0.30,
        mesh_b: 0.22,
        modal_tint: rgba(250, 250, 253, 0.9),
        glass_strong: rgba(250, 250, 253, 0.80),
        sheen: [0.55, 0.18, 0.05],
        shadow_rgb: (16, 20, 40),
        footer_shade: rgba(16, 20, 40, 0.025),
        highlight_top: rgba(255, 255, 255, 0.9),
    }
});

static DARK_T: LazyLock<Tokens> = LazyLock::new(|| {
    let w = |a: f32| rgba(255, 255, 255, a);
    let acc = (96, 165, 250);
    let a = |x: f32| rgba(96, 165, 250, x);
    Tokens {
        ink: (255, 255, 255),
        bg_canvas: rgb(0x07, 0x08, 0x0b),
        surface_raised: rgb(0x14, 0x15, 0x1c),
        surface_overlay: rgb(0x1a, 0x1b, 0x23),
        surface_inverse: rgb(0xec, 0xee, 0xf4),
        state_hover: w(0.045),
        state_pressed: w(0.08),
        control_bg: w(0.06),
        control_bg_hover: w(0.09),
        control_bg_pressed: w(0.12),
        control_border: w(0.08),
        menu_hover: w(0.08),
        state_selected: a(0.14),
        state_selected_border: a(0.32),
        disabled_opacity: 0.4,
        text_primary: rgb(0xec, 0xee, 0xf4),
        text_secondary: rgb(0xa3, 0xa7, 0xb5),
        text_tertiary: rgb(0x88, 0x8d, 0xa1),
        text_inverse: rgb(0x11, 0x13, 0x18),
        border_subtle: w(0.06),
        border_strong: w(0.16),
        divider: w(0.055),
        input_bg: rgba(0, 0, 0, 0.28),
        input_border: w(0.10),
        track_bg: w(0.075),
        switch_off: w(0.16),
        scrim: rgba(3, 4, 8, 0.55),
        success: rgb(0x3d, 0xd6, 0x8c),
        warning: rgb(0xf5, 0xb5, 0x44),
        danger: rgb(0xff, 0x6b, 0x6b),
        neutral: rgb(0x8a, 0x8f, 0xa0),
        accent: rgb(0x60, 0xa5, 0xfa),
        accent_rgb: acc,
        accent_solid: rgb(0x3b, 0x82, 0xf6),
        accent_solid_hover: rgb(0x4f, 0x8f, 0xf7),
        accent_contrast: Color32::WHITE,
        panel_tint: rgba(13, 14, 19, 0.72),
        mesh_a: 0.42,
        mesh_b: 0.32,
        modal_tint: rgba(20, 21, 29, 0.86),
        glass_strong: rgba(24, 25, 34, 0.78),
        sheen: [0.06, 0.015, 0.0],
        shadow_rgb: (0, 0, 0),
        footer_shade: rgba(0, 0, 0, 0.08),
        highlight_top: rgba(255, 255, 255, 0.06),
    }
});

/// The current theme's tokens.
pub fn t() -> &'static Tokens {
    if dark() {
        &DARK_T
    } else {
        &LIGHT_T
    }
}

// ── Type ───────────────────────────────────────────────────────────────────

static F500: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("w500".into()));
static F600: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("w600".into()));
static N400: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("n400".into()));
static N500: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("n500".into()));
static N600: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("n600".into()));
static BANGLA: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("bangla".into()));

/// Inter at a CSS weight (400, 500 or 600).
pub fn font(size: f32, weight: u16) -> FontId {
    match weight {
        0..=450 => FontId::proportional(size),
        451..=550 => FontId::new(size, F500.clone()),
        _ => FontId::new(size, F600.clone()),
    }
}

/// Inter with tabular digits (`.tnum`).
pub fn num(size: f32, weight: u16) -> FontId {
    match weight {
        0..=450 => FontId::new(size, N400.clone()),
        451..=550 => FontId::new(size, N500.clone()),
        _ => FontId::new(size, N600.clone()),
    }
}

/// Anek Bangla 500 (the Day column).
pub fn bangla(size: f32) -> FontId {
    FontId::new(size, BANGLA.clone())
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Text sizes from tokens.css.
pub mod size {
    pub const XS2: f32 = 10.0;
    pub const XS: f32 = 11.0;
    pub const SM: f32 = 12.0;
    pub const BASE: f32 = 13.0;
    pub const MD: f32 = 14.0;
    pub const LG: f32 = 16.0;
}

/// A system font, memory-mapped once (Nirmala UI for Bangla text, Segoe UI and symbols as
/// fallbacks, Consolas for the data folder path).
fn system_font(file: &str) -> Option<FontData> {
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    let f = std::fs::File::open(dir.join("Fonts").join(file)).ok()?;
    // SAFETY: system font files aren't modified while Windows is running.
    let map = unsafe { memmap2::Mmap::map(&f) }.ok()?;
    Some(FontData::from_blob(Arc::new(map), 0))
}

pub fn install(ctx: &egui::Context, theme: Theme) {
    let mut defs = FontDefinitions::empty();
    let mut add = |name: &str, data: FontData| {
        defs.font_data.insert(name.into(), Arc::new(data));
    };
    add("i400", FontData::from_static(include_bytes!("../../assets/fonts/Inter-latin-400.ttf")));
    add("i500", FontData::from_static(include_bytes!("../../assets/fonts/Inter-latin-500.ttf")));
    add("i600", FontData::from_static(include_bytes!("../../assets/fonts/Inter-latin-600.ttf")));
    add("n400", FontData::from_static(include_bytes!("../../assets/fonts/Inter-latin-400-tnum.ttf")));
    add("n500", FontData::from_static(include_bytes!("../../assets/fonts/Inter-latin-500-tnum.ttf")));
    add("n600", FontData::from_static(include_bytes!("../../assets/fonts/Inter-latin-600-tnum.ttf")));
    add("iext", FontData::from_static(include_bytes!("../../assets/fonts/Inter-ext-400.ttf")));
    add("anek", FontData::from_static(include_bytes!("../../assets/fonts/AnekBangla-bengali-500.ttf")));
    let mut fallbacks: Vec<String> = vec!["iext".into()];
    let mut mono_fonts: Vec<String> = vec![];
    for (name, file) in [("nirmala", "Nirmala.ttf"), ("segoe", "segoeui.ttf"), ("symbol", "seguisym.ttf"), ("consolas", "consola.ttf")] {
        if let Some(data) = system_font(file) {
            add(name, data);
            if name == "consolas" {
                mono_fonts.push(name.into());
            } else {
                fallbacks.push(name.into());
            }
        }
    }
    // Bangla in notes falls through to Nirmala UI, like the web build's font stack.
    let chain = |first: &str| -> Vec<String> { std::iter::once(first.to_string()).chain(fallbacks.iter().cloned()).collect() };
    defs.families.insert(FontFamily::Proportional, chain("i400"));
    defs.families.insert(F500.clone(), chain("i500"));
    defs.families.insert(F600.clone(), chain("i600"));
    defs.families.insert(N400.clone(), chain("n400"));
    defs.families.insert(N500.clone(), chain("n500"));
    defs.families.insert(N600.clone(), chain("n600"));
    let mut b = vec!["anek".to_string()];
    b.extend(chain("i500"));
    defs.families.insert(BANGLA.clone(), b);
    mono_fonts.extend(chain("i400"));
    defs.families.insert(FontFamily::Monospace, mono_fonts);
    ctx.set_fonts(defs);
    set_theme(ctx, theme);
}

pub fn set_theme(ctx: &egui::Context, theme: Theme) {
    DARK.store(theme == Theme::Dark, Ordering::Relaxed);
    let k = t();
    ctx.global_style_mut(|s| {
        s.visuals = if dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
        s.spacing.item_spacing = egui::vec2(0.0, 0.0);
        s.spacing.button_padding = egui::vec2(0.0, 0.0);
        s.spacing.interact_size = egui::vec2(0.0, 0.0);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating_width = 6.0;
        s.spacing.scroll.floating_allocated_width = 0.0;
        s.spacing.scroll.fade.strength = 0.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.5;
        s.animation_time = 0.14;
        s.text_styles.insert(egui::TextStyle::Body, font(size::BASE, 400));
        s.text_styles.insert(egui::TextStyle::Button, font(size::BASE, 500));
        s.text_styles.insert(egui::TextStyle::Small, font(size::XS, 400));
        s.text_styles.insert(egui::TextStyle::Monospace, mono(size::XS));
        let v = &mut s.visuals;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = k.surface_overlay;
        v.extreme_bg_color = Color32::TRANSPARENT;
        v.override_text_color = Some(k.text_primary);
        v.selection.bg_fill = k.accent_a(0.32);
        v.selection.stroke = egui::Stroke::new(1.0, k.text_primary);
        v.text_cursor.stroke = egui::Stroke::new(1.5, k.text_primary);
        v.hyperlink_color = k.accent;
        v.widgets.noninteractive.fg_stroke.color = k.text_primary;
        v.widgets.inactive.fg_stroke.color = k.text_primary;
        v.widgets.hovered.fg_stroke.color = k.text_primary;
        v.widgets.active.fg_stroke.color = k.text_primary;
        // Scrollbar handle: --scrollbar-thumb / -hover.
        v.widgets.inactive.bg_fill = k.ink(if dark() { 0.14 } else { 0.16 });
        v.widgets.hovered.bg_fill = k.ink(if dark() { 0.24 } else { 0.28 });
        v.widgets.active.bg_fill = k.ink(if dark() { 0.24 } else { 0.28 });
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.hovered.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.active.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        v.widgets.hovered.bg_stroke = egui::Stroke::NONE;
        v.widgets.active.bg_stroke = egui::Stroke::NONE;
        v.widgets.inactive.expansion = 0.0;
        v.widgets.hovered.expansion = 0.0;
        v.widgets.active.expansion = 0.0;
        v.popup_shadow = egui::epaint::Shadow::NONE;
        v.window_shadow = egui::epaint::Shadow::NONE;
        v.interact_cursor = None;
        v.table.striped = false;
        v.table.cell_margin = egui::Margin::ZERO;
        v.table.header_fill = Color32::TRANSPARENT;
        v.table.header_stroke = egui::Stroke::new(1.0, k.divider);
        v.table.row_stroke = egui::Stroke::NONE;
        v.table.column_stroke = egui::Stroke::NONE;
        v.table.hovered_row_fill = Some(Color32::TRANSPARENT);
        v.table.selected_row_fill = Some(Color32::TRANSPARENT);
    });
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if dark() { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
}
