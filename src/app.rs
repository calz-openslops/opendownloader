use crate::engine::{AddOptions, CookieSource, DownloadSnapshot, Engine, MediaFormat, Status, ThemeMode};
use eframe::egui;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Align, Align2, Color32, FontFamily, FontId, Layout, Margin, Mesh, Pos2, Rect, Response,
    RichText, Rounding, Sense, Shape, Stroke, TextStyle, TextureHandle, Ui, Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Design tokens — V2 Color Neon2 Light & Night palettes (see Style.md).
// ---------------------------------------------------------------------------

// Night defaults kept as public constants for backwards compatibility.
pub const C_BG: Color32 = Color32::from_rgb(0x0B, 0x13, 0x2B);
pub const C_SURFACE: Color32 = Color32::from_rgb(0x12, 0x1D, 0x3D);
pub const C_SURFACE_HI: Color32 = Color32::from_rgb(0x19, 0x27, 0x4F);
pub const C_LINE: Color32 = Color32::from_rgb(0x25, 0x36, 0x66);
pub const C_TEXT: Color32 = Color32::from_rgb(0xF3, 0xF4, 0xF4);
pub const C_MUTED: Color32 = Color32::from_rgb(0x96, 0xA5, 0xC4);
pub const C_PRIMARY: Color32 = Color32::from_rgb(0x8A, 0xE4, 0xFF);
pub const C_SECONDARY: Color32 = Color32::from_rgb(0x9A, 0x2A, 0xEA);
pub const C_ACCENT: Color32 = Color32::from_rgb(0x00, 0xE0, 0xBB);

pub const C_SUCCESS: Color32 = C_ACCENT;
pub const C_WARN: Color32 = Color32::from_rgb(0xF5, 0xB8, 0x41);
pub const C_DANGER: Color32 = Color32::from_rgb(0xFF, 0x5C, 0x8A);

// Compatibility aliases.
pub const C_LIGHT: Color32 = C_TEXT;
pub const C_DARK: Color32 = C_BG;

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface_hi: Color32,
    pub inset: Color32,
    pub line: Color32,
    pub line_hi: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub primary: Color32,
    pub secondary: Color32,
    pub accent: Color32,
    /// Contrast-safe shades for small text, badges, and borders on `bg`/`surface`.
    pub primary_text: Color32,
    pub secondary_text: Color32,
    pub accent_text: Color32,
    /// High-contrast foreground text on `cta_gradient` (`#8ae4ff` -> `#00e0bb`).
    pub on_cta: Color32,
    pub success: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub shadow_alpha: u8,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg: Color32::from_rgb(0x0B, 0x13, 0x2B),
            surface: Color32::from_rgb(0x12, 0x1D, 0x3D),
            surface_hi: Color32::from_rgb(0x19, 0x27, 0x4F),
            inset: Color32::from_rgb(0x07, 0x0D, 0x1F),
            line: Color32::from_rgb(0x25, 0x36, 0x66),
            line_hi: Color32::from_rgb(0x35, 0x4C, 0x8C),
            text: Color32::from_rgb(0xF3, 0xF4, 0xF4),
            muted: Color32::from_rgb(0x96, 0xA5, 0xC4),
            primary: Color32::from_rgb(0x8A, 0xE4, 0xFF),
            secondary: Color32::from_rgb(0x9A, 0x2A, 0xEA),
            accent: Color32::from_rgb(0x00, 0xE0, 0xBB),
            primary_text: Color32::from_rgb(0x8A, 0xE4, 0xFF),
            secondary_text: Color32::from_rgb(0xBC, 0x6E, 0xFF),
            accent_text: Color32::from_rgb(0x00, 0xE0, 0xBB),
            on_cta: Color32::from_rgb(0x0B, 0x13, 0x2B),
            success: Color32::from_rgb(0x00, 0xE0, 0xBB),
            warn: Color32::from_rgb(0xF5, 0xB8, 0x41),
            danger: Color32::from_rgb(0xFF, 0x5C, 0x8A),
            shadow_alpha: 190,
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg: Color32::from_rgb(0xED, 0xED, 0xED),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_hi: Color32::from_rgb(0xE2, 0xE5, 0xEE),
            inset: Color32::from_rgb(0xF6, 0xF7, 0xFA),
            line: Color32::from_rgb(0xD2, 0xD7, 0xE3),
            line_hi: Color32::from_rgb(0xB4, 0xBE, 0xD4),
            text: Color32::from_rgb(0x0A, 0x0A, 0x0A),
            muted: Color32::from_rgb(0x52, 0x5C, 0x72),
            primary: Color32::from_rgb(0x8A, 0xE4, 0xFF),
            secondary: Color32::from_rgb(0x9A, 0x2A, 0xEA),
            accent: Color32::from_rgb(0x00, 0xE0, 0xBB),
            primary_text: Color32::from_rgb(0x00, 0x7E, 0xA8),
            secondary_text: Color32::from_rgb(0x83, 0x1C, 0xD1),
            accent_text: Color32::from_rgb(0x00, 0x8B, 0x74),
            on_cta: Color32::from_rgb(0x0A, 0x0A, 0x0A),
            success: Color32::from_rgb(0x00, 0x8B, 0x74),
            warn: Color32::from_rgb(0xB8, 0x6E, 0x00),
            danger: Color32::from_rgb(0xCF, 0x1E, 0x52),
            shadow_alpha: 42,
        }
    }

    fn brand_gradient(&self) -> [Color32; 3] {
        [self.secondary_text, self.primary_text, self.accent_text]
    }

    fn cta_gradient(&self) -> [Color32; 2] {
        [self.primary, self.accent]
    }

    fn heading_gradient(&self) -> [Color32; 2] {
        [self.secondary_text, self.primary_text]
    }

    fn progress_gradient(&self) -> [Color32; 3] {
        [self.secondary, self.primary, self.accent]
    }

    fn speed_gradient(&self) -> [Color32; 2] {
        if self.is_dark {
            [self.primary_text, self.accent_text]
        } else {
            [self.secondary_text, self.accent_text]
        }
    }
}

fn tint(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        lerp_u8(a.r(), b.r(), t),
        lerp_u8(a.g(), b.g(), t),
        lerp_u8(a.b(), b.b(), t),
        lerp_u8(a.a(), b.a(), t),
    )
}

fn sample_gradient(stops: &[Color32], t: f32) -> Color32 {
    if stops.is_empty() {
        return Color32::WHITE;
    }
    if stops.len() == 1 {
        return stops[0];
    }
    let t = t.clamp(0.0, 1.0);
    let scaled = t * (stops.len() - 1) as f32;
    let idx = (scaled.floor() as usize).min(stops.len() - 2);
    let local_t = scaled - idx as f32;
    lerp_color(stops[idx], stops[idx + 1], local_t)
}

fn brighten(c: Color32, amount: f32) -> Color32 {
    lerp_color(c, Color32::WHITE, amount)
}

fn darken(c: Color32, amount: f32) -> Color32 {
    lerp_color(c, Color32::BLACK, amount)
}

/// Build a single-line `LayoutJob` with smooth per-character horizontal gradient color.
fn gradient_job(text: &str, font_id: FontId, stops: &[Color32]) -> LayoutJob {
    let mut job = LayoutJob::default();
    let count = text.chars().count();
    let denom = (count.saturating_sub(1)).max(1) as f32;
    for (i, ch) in text.chars().enumerate() {
        let t = if count <= 1 { 0.0 } else { i as f32 / denom };
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        job.append(
            s,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: sample_gradient(stops, t),
                ..Default::default()
            },
        );
    }
    job
}

fn gradient_label(ui: &mut Ui, text: &str, font_id: FontId, stops: &[Color32]) -> Response {
    ui.label(gradient_job(text, font_id, stops))
}

/// Paint a smooth horizontal multi-stop gradient inside a rounded rectangle.
fn paint_gradient_rect(painter: &egui::Painter, rect: Rect, radius: f32, stops: &[Color32]) {
    let w = rect.width();
    let h = rect.height();
    if w <= 0.5 || h <= 0.5 || stops.is_empty() {
        return;
    }

    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let left = rect.left();
    let right = rect.right();
    let top = rect.top();
    let bottom = rect.bottom();

    // Sample X positions: dense near rounded corners + evenly across middle so
    // 3+ color stops interpolate cleanly.
    let mut xs: Vec<f32> = Vec::with_capacity(32);
    const ARC_STEPS: usize = 8;
    if r > 0.25 {
        for i in 0..=ARC_STEPS {
            let theta = (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
            xs.push(left + r * (1.0 - theta.cos()));
        }
    } else {
        xs.push(left);
    }

    let inner_start = left + r;
    let inner_end = right - r;
    if inner_end > inner_start + 0.5 {
        const MID_STEPS: usize = 8;
        for i in 1..MID_STEPS {
            let frac = i as f32 / MID_STEPS as f32;
            xs.push(inner_start + (inner_end - inner_start) * frac);
        }
    }

    if r > 0.25 {
        for i in 0..=ARC_STEPS {
            let theta = (i as f32 / ARC_STEPS as f32) * std::f32::consts::FRAC_PI_2;
            xs.push(right - r + r * theta.sin());
        }
    } else {
        xs.push(right);
    }

    // Deduplicate nearly identical adjacent x values.
    let mut cols: Vec<f32> = Vec::with_capacity(xs.len());
    for x in xs {
        let x = x.clamp(left, right);
        if cols.last().map(|&p| (x - p) > 0.05).unwrap_or(true) {
            cols.push(x);
        }
    }
    if cols.len() < 2 {
        painter.rect_filled(rect, Rounding::same(r), stops[0]);
        return;
    }

    let mut mesh = Mesh::default();
    let mut top_pts: Vec<(Pos2, Color32)> = Vec::with_capacity(cols.len());
    let mut bot_pts: Vec<(Pos2, Color32)> = Vec::with_capacity(cols.len());

    for &x in &cols {
        let dx = if x < left + r {
            (left + r) - x
        } else if x > right - r {
            x - (right - r)
        } else {
            0.0
        };
        let dy = if r > 0.0 {
            (r * r - dx * dx).max(0.0).sqrt()
        } else {
            0.0
        };
        let y_top = if r > 0.0 { top + r - dy } else { top };
        let y_bot = if r > 0.0 { bottom - r + dy } else { bottom };
        let t = ((x - left) / w).clamp(0.0, 1.0);
        let col = sample_gradient(stops, t);
        top_pts.push((Pos2::new(x, y_top), col));
        bot_pts.push((Pos2::new(x, y_bot), col));
    }

    // Solid interior strip.
    let n = cols.len();
    for i in 0..n {
        mesh.colored_vertex(top_pts[i].0, top_pts[i].1);
        mesh.colored_vertex(bot_pts[i].0, bot_pts[i].1);
    }
    for i in 0..(n - 1) {
        let a = (i * 2) as u32;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        mesh.add_triangle(a, c, b);
        mesh.add_triangle(b, c, d);
    }

    // 0.75px anti-aliased feather skirt along top and bottom edges.
    let feather = 0.75_f32;
    let top_base = mesh.vertices.len() as u32;
    for i in 0..n {
        let (pt, col) = top_pts[i];
        mesh.colored_vertex(pt, col);
        mesh.colored_vertex(Pos2::new(pt.x, pt.y - feather), Color32::TRANSPARENT);
    }
    for i in 0..(n - 1) {
        let a = top_base + (i * 2) as u32;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }

    let bot_base = mesh.vertices.len() as u32;
    for i in 0..n {
        let (pt, col) = bot_pts[i];
        mesh.colored_vertex(pt, col);
        mesh.colored_vertex(Pos2::new(pt.x, pt.y + feather), Color32::TRANSPARENT);
    }
    for i in 0..(n - 1) {
        let a = bot_base + (i * 2) as u32;
        mesh.add_triangle(a, a + 2, a + 1);
        mesh.add_triangle(a + 1, a + 2, a + 3);
    }

    painter.add(Shape::mesh(mesh));
}

/// Display family: Inter SemiBold when available, otherwise a safe fallback.
fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Display".into()))
}

/// Build egui visuals for the Dark Neon1 theme (default compatibility entry point).
pub fn theme() -> egui::Visuals {
    theme_for(ThemeMode::Dark)
}

/// Build egui visuals for either Dark or Light Neon1 theme.
pub fn theme_for(mode: ThemeMode) -> egui::Visuals {
    let p = Palette::for_mode(mode);
    let mut v = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.faint_bg_color = p.surface;
    v.extreme_bg_color = p.inset;
    v.window_stroke = Stroke::new(1.0_f32, p.line);
    v.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 12.0),
        blur: 32.0,
        spread: 0.0,
        color: Color32::from_black_alpha(p.shadow_alpha),
    };
    v.popup_shadow = v.window_shadow;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.primary_text;
    v.selection.bg_fill = tint(p.secondary, if p.is_dark { 170 } else { 55 });
    v.selection.stroke = Stroke::new(1.0_f32, p.secondary_text);
    v.text_cursor.stroke = Stroke::new(1.5_f32, p.accent_text);

    v.widgets.noninteractive.bg_fill = p.surface;
    v.widgets.noninteractive.weak_bg_fill = p.surface;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.noninteractive.rounding = Rounding::same(8.0);

    v.widgets.inactive.bg_fill = p.surface_hi;
    v.widgets.inactive.weak_bg_fill = p.surface_hi;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.line);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.inactive.rounding = Rounding::same(8.0);

    v.widgets.hovered.bg_fill = if p.is_dark {
        Color32::from_rgb(0x22, 0x33, 0x64)
    } else {
        Color32::from_rgb(0xD8, 0xDE, 0xEA)
    };
    v.widgets.hovered.weak_bg_fill = v.widgets.hovered.bg_fill;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.primary_text);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.hovered.rounding = Rounding::same(8.0);

    v.widgets.active.bg_fill = p.primary;
    v.widgets.active.weak_bg_fill = p.primary;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.on_cta);
    v.widgets.active.rounding = Rounding::same(8.0);

    v.widgets.open.bg_fill = p.surface_hi;
    v.widgets.open.weak_bg_fill = p.surface_hi;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.primary_text);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.widgets.open.rounding = Rounding::same(8.0);

    v
}

fn first_existing(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

/// Load a modern system font when present, with the built-in egui fonts as fallback.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let regular = first_existing(&[
        "/usr/share/fonts/truetype/inter-zorin-os/Inter-Regular.ttf",
        "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
        "/usr/share/fonts/opentype/inter/Inter-Regular.otf",
        "C:/Windows/Fonts/segoeui.ttf",
    ]);
    let semibold = first_existing(&[
        "/usr/share/fonts/truetype/inter-zorin-os/Inter-SemiBold.ttf",
        "/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf",
        "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf",
        "C:/Windows/Fonts/seguisb.ttf",
        "C:/Windows/Fonts/segoeuib.ttf",
    ]);
    let mono = first_existing(&[
        "/usr/share/fonts/truetype/jetbrains-mono-zorin-os/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
        "C:/Windows/Fonts/consola.ttf",
    ]);

    if let Some(bytes) = regular {
        fonts
            .font_data
            .insert("od-inter".into(), egui::FontData::from_owned(bytes));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "od-inter".to_owned());
        }
    }
    if let Some(bytes) = mono {
        fonts
            .font_data
            .insert("od-mono".into(), egui::FontData::from_owned(bytes));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
            family.insert(0, "od-mono".to_owned());
        }
    }

    // A dedicated display family so headings can use SemiBold.
    let mut display_family = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some(bytes) = semibold {
        fonts.font_data.insert(
            "od-inter-semibold".into(),
            egui::FontData::from_owned(bytes),
        );
        display_family.insert(0, "od-inter-semibold".to_owned());
    }
    fonts
        .families
        .insert(FontFamily::Name("Display".into()), display_family);

    ctx.set_fonts(fonts);
}

fn configure_style(ctx: &egui::Context, mode: ThemeMode) {
    install_fonts(ctx);
    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(22.0, FontFamily::Name("Display".into())),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.0, FontFamily::Monospace),
    );
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 8.0;
    style.visuals = theme_for(mode);
    ctx.set_style(style);
}

/// Re-assert our visuals every frame so the OS theme can never override our palette.
fn apply_visuals(ctx: &egui::Context, mode: ThemeMode) {
    ctx.set_theme(match mode {
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light => egui::Theme::Light,
    });
    let mut style = (*ctx.style()).clone();
    style.visuals = theme_for(mode);
    ctx.set_style(style);
}

/// Decode the embedded brand emblem (`icons/logo-mark.png`) into an egui texture.
fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let bytes = include_bytes!("../icons/logo-mark.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let color_image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img);
    Some(ctx.load_texture("od_logo_mark", color_image, egui::TextureOptions::LINEAR))
}

// ---------------------------------------------------------------------------
// Small reusable widgets
// ---------------------------------------------------------------------------

/// Signature Neon2 gradient primary button (`primary -> accent`).
fn gradient_button(
    ui: &mut Ui,
    size: Vec2,
    label: &str,
    enabled: bool,
    p: &Palette,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let radius = 9.0_f32;

    if enabled {
        let stops = if resp.is_pointer_button_down_on() {
            [darken(p.primary, 0.14), darken(p.accent, 0.14)]
        } else if resp.hovered() {
            [brighten(p.primary, 0.14), brighten(p.accent, 0.14)]
        } else {
            p.cta_gradient()
        };

        if resp.hovered() {
            ui.painter().rect_filled(
                rect.expand(1.5),
                Rounding::same(radius + 1.5),
                tint(p.accent, if p.is_dark { 52 } else { 42 }),
            );
        }

        paint_gradient_rect(ui.painter(), rect, radius, &stops);

        // Subtle crisp highlight border on hover.
        if resp.hovered() {
            ui.painter().rect_stroke(
                rect,
                Rounding::same(radius),
                Stroke::new(1.0_f32, p.secondary_text),
            );
        }
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            display(13.0),
            p.on_cta,
        );
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        ui.painter()
            .rect_filled(rect, Rounding::same(radius), p.surface_hi);
        ui.painter().rect_stroke(
            rect,
            Rounding::same(radius),
            Stroke::new(1.0_f32, p.line),
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            display(13.0),
            p.muted,
        );
        resp
    }
}

fn button_ghost(label: &str) -> egui::Button<'static> {
    // No explicit fill/stroke: the theme supplies idle + hover feedback.
    egui::Button::new(RichText::new(label).size(12.5)).rounding(Rounding::same(8.0))
}

fn button_quiet(label: &str, p: &Palette) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).size(12.0).color(p.muted))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(7.0))
}

fn field_label(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(RichText::new(text).size(11.0).color(p.muted));
}

fn section_label(ui: &mut Ui, text: &str, p: &Palette) {
    ui.label(RichText::new(text).font(display(9.5)).color(p.muted));
}

fn pill(ui: &mut Ui, label: &str, color: Color32, is_dark: bool) {
    egui::Frame::none()
        .fill(tint(color, if is_dark { 30 } else { 26 }))
        .stroke(Stroke::new(0.75_f32, tint(color, if is_dark { 85 } else { 75 })))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label.to_uppercase())
                    .font(display(9.5))
                    .color(color),
            );
        });
}

fn status_dot(ui: &mut Ui, color: Color32, glow: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    if glow {
        ui.painter()
            .circle_filled(rect.center(), 5.5, tint(color, 55));
    }
    ui.painter().circle_filled(rect.center(), 3.6, color);
}

fn toggle_row(ui: &mut Ui, value: &mut bool, label: &str, p: &Palette) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());

    let switch = Rect::from_min_size(
        egui::pos2(rect.right() - 42.0, rect.center().y - 11.0),
        Vec2::new(42.0, 22.0),
    );
    if *value {
        paint_gradient_rect(ui.painter(), switch, 11.0, &p.cta_gradient());
    } else {
        ui.painter()
            .rect_filled(switch, Rounding::same(11.0), p.line);
    }
    let knob_x = if *value {
        switch.right() - 11.5
    } else {
        switch.left() + 11.5
    };
    let knob_col = if *value { p.on_cta } else { p.text };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, switch.center().y), 7.5, knob_col);
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        p.text,
    );

    if resp.hovered() {
        ui.painter().rect_stroke(
            switch,
            Rounding::same(11.0),
            Stroke::new(1.0_f32, p.accent_text),
        );
    }

    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    changed
}

macro_rules! number_row {
    ($ui:expr, $label:expr, $value:expr, $range:expr, $p:expr) => {{
        let mut changed = false;
        $ui.horizontal(|ui| {
            ui.label(RichText::new($label).size(12.5).color($p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed = ui
                    .add_sized([76.0, 26.0], egui::DragValue::new($value).range($range))
                    .changed();
            });
        });
        changed
    }};
}

fn progress_bar(ui: &mut Ui, frac: f32, status: Status, p: &Palette) {
    let width = ui.available_width().max(60.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 7.0), Sense::hover());
    let r = 3.5_f32;
    ui.painter().rect_filled(rect, Rounding::same(r), p.line);

    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.0 {
        let filled =
            Rect::from_min_size(rect.min, Vec2::new((width * frac).max(7.0), rect.height()));
        match status {
            Status::Downloading | Status::Probing | Status::Queued => {
                paint_gradient_rect(ui.painter(), filled, r, &p.progress_gradient());
            }
            Status::Completed => {
                let stops = if p.is_dark {
                    [Color32::from_rgb(0x00, 0xC8, 0xA8), p.accent]
                } else {
                    [p.accent, p.accent_text]
                };
                paint_gradient_rect(ui.painter(), filled, r, &stops);
            }
            _ => {
                ui.painter()
                    .rect_filled(filled, Rounding::same(r), status_color(status, p));
            }
        }
    }
}

fn brand_icon(ui: &mut Ui, logo: Option<&TextureHandle>, p: &Palette) {
    let size = Vec2::splat(36.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if let Some(tex) = logo {
        if p.is_dark {
            ui.painter()
                .circle_filled(rect.center(), 17.0, tint(p.primary, 28));
        }
        ui.painter().image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        paint_gradient_rect(ui.painter(), rect, 10.0, &p.cta_gradient());
        let c = rect.center();
        let s = Stroke::new(2.0_f32, p.on_cta);
        ui.painter()
            .line_segment([egui::pos2(c.x, c.y - 6.0), egui::pos2(c.x, c.y + 3.0)], s);
        ui.painter().line_segment(
            [egui::pos2(c.x - 4.5, c.y - 1.5), egui::pos2(c.x, c.y + 3.0)],
            s,
        );
        ui.painter().line_segment(
            [egui::pos2(c.x + 4.5, c.y - 1.5), egui::pos2(c.x, c.y + 3.0)],
            s,
        );
    }
}

fn empty_icon(ui: &mut Ui, logo: Option<&TextureHandle>, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(88.0), Sense::hover());
    let c = rect.center();
    let painter = ui.painter();

    // Subtle concentric neon halo behind the brand emblem.
    painter.circle_filled(c, 42.0, tint(p.primary, if p.is_dark { 22 } else { 16 }));
    painter.circle_stroke(
        c,
        42.0,
        Stroke::new(1.0_f32, tint(p.secondary, if p.is_dark { 70 } else { 55 })),
    );

    if let Some(tex) = logo {
        let img_rect = Rect::from_center_size(c, Vec2::splat(62.0));
        painter.image(
            tex.id(),
            img_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let s = Stroke::new(2.0_f32, p.accent_text);
        painter.line_segment([egui::pos2(c.x, c.y - 13.0), egui::pos2(c.x, c.y + 7.0)], s);
        painter.line_segment(
            [egui::pos2(c.x - 6.0, c.y + 1.0), egui::pos2(c.x, c.y + 7.0)],
            s,
        );
        painter.line_segment(
            [egui::pos2(c.x + 6.0, c.y + 1.0), egui::pos2(c.x, c.y + 7.0)],
            s,
        );
        painter.line_segment(
            [
                egui::pos2(c.x - 11.0, c.y + 14.0),
                egui::pos2(c.x + 11.0, c.y + 14.0),
            ],
            s,
        );
    }
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct AddPopup {
    url: String,
    filename: String,
    dest_dir: String,
    connections: usize,
    sha256: String,
    referrer: Option<String>,
    cookies: Option<String>,
    headers: Vec<(String, String)>,
    format: MediaFormat,
    source: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FolderTarget {
    Popup,
    Settings,
}

#[derive(Clone)]
struct FolderBrowser {
    current: PathBuf,
    target: FolderTarget,
}

enum NativeFolderOutcome {
    Selected(PathBuf),
    Canceled,
    Fallback(PathBuf),
}

/// Open the operating system's native folder picker dialog asynchronously:
/// - Windows: Win32 COM `IFileOpenDialog` (`FOS_PICKFOLDERS`) via `rfd`
/// - Linux: XDG Desktop Portal (`org.freedesktop.portal.FileChooser`) via `rfd`
///   (with `zenity`, `kdialog`, and built-in modal fallbacks if no portal is running).
async fn pick_folder_native(start: PathBuf) -> NativeFolderOutcome {
    let started = Instant::now();
    let mut dlg = rfd::AsyncFileDialog::new().set_title("Choose download folder");
    if start.is_dir() {
        dlg = dlg.set_directory(&start);
    }
    if let Some(handle) = dlg.pick_folder().await {
        return NativeFolderOutcome::Selected(handle.path().to_path_buf());
    }

    #[cfg(target_os = "linux")]
    {
        // If `rfd` returned `None` almost immediately (< 80ms), `xdg-desktop-portal`
        // (and rfd's internal zenity fallback) are unavailable; try `kdialog` then
        // fall back to the built-in folder picker modal.
        if started.elapsed() < Duration::from_millis(80) {
            let start_bg = start.clone();
            if let Ok(Some(outcome)) =
                tokio::task::spawn_blocking(move || try_linux_cli_folder_picker(&start_bg)).await
            {
                return outcome;
            }
            return NativeFolderOutcome::Fallback(start);
        }
    }

    let _ = started;
    NativeFolderOutcome::Canceled
}

#[cfg(target_os = "linux")]
fn try_linux_cli_folder_picker(start: &std::path::Path) -> Option<NativeFolderOutcome> {
    let mut start_arg = start.to_string_lossy().to_string();
    if !start_arg.ends_with('/') {
        start_arg.push('/');
    }

    // Try `zenity` (GNOME/GTK desktops)
    if let Ok(out) = std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--directory",
            "--title=Choose download folder",
            &format!("--filename={start_arg}"),
        ])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(NativeFolderOutcome::Selected(PathBuf::from(s)));
            }
        }
        return Some(NativeFolderOutcome::Canceled);
    }

    // Try `kdialog` (KDE Plasma desktops)
    if let Ok(out) = std::process::Command::new("kdialog")
        .args([
            "--getexistingdirectory",
            &start.to_string_lossy(),
            "--title",
            "Choose download folder",
        ])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(NativeFolderOutcome::Selected(PathBuf::from(s)));
            }
        }
        return Some(NativeFolderOutcome::Canceled);
    }

    None
}

struct SubDir {
    name: String,
    path: PathBuf,
}

fn list_subdirs(dir: &std::path::Path) -> Vec<SubDir> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.starts_with('.') {
                    out.push(SubDir { name, path: p });
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Mounted drives / external volumes + common roots for picking external destinations.
fn list_mounts() -> Vec<SubDir> {
    let mut out = Vec::new();
    #[cfg(not(windows))]
    out.push(SubDir {
        name: "/ (root)".into(),
        path: PathBuf::from("/"),
    });
    if let Some(h) = dirs::home_dir() {
        out.push(SubDir {
            name: "Home".into(),
            path: h,
        });
    }
    if let Some(d) = dirs::download_dir() {
        out.push(SubDir {
            name: "Downloads".into(),
            path: d,
        });
    }
    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            let path = PathBuf::from(&root);
            if path.is_dir() {
                out.push(SubDir { name: root, path });
            }
        }
    }
    #[cfg(not(windows))]
    {
        for base in ["/mnt", "/media", "/run/media"] {
            let b = PathBuf::from(base);
            if b.is_dir() {
                out.push(SubDir {
                    name: base.into(),
                    path: b.clone(),
                });
            }
            for s in list_subdirs(&b) {
                out.push(s);
            }
        }
        if let Some(user) = std::env::var_os("USER") {
            let p = PathBuf::from("/run/media").join(user);
            for s in list_subdirs(&p) {
                out.push(s);
            }
        }
    }
    out
}

pub const EXT_URL_CHROME: &str =
    "https://chromewebstore.google.com/detail/imfaaiamkklfolellkekddjegnkclplf?utm_source=item-share-cb";
pub const EXT_URL_EDGE: &str =
    "https://microsoftedge.microsoft.com/addons/detail/opendownloader/nonoiichdokmpnjgkjcnlgmnkmgklnol";
pub const EXT_URL_FIREFOX: &str =
    "https://addons.mozilla.org/en-US/firefox/addon/opendownloader_by_openslops/";

pub struct App {
    engine: Engine,
    logo: Option<TextureHandle>,
    theme_mode: ThemeMode,
    new_url: String,
    extra_connections: usize,
    download_dir_edit: String,
    connections: usize,
    max_concurrent: usize,
    retry_max_attempts: u32,
    retry_base_ms: u64,
    retry_max_ms: u64,
    auto_start: bool,
    run_background: bool,
    samples: HashMap<u64, (Instant, u64)>,
    speeds: HashMap<u64, f64>,
    show_settings: bool,
    add_popup: Option<AddPopup>,
    pending: Vec<AddOptions>,
    folder_browser: Option<FolderBrowser>,
    folder_picker_pending: Arc<Mutex<Option<(FolderTarget, NativeFolderOutcome)>>>,
    folder_picker_busy: Arc<AtomicBool>,
    quitting: bool,
    tray_available: bool,
    background_notified: bool,
    /// Hide once the first frame has been presented (autostart `--hidden`).
    start_hidden: bool,
    frames: u64,
    media_install_msg: Arc<Mutex<Option<String>>>,
    cookie_source: CookieSource,
    show_cookies_modal: bool,
    cookies_draft: String,
    cookies_feedback: Option<(bool, String)>,
    update_state: Arc<Mutex<crate::updater::UpdateState>>,
    auto_restart_triggered: bool,
    ignored_site_input: String,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: Engine,
        tray_available: bool,
        start_hidden: bool,
    ) -> App {
        let s = engine.settings();
        configure_style(&cc.egui_ctx, s.theme);
        let logo = load_logo_texture(&cc.egui_ctx);
        crate::tray::set_ui_context(cc.egui_ctx.clone());
        crate::tray::set_window_handle(cc);
        App {
            engine,
            logo,
            theme_mode: s.theme,
            new_url: String::new(),
            extra_connections: s.connections,
            download_dir_edit: s.download_dir.to_string_lossy().to_string(),
            connections: s.connections,
            max_concurrent: s.max_concurrent,
            retry_max_attempts: s.retry_max_attempts,
            retry_base_ms: s.retry_base_ms,
            retry_max_ms: s.retry_max_ms,
            auto_start: s.auto_start,
            run_background: s.run_background,
            samples: HashMap::new(),
            speeds: HashMap::new(),
            show_settings: false,
            add_popup: None,
            pending: Vec::new(),
            folder_browser: None,
            folder_picker_pending: Arc::new(Mutex::new(None)),
            folder_picker_busy: Arc::new(AtomicBool::new(false)),
            quitting: false,
            tray_available,
            background_notified: false,
            start_hidden: start_hidden && tray_available,
            frames: 0,
            media_install_msg: Arc::new(Mutex::new(None)),
            cookie_source: s.cookie_source,
            show_cookies_modal: false,
            cookies_draft: String::new(),
            cookies_feedback: None,
            update_state: Arc::new(Mutex::new(crate::updater::UpdateState::Idle)),
            auto_restart_triggered: false,
            ignored_site_input: String::new(),
        }
    }

    fn restart_app(&mut self, ctx: &egui::Context, override_exe: Option<&std::path::Path>) {
        match crate::updater::spawn_restart_self(override_exe) {
            Ok(()) => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(err) => {
                *self.update_state.lock().unwrap() = crate::updater::UpdateState::Error(err);
            }
        }
    }

    fn set_theme_mode(&mut self, mode: ThemeMode) {
        if self.theme_mode != mode {
            self.theme_mode = mode;
            self.engine.set_theme(mode);
        }
    }

    fn default_dest(&self) -> String {
        self.engine
            .settings()
            .download_dir
            .to_string_lossy()
            .to_string()
    }

    fn open_popup(&mut self, url: String, source: &'static str) {
        self.open_popup_opts(
            AddOptions {
                url,
                ..Default::default()
            },
            source,
        );
    }

    fn open_popup_opts(&mut self, o: AddOptions, source: &'static str) {
        let connections = o.connections.unwrap_or(self.extra_connections);
        let dest_dir = o
            .dest_dir
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| self.default_dest());
        let format = o.format.unwrap_or_else(|| {
            if crate::torrent::is_torrent_source(&o.url) {
                MediaFormat::Torrent
            } else if crate::media::looks_like_media_url(&o.url) {
                MediaFormat::VideoBest
            } else {
                MediaFormat::Direct
            }
        });
        self.add_popup = Some(AddPopup {
            url: o.url,
            filename: o.filename.unwrap_or_default(),
            dest_dir,
            connections,
            sha256: o.sha256.unwrap_or_default(),
            referrer: o.referrer,
            cookies: o.cookies,
            headers: o.headers,
            format,
            source,
        });
    }

    fn start_popup_download(&self, p: &AddPopup) {
        let url = p.url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let forced = p.filename.trim();
        self.engine.add(AddOptions {
            url,
            filename: if forced.is_empty() {
                None
            } else {
                Some(forced.to_string())
            },
            dest_dir: Some(PathBuf::from(p.dest_dir.trim())),
            connections: Some(p.connections),
            referrer: p.referrer.clone(),
            cookies: p.cookies.clone(),
            headers: p.headers.clone(),
            sha256: {
                let s = p.sha256.trim();
                if s.is_empty() {
                    None
                } else {
                    Some(s.to_string())
                }
            },
            format: Some(p.format),
        });
    }

    fn open_folder_browser(&mut self, start: &str, target: FolderTarget) {
        if self
            .folder_picker_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        let p = PathBuf::from(start.trim());
        let current = if p.is_dir() {
            p
        } else {
            dirs::download_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(|| PathBuf::from("/"))
        };
        let pending = self.folder_picker_pending.clone();
        let busy = self.folder_picker_busy.clone();
        self.engine.runtime_handle().spawn(async move {
            let outcome = pick_folder_native(current).await;
            *pending.lock().unwrap() = Some((target, outcome));
            busy.store(false, Ordering::SeqCst);
            crate::tray::wake_ui();
        });
    }

    fn apply_folder_selection(&mut self, target: FolderTarget, chosen: PathBuf) {
        let path_str = chosen.to_string_lossy().to_string();
        match target {
            FolderTarget::Popup => {
                if let Some(pop) = &mut self.add_popup {
                    pop.dest_dir = path_str;
                }
            }
            FolderTarget::Settings => {
                self.download_dir_edit = path_str;
                self.engine.set_download_dir(chosen);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Add-download modal
    // -----------------------------------------------------------------------
    fn render_popup(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.add_popup.is_none() {
            return;
        }
        let mut pop = self.add_popup.take().unwrap();
        let mut start = false;
        let mut close = false;
        let mut browse = false;

        egui::Window::new("add_download")
            .id(egui::Id::new("od_add_download"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([420.0, 0.0])
            .frame(
                egui::Frame::none()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.line_hi))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(Margin::same(20.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 14.0),
                        blur: 40.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(p.shadow_alpha),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(380.0);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        gradient_label(ui, "New download", display(18.0), &p.heading_gradient());
                        ui.label(
                            RichText::new(format!("From {}", pop.source))
                                .size(11.0)
                                .color(p.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(20.0).color(p.muted))
                                    .frame(false)
                                    .min_size(Vec2::splat(26.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(14.0);

                field_label(ui, "LINK", p);
                ui.add_space(2.0);
                let url_resp = ui.add(
                    egui::TextEdit::singleline(&mut pop.url)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10.0, 8.0))
                        .hint_text("https://…"),
                );
                if url_resp.changed() && pop.format == MediaFormat::Direct {
                    if crate::torrent::is_torrent_source(&pop.url) {
                        pop.format = MediaFormat::Torrent;
                    } else if crate::media::looks_like_media_url(&pop.url) {
                        pop.format = MediaFormat::VideoBest;
                    }
                }
                ui.add_space(10.0);

                field_label(ui, "FORMAT", p);
                ui.add_space(2.0);
                egui::ComboBox::from_id_salt("od_popup_format")
                    .width(ui.available_width())
                    .selected_text(pop.format.label())
                    .show_ui(ui, |ui| {
                        for fmt in MediaFormat::ALL {
                            ui.selectable_value(&mut pop.format, fmt, fmt.label());
                        }
                    });
                if pop.format.is_torrent() {
                    ui.label(
                        RichText::new("Uses built-in BitTorrent engine (DHT + trackers) for magnet: links & .torrent files.")
                            .size(10.5)
                            .color(p.accent_text),
                    );
                } else if pop.format.is_media() {
                    let hint = match self.cookie_source {
                        CookieSource::None => {
                            "Uses yt-dlp (+ ffmpeg when installed) for video/audio extraction."
                                .to_string()
                        }
                        src => format!("Uses yt-dlp with cookies: {}", src.label()),
                    };
                    ui.label(
                        RichText::new(hint)
                            .size(10.5)
                            .color(if self.cookie_source == CookieSource::None {
                                p.muted
                            } else {
                                p.accent_text
                            }),
                    );
                }
                ui.add_space(10.0);

                field_label(ui, "FILE NAME (OPTIONAL)", p);
                ui.add_space(2.0);
                ui.add(
                    egui::TextEdit::singleline(&mut pop.filename)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10.0, 8.0))
                        .hint_text(if pop.format.is_media() {
                            "Auto (uses video title; extension added automatically)"
                        } else {
                            "Auto (uses name from server)"
                        }),
                );
                ui.add_space(10.0);

                field_label(ui, "SAVE TO", p);
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let browse_w = 82.0;
                    let input_w = (ui.available_width() - browse_w - 8.0).max(120.0);
                    ui.add_sized(
                        [input_w, 34.0],
                        egui::TextEdit::singleline(&mut pop.dest_dir)
                            .margin(Margin::symmetric(10.0, 8.0))
                            .font(TextStyle::Monospace),
                    );
                    let picker_busy = self.folder_picker_busy.load(Ordering::Relaxed);
                    let browse_lbl = if picker_busy { "Opening…" } else { "Browse" };
                    if ui
                        .add_enabled(
                            !picker_busy,
                            button_ghost(browse_lbl).min_size(Vec2::new(browse_w, 34.0)),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        browse = true;
                    }
                });
                ui.add_space(4.0);
                egui::CollapsingHeader::new(
                    RichText::new("Advanced options").size(12.0).color(p.muted),
                )
                .default_open(false)
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Connections").size(12.5).color(p.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(egui::DragValue::new(&mut pop.connections).range(1..=64));
                        });
                    });
                    ui.add_space(6.0);
                    field_label(ui, "SHA-256 CHECKSUM (OPTIONAL)", p);
                    ui.add_space(2.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut pop.sha256)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10.0, 8.0))
                            .font(TextStyle::Monospace)
                            .hint_text("hex digest"),
                    );
                });

                ui.add_space(14.0);
                let width = ui.available_width();
                let ignored_rule = self.engine.match_ignored_url(&pop.url);
                if let Some(ref rule) = ignored_rule {
                    egui::Frame::none()
                        .fill(tint(p.warn, if p.is_dark { 28 } else { 22 }))
                        .stroke(Stroke::new(1.0_f32, tint(p.warn, 120)))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Ignored site ({rule})"))
                                        .size(11.5)
                                        .color(p.warn),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_sized([74.0, 24.0], button_ghost("Unignore"))
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.engine.remove_ignored_site(rule);
                                    }
                                });
                            });
                        });
                    ui.add_space(8.0);
                }

                let can_start = !pop.url.trim().is_empty() && ignored_rule.is_none();
                if gradient_button(
                    ui,
                    Vec2::new(width, 38.0),
                    "Start download",
                    can_start,
                    p,
                )
                .clicked()
                {
                    start = true;
                }
                ui.add_space(6.0);
                if ui
                    .add_sized([width, 32.0], button_ghost("Cancel"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    close = true;
                }
            });

        if browse {
            let start_dir = pop.dest_dir.clone();
            self.open_folder_browser(&start_dir, FolderTarget::Popup);
        }
        if start {
            self.start_popup_download(&pop);
        } else if !close {
            self.add_popup = Some(pop);
        }
    }

    // -----------------------------------------------------------------------
    // Folder picker
    // -----------------------------------------------------------------------
    fn render_folder_browser(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.folder_browser.is_none() {
            return;
        }
        let mut fb = self.folder_browser.take().unwrap();
        let mut choose = false;
        let mut close = false;

        egui::Window::new("choose_folder")
            .id(egui::Id::new("od_choose_folder"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([480.0, 0.0])
            .frame(
                egui::Frame::none()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.line_hi))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(Margin::same(20.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 14.0),
                        blur: 40.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(p.shadow_alpha),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);

                ui.horizontal(|ui| {
                    gradient_label(ui, "Choose a folder", display(18.0), &p.heading_gradient());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(20.0).color(p.muted))
                                    .frame(false)
                                    .min_size(Vec2::splat(26.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(10.0);

                egui::Frame::none()
                    .fill(p.inset)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(fb.current.to_string_lossy().to_string())
                                    .font(FontId::monospace(12.0))
                                    .color(p.accent_text),
                            )
                            .truncate(),
                        );
                    });
                ui.add_space(8.0);

                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_sized([64.0, 28.0], button_ghost("Up"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        if let Some(parent) = fb.current.parent() {
                            fb.current = parent.to_path_buf();
                        }
                    }
                    if ui
                        .add_sized([64.0, 28.0], button_ghost("Home"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        if let Some(h) = dirs::home_dir() {
                            fb.current = h;
                        }
                    }
                    if ui
                        .add_sized([86.0, 28.0], button_ghost("Downloads"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        if let Some(d) = dirs::download_dir() {
                            fb.current = d;
                        }
                    }
                    #[cfg(not(windows))]
                    if ui
                        .add_sized([64.0, 28.0], button_ghost("Root /"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        fb.current = PathBuf::from("/");
                    }
                });
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        section_label(ui, "DRIVES & MOUNTS", p);
                        for m in list_mounts() {
                            if ui
                                .selectable_label(
                                    m.path == fb.current,
                                    RichText::new(&m.name).size(12.5),
                                )
                                .clicked()
                            {
                                fb.current = m.path;
                            }
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(6.0);
                        section_label(ui, "FOLDERS", p);
                        let subs = list_subdirs(&fb.current);
                        if subs.is_empty() {
                            ui.label(
                                RichText::new("No subfolders here")
                                    .size(11.5)
                                    .color(p.muted),
                            );
                        }
                        for sub in subs {
                            if ui
                                .selectable_label(false, RichText::new(&sub.name).size(12.5))
                                .clicked()
                            {
                                fb.current = sub.path;
                            }
                        }
                    });

                ui.add_space(10.0);
                let width = ui.available_width();
                if gradient_button(ui, Vec2::new(width, 38.0), "Select this folder", true, p)
                    .clicked()
                {
                    choose = true;
                }
                ui.add_space(6.0);
                if ui
                    .add_sized([width, 32.0], button_ghost("Cancel"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    close = true;
                }
            });

        if choose {
            match fb.target {
                FolderTarget::Popup => {
                    if let Some(pop) = &mut self.add_popup {
                        pop.dest_dir = fb.current.to_string_lossy().to_string();
                    }
                }
                FolderTarget::Settings => {
                    self.download_dir_edit = fb.current.to_string_lossy().to_string();
                    self.engine.set_download_dir(fb.current.clone());
                }
            }
        } else if !close {
            self.folder_browser = Some(fb);
        }
    }

    // -----------------------------------------------------------------------
    // Site cookies.txt paste modal
    // -----------------------------------------------------------------------
    fn render_cookies_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_cookies_modal {
            return;
        }
        let mut close = false;

        egui::Window::new("site_cookies")
            .id(egui::Id::new("od_site_cookies"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([520.0, 0.0])
            .frame(
                egui::Frame::none()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.line_hi))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(Margin::same(20.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 14.0),
                        blur: 40.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(p.shadow_alpha),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_width(480.0);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        gradient_label(ui, "Site cookies (cookies.txt)", display(18.0), &p.heading_gradient());
                        ui.label(
                            RichText::new(
                                "Paste Netscape cookies.txt (e.g. from \"Get cookies.txt LOCALLY\") for YouTube, TikTok, Instagram, or X.",
                            )
                            .size(11.0)
                            .color(p.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(20.0).color(p.muted))
                                    .frame(false)
                                    .min_size(Vec2::splat(26.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(10.0);

                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.cookies_draft)
                                .desired_width(f32::INFINITY)
                                .desired_rows(10)
                                .font(TextStyle::Monospace)
                                .hint_text("# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t..."),
                        );
                    });

                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Stored locally at {} (never uploaded anywhere).",
                        self.engine.cookies_txt_path().display()
                    ))
                    .size(10.5)
                    .color(p.muted),
                );

                if let Some((ok, ref msg)) = self.cookies_feedback {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(msg)
                            .size(11.5)
                            .color(if ok { p.success } else { p.danger }),
                    );
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let save_w = 170.0;
                    if gradient_button(ui, Vec2::new(save_w, 36.0), "Save cookies", true, p)
                        .clicked()
                    {
                        match self.engine.save_cookies_txt(&self.cookies_draft) {
                            Ok(0) => {
                                self.engine.clear_cookies_txt();
                                self.cookie_source = self.engine.settings().cookie_source;
                                self.cookies_feedback = Some((true, "Cleared saved cookies.".into()));
                            }
                            Ok(n) => {
                                self.cookie_source = CookieSource::CookiesTxt;
                                self.cookies_feedback = Some((
                                    true,
                                    format!("Saved {n} cookie entries and enabled Pasted cookies.txt."),
                                ));
                            }
                            Err(e) => {
                                self.cookies_feedback = Some((false, e));
                            }
                        }
                    }

                    if ui
                        .add_sized([92.0, 36.0], button_ghost("Clear"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.cookies_draft.clear();
                        self.engine.clear_cookies_txt();
                        self.cookie_source = self.engine.settings().cookie_source;
                        self.cookies_feedback = Some((true, "Saved cookies cleared.".into()));
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_sized([86.0, 36.0], button_ghost("Close"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            });

        if close {
            self.show_cookies_modal = false;
        }
    }

    // -----------------------------------------------------------------------
    // Settings drawer
    // -----------------------------------------------------------------------
    fn render_settings(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_settings {
            return;
        }
        let mut close = false;
        let mut browse = false;
        let mut requested_theme: Option<ThemeMode> = None;

        egui::SidePanel::right("od_settings")
            .resizable(false)
            .exact_width(334.0)
            .frame(
                egui::Frame::none()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .inner_margin(Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    gradient_label(ui, "Settings", display(17.5), &p.heading_gradient());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(20.0).color(p.muted))
                                    .frame(false)
                                    .min_size(Vec2::splat(26.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;

                        section_label(ui, "APPEARANCE", p);
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let half = ((ui.available_width() - 8.0) * 0.5).max(80.0);
                            let dark_active = self.theme_mode == ThemeMode::Dark;
                            let light_active = self.theme_mode == ThemeMode::Light;

                            let dark_clicked = if dark_active {
                                gradient_button(ui, Vec2::new(half, 32.0), "Night", true, p)
                                    .clicked()
                            } else {
                                ui.add_sized([half, 32.0], button_ghost("Night"))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            };
                            if dark_clicked {
                                requested_theme = Some(ThemeMode::Dark);
                            }

                            let light_clicked = if light_active {
                                gradient_button(ui, Vec2::new(half, 32.0), "Light", true, p)
                                    .clicked()
                            } else {
                                ui.add_sized([half, 32.0], button_ghost("Light"))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            };
                            if light_clicked {
                                requested_theme = Some(ThemeMode::Light);
                            }
                        });

                        ui.add_space(12.0);
                        section_label(ui, "DOWNLOADS", p);
                        ui.add_space(2.0);
                        field_label(ui, "Save location", p);
                        ui.horizontal(|ui| {
                            let browse_w = 76.0;
                            let input_w = (ui.available_width() - browse_w - 14.0).max(100.0);
                            ui.add_sized(
                                [input_w, 32.0],
                                egui::TextEdit::singleline(&mut self.download_dir_edit)
                                    .margin(Margin::symmetric(9.0, 7.0))
                                    .font(TextStyle::Monospace),
                            );
                            let picker_busy = self.folder_picker_busy.load(Ordering::Relaxed);
                            let browse_lbl = if picker_busy { "Opening…" } else { "Browse" };
                            if ui
                                .add_enabled(
                                    !picker_busy,
                                    button_ghost(browse_lbl).min_size(Vec2::new(browse_w, 32.0)),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                browse = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized([76.0, 28.0], button_ghost("Apply"))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.engine
                                    .set_download_dir(PathBuf::from(self.download_dir_edit.trim()));
                            }
                            if ui
                                .add_sized([76.0, 28.0], button_ghost("Open"))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                open_path(self.download_dir_edit.trim());
                            }
                        });

                        ui.add_space(6.0);
                        if number_row!(
                            ui,
                            "Connections per file",
                            &mut self.connections,
                            1..=64,
                            p
                        ) {
                            self.engine.set_connections(self.connections);
                        }
                        if number_row!(
                            ui,
                            "Simultaneous downloads",
                            &mut self.max_concurrent,
                            1..=32,
                            p
                        ) {
                            self.engine.set_max_concurrent(self.max_concurrent);
                        }

                        ui.add_space(14.0);
                        section_label(ui, "RETRIES", p);
                        ui.add_space(2.0);
                        number_row!(
                            ui,
                            "Max attempts (0 = forever)",
                            &mut self.retry_max_attempts,
                            0..=100,
                            p
                        );
                        number_row!(
                            ui,
                            "Base delay (ms)",
                            &mut self.retry_base_ms,
                            50..=60_000,
                            p
                        );
                        number_row!(
                            ui,
                            "Max delay (ms)",
                            &mut self.retry_max_ms,
                            50..=300_000,
                            p
                        );
                        ui.add_space(4.0);
                        if ui
                            .add_sized(
                                [ui.available_width(), 30.0],
                                button_ghost("Apply retry policy"),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.engine.set_retry(
                                self.retry_max_attempts,
                                self.retry_base_ms,
                                self.retry_max_ms,
                            );
                        }

                        ui.add_space(14.0);
                        section_label(ui, "SYSTEM", p);
                        ui.add_space(2.0);
                        if toggle_row(ui, &mut self.auto_start, "Start on login", p) {
                            self.engine.set_auto_start(self.auto_start);
                        }
                        ui.label(
                            RichText::new(if self.tray_available {
                                "Launch OpenDownloader when you sign in, minimized to the tray."
                            } else {
                                "Launch OpenDownloader when you sign in."
                            })
                            .size(10.5)
                            .color(p.muted),
                        );
                        ui.add_space(4.0);
                        if toggle_row(
                            ui,
                            &mut self.run_background,
                            "Keep running in background",
                            p,
                        ) {
                            self.engine.set_run_background(self.run_background);
                        }
                        ui.label(
                            RichText::new(if self.tray_available {
                                "Closing the window keeps downloads and browser handoff alive in the tray."
                            } else {
                                "System tray not detected — closing the window quits the app."
                            })
                            .size(10.5)
                            .color(if self.tray_available { p.muted } else { p.warn }),
                        );

                        ui.add_space(14.0);
                        section_label(ui, "MEDIA ENGINE (VIDEO / AUDIO)", p);
                        ui.add_space(2.0);
                        let tools = crate::media::tools_status();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("yt-dlp").size(12.5).color(p.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if tools.ytdlp.is_some() {
                                    pill(ui, "READY", p.success, p.is_dark);
                                } else {
                                    pill(ui, "NOT INSTALLED", p.warn, p.is_dark);
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("ffmpeg").size(12.5).color(p.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if tools.ffmpeg.is_some() {
                                    pill(ui, "READY", p.success, p.is_dark);
                                } else {
                                    pill(ui, "OPTIONAL", p.muted, p.is_dark);
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("JS runtime").size(12.5).color(p.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let Some((kind, _)) = tools.js_runtime {
                                    pill(ui, kind, p.success, p.is_dark);
                                } else {
                                    pill(ui, "NOT FOUND", p.warn, p.is_dark);
                                }
                            });
                        });
                        if tools.ffmpeg.is_none() {
                            ui.label(
                                RichText::new(if cfg!(windows) {
                                    "Install ffmpeg (winget install Gyan.FFmpeg) for MP3 conversion & 1080p/4K merging."
                                } else {
                                    "Install ffmpeg (sudo apt install ffmpeg) for MP3 conversion & 1080p/4K merging."
                                })
                                .size(10.5)
                                .color(p.muted),
                            );
                        }
                        let btn_label = if tools.ytdlp.is_some() {
                            "Update yt-dlp"
                        } else {
                            "Install yt-dlp"
                        };
                        if ui
                            .add_sized([ui.available_width(), 30.0], button_ghost(btn_label))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.engine.spawn_install_ytdlp(self.media_install_msg.clone());
                        }
                        if let Some(msg) = self.media_install_msg.lock().unwrap().clone() {
                            ui.label(RichText::new(msg).size(10.5).color(p.accent_text));
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            field_label(ui, "Site cookies (YouTube / TikTok / X)", p);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if self.cookie_source == CookieSource::CookiesTxt {
                                    if self.engine.has_cookies_txt() {
                                        pill(ui, "SAVED", p.success, p.is_dark);
                                    } else {
                                        pill(ui, "EMPTY", p.warn, p.is_dark);
                                    }
                                }
                            });
                        });
                        let prev_cookie_src = self.cookie_source;
                        egui::ComboBox::from_id_salt("od_cookie_source")
                            .width(ui.available_width())
                            .selected_text(self.cookie_source.label())
                            .show_ui(ui, |ui| {
                                for src in CookieSource::ALL {
                                    ui.selectable_value(&mut self.cookie_source, src, src.label());
                                }
                            });
                        if self.cookie_source != prev_cookie_src {
                            self.engine.set_cookie_source(self.cookie_source);
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 30.0],
                                button_ghost(if self.engine.has_cookies_txt() {
                                    "Edit / Paste cookies.txt"
                                } else {
                                    "Paste cookies.txt"
                                }),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.cookies_draft = self.engine.load_cookies_txt();
                            self.cookies_feedback = None;
                            self.show_cookies_modal = true;
                        }
                        if self.cookie_source.browser_arg().is_some() {
                            ui.label(
                                RichText::new(if cfg!(windows) {
                                    "If Chrome/Edge blocks access while open on Windows, use Pasted cookies.txt instead."
                                } else {
                                    "Reads session cookies directly from the selected browser profile."
                                })
                                .size(10.5)
                                .color(p.muted),
                            );
                        }

                        ui.add_space(14.0);
                        section_label(ui, "BROWSER EXTENSION", p);
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(
                                "Install the OpenDownloader extension for your browser to intercept downloads and capture web media.",
                            )
                            .size(10.5)
                            .color(p.muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let third = ((ui.available_width() - 16.0) / 3.0).max(70.0);
                            if ui
                                .add_sized([third, 30.0], button_ghost("Chrome"))
                                .on_hover_text("Install from Chrome Web Store")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                open_path(EXT_URL_CHROME);
                            }
                            if ui
                                .add_sized([third, 30.0], button_ghost("Edge"))
                                .on_hover_text("Install from Microsoft Edge Add-ons")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                open_path(EXT_URL_EDGE);
                            }
                            if ui
                                .add_sized([third, 30.0], button_ghost("Firefox"))
                                .on_hover_text("Install from Firefox Add-ons (AMO)")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                open_path(EXT_URL_FIREFOX);
                            }
                        });

                        ui.add_space(14.0);
                        section_label(ui, "IGNORED SITES", p);
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(
                                "Skip downloads and browser interception for these domains (synced with the extension).",
                            )
                            .size(10.5)
                            .color(p.muted),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let add_w = 58.0;
                            let input_w = (ui.available_width() - add_w - 8.0).max(100.0);
                            let resp = ui.add_sized(
                                [input_w, 30.0],
                                egui::TextEdit::singleline(&mut self.ignored_site_input)
                                    .margin(Margin::symmetric(8.0, 6.0))
                                    .hint_text("e.g. netflix.com"),
                            );
                            let enter = resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (ui
                                .add_sized([add_w, 30.0], button_ghost("Add"))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                                || enter)
                                && !self.ignored_site_input.trim().is_empty()
                            {
                                if self.engine.add_ignored_site(&self.ignored_site_input).is_some() {
                                    self.ignored_site_input.clear();
                                }
                            }
                        });
                        let ignored_list = self.engine.ignored_sites();
                        if ignored_list.is_empty() {
                            ui.label(
                                RichText::new("No ignored sites configured.")
                                    .size(10.5)
                                    .color(p.muted),
                            );
                        } else {
                            let mut to_remove: Option<String> = None;
                            for domain in &ignored_list {
                                egui::Frame::none()
                                    .fill(p.inset)
                                    .stroke(Stroke::new(1.0_f32, p.line))
                                    .rounding(Rounding::same(7.0))
                                    .inner_margin(Margin::symmetric(9.0, 4.0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(domain)
                                                    .font(FontId::monospace(11.5))
                                                    .color(p.text),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new("×")
                                                                    .size(15.0)
                                                                    .color(p.muted),
                                                            )
                                                            .frame(false)
                                                            .min_size(Vec2::splat(20.0)),
                                                        )
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .clicked()
                                                    {
                                                        to_remove = Some(domain.clone());
                                                    }
                                                },
                                            );
                                        });
                                    });
                            }
                            if let Some(d) = to_remove {
                                self.engine.remove_ignored_site(&d);
                            }
                        }

                        ui.add_space(14.0);
                        section_label(ui, "UPDATES", p);
                        ui.add_space(2.0);
                        let upd_snapshot = self.update_state.lock().unwrap().clone();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Version v{}", env!("CARGO_PKG_VERSION")))
                                    .size(12.5)
                                    .color(p.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                match &upd_snapshot {
                                    crate::updater::UpdateState::Idle => {}
                                    crate::updater::UpdateState::Checking => {
                                        pill(ui, "CHECKING", p.primary_text, p.is_dark);
                                    }
                                    crate::updater::UpdateState::UpToDate => {
                                        pill(ui, "UP TO DATE", p.success, p.is_dark);
                                    }
                                    crate::updater::UpdateState::Available(info) => {
                                        pill(
                                            ui,
                                            &format!("v{}", info.latest_version),
                                            p.accent_text,
                                            p.is_dark,
                                        );
                                    }
                                    crate::updater::UpdateState::Downloading { .. } => {
                                        pill(ui, "UPDATING", p.primary_text, p.is_dark);
                                    }
                                    crate::updater::UpdateState::ReadyToRestart { .. } => {
                                        pill(ui, "RESTARTING", p.success, p.is_dark);
                                    }
                                    crate::updater::UpdateState::InstallerLaunched(_) => {
                                        pill(ui, "INSTALLER", p.success, p.is_dark);
                                    }
                                    crate::updater::UpdateState::OpenedBrowser(_) => {
                                        pill(ui, "OPENED", p.primary_text, p.is_dark);
                                    }
                                    crate::updater::UpdateState::Error(_) => {
                                        pill(ui, "ERROR", p.danger, p.is_dark);
                                    }
                                }
                            });
                        });

                        let busy = matches!(
                            upd_snapshot,
                            crate::updater::UpdateState::Checking
                                | crate::updater::UpdateState::Downloading { .. }
                        );
                        if !busy {
                            if ui
                                .add_sized(
                                    [ui.available_width(), 30.0],
                                    button_ghost("Check for updates"),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.auto_restart_triggered = false;
                                self.engine.spawn_check_update(self.update_state.clone());
                            }
                        }

                        match &upd_snapshot {
                            crate::updater::UpdateState::Available(info) => {
                                ui.add_space(4.0);
                                if gradient_button(
                                    ui,
                                    Vec2::new(ui.available_width(), 32.0),
                                    &format!("Update to v{}", info.latest_version),
                                    true,
                                    p,
                                )
                                .clicked()
                                {
                                    self.auto_restart_triggered = false;
                                    self.engine.spawn_apply_update(
                                        info.clone(),
                                        self.update_state.clone(),
                                    );
                                }
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 28.0],
                                        button_ghost("View release notes"),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    open_path(&info.release_url);
                                }
                            }
                            crate::updater::UpdateState::Downloading { version, progress } => {
                                let label = match progress {
                                    Some(pct) => format!("Downloading v{version} ({pct}%)…"),
                                    None => format!("Downloading v{version}…"),
                                };
                                ui.label(
                                    RichText::new(label)
                                        .size(10.5)
                                        .color(p.accent_text),
                                );
                            }
                            crate::updater::UpdateState::ReadyToRestart {
                                message,
                                restart_path,
                            } => {
                                ui.label(RichText::new(message).size(10.5).color(p.success));
                                ui.add_space(4.0);
                                if gradient_button(
                                    ui,
                                    Vec2::new(ui.available_width(), 32.0),
                                    "Restart now",
                                    true,
                                    p,
                                )
                                .clicked()
                                {
                                    self.restart_app(ui.ctx(), restart_path.as_deref());
                                }
                            }
                            crate::updater::UpdateState::InstallerLaunched(msg)
                            | crate::updater::UpdateState::OpenedBrowser(msg) => {
                                ui.label(RichText::new(msg).size(10.5).color(p.success));
                            }
                            crate::updater::UpdateState::Error(err) => {
                                ui.label(RichText::new(err).size(10.5).color(p.danger));
                                ui.add_space(4.0);
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 28.0],
                                        button_ghost("Open releases page"),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    open_path(crate::updater::RELEASES_PAGE);
                                }
                            }
                            _ => {}
                        }

                        ui.add_space(14.0);
                        section_label(ui, "MAINTENANCE", p);
                        ui.add_space(2.0);
                        if ui
                            .add_sized(
                                [ui.available_width(), 30.0],
                                button_ghost("Open downloads folder"),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            open_path(self.download_dir_edit.trim());
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 30.0],
                                button_ghost("Clear finished downloads"),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.engine.clear_finished();
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 30.0],
                                button_ghost("Restart OpenDownloader"),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.restart_app(ui.ctx(), None);
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 30.0],
                                button_ghost("Quit OpenDownloader"),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.quitting = true;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }

                        ui.add_space(16.0);
                        gradient_label(
                            ui,
                            &format!("OpenDownloader v{}", env!("CARGO_PKG_VERSION")),
                            FontId::proportional(10.5),
                            &p.brand_gradient(),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("a product family of openslops.com")
                                        .size(10.0)
                                        .color(p.muted),
                                )
                                .frame(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            open_path("https://openslops.com");
                        }
                    });
            });

        if let Some(mode) = requested_theme {
            self.set_theme_mode(mode);
        }
        if browse {
            let start = self.download_dir_edit.clone();
            self.open_folder_browser(&start, FolderTarget::Settings);
        }
        if close {
            self.show_settings = false;
        }
    }

    fn update_speeds(&mut self, list: &[DownloadSnapshot]) {
        let now = Instant::now();
        for d in list {
            if d.format.is_media() || d.format.is_torrent() {
                let spd = if d.status.is_active() { d.speed_bps } else { 0.0 };
                self.speeds.insert(d.id, spd);
                continue;
            }
            let entry = self.samples.entry(d.id).or_insert((now, d.downloaded));
            let (t0, b0) = *entry;
            let dt = now.duration_since(t0).as_secs_f64();
            if dt >= 0.4 {
                let speed = (d.downloaded.saturating_sub(b0)) as f64 / dt;
                self.speeds.insert(d.id, speed);
                *entry = (now, d.downloaded);
            }
            if !d.status.is_active() {
                self.speeds.insert(d.id, 0.0);
            }
        }
        let live: Vec<u64> = list.iter().map(|d| d.id).collect();
        self.speeds.retain(|id, _| live.contains(id));
        self.samples.retain(|id, _| live.contains(id));
    }
}

// ---------------------------------------------------------------------------
// Download card
// ---------------------------------------------------------------------------

fn status_color(status: Status, p: &Palette) -> Color32 {
    match status {
        Status::Completed => p.success,
        Status::Failed => p.danger,
        Status::Paused => p.warn,
        Status::Canceled => p.muted,
        Status::Downloading | Status::Probing | Status::Queued => {
            if p.is_dark {
                p.primary_text
            } else {
                p.secondary_text
            }
        }
    }
}

fn is_finished_status(status: Status) -> bool {
    matches!(status, Status::Completed | Status::Canceled)
}

/// Order downloads for display:
/// 1. Active (`Downloading`, `Probing`, `Queued`) at the top (newest first)
/// 2. `Paused` and `Failed` next (newest first)
/// 3. Finished (`Completed`, `Canceled`) at the bottom (most recently finished first)
pub fn sort_downloads_for_display(list: &mut [DownloadSnapshot]) {
    fn tier(status: Status) -> u8 {
        match status {
            Status::Downloading | Status::Probing | Status::Queued => 0,
            Status::Paused | Status::Failed => 1,
            Status::Completed | Status::Canceled => 2,
        }
    }
    list.sort_by(|a, b| {
        let ta = tier(a.status);
        let tb = tier(b.status);
        ta.cmp(&tb).then_with(|| {
            if ta == 2 {
                let fa = a.finished_unix.unwrap_or(a.added_unix);
                let fb = b.finished_unix.unwrap_or(b.added_unix);
                fb.cmp(&fa).then_with(|| b.id.cmp(&a.id))
            } else {
                b.added_unix.cmp(&a.added_unix).then_with(|| b.id.cmp(&a.id))
            }
        })
    });
}

fn draw_download(ui: &mut Ui, d: &DownloadSnapshot, speed: f64, engine: &Engine, p: &Palette) {
    let color = status_color(d.status, p);
    let total = d.total_size.unwrap_or(0);
    let frac = if total > 0 {
        (d.downloaded as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let is_finished = is_finished_status(d.status);
    let card_border = if d.status.is_active() {
        tint(
            if p.is_dark { p.primary } else { p.secondary },
            if p.is_dark { 120 } else { 95 },
        )
    } else if is_finished {
        tint(p.line, if p.is_dark { 180 } else { 200 })
    } else {
        p.line
    };
    let card_margin = if is_finished {
        Margin::symmetric(14.0, 10.0)
    } else {
        Margin::same(14.0)
    };

    egui::Frame::none()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, card_border))
        .rounding(Rounding::same(13.0))
        .inner_margin(card_margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = if is_finished { 6.0 } else { 8.0 };

            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if total > 0 && !is_finished {
                        let pct = format!("{:.0}%", frac * 100.0);
                        if d.status.is_active() {
                            gradient_label(ui, &pct, display(12.5), &p.speed_gradient());
                        } else {
                            ui.label(RichText::new(pct).font(display(12.0)).color(color));
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        status_dot(ui, color, d.status.is_active());
                        let name_resp = ui.add(
                            egui::Label::new(
                                RichText::new(&d.filename).font(display(13.5)).color(p.text),
                            )
                            .truncate(),
                        );
                        name_resp.on_hover_text(format!("{}\n{}", d.url, d.dest_path));
                    });
                });
            });

            if !is_finished {
                progress_bar(ui, frac, d.status, p);
            }

            if let Some(err) = &d.error {
                ui.add(
                    egui::Label::new(RichText::new(err).size(11.0).color(p.danger)).truncate(),
                )
                .on_hover_text(err);
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // right-to-left: rightmost action first.
                    match d.status {
                        Status::Downloading | Status::Probing | Status::Queued => {
                            if action_button(ui, "Cancel").clicked() {
                                engine.cancel(d.id);
                            }
                            if action_button(ui, "Pause").clicked() {
                                engine.pause(d.id);
                            }
                        }
                        Status::Paused => {
                            if action_button(ui, "Cancel").clicked() {
                                engine.cancel(d.id);
                            }
                            if action_button(ui, "Resume").clicked() {
                                engine.resume(d.id);
                            }
                        }
                        Status::Failed | Status::Canceled => {
                            if action_button(ui, "Remove").clicked() {
                                engine.remove(d.id);
                            }
                            if action_button(ui, "Retry").clicked() {
                                engine.retry(d.id);
                            }
                        }
                        Status::Completed => {
                            if action_button(ui, "Remove").clicked() {
                                engine.remove(d.id);
                            }
                            if !d.dest_path.is_empty() {
                                let dest = std::path::Path::new(&d.dest_path);
                                if action_button(ui, "Open folder").clicked() {
                                    let folder = if dest.is_dir() {
                                        dest
                                    } else {
                                        dest.parent().unwrap_or(dest)
                                    };
                                    open_path(&folder.to_string_lossy());
                                }
                                if dest.is_file() && action_button(ui, "Open file").clicked() {
                                    open_path(&d.dest_path);
                                }
                            }
                        }
                    }

                    // Remaining width, laid out left-to-right for status + meta.
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        pill(ui, d.status.as_str(), color, p.is_dark);
                        if let Some(tag) = d.format.short_tag() {
                            pill(ui, tag, p.secondary_text, p.is_dark);
                        }

                        if d.status.is_active() && speed > 0.0 {
                            gradient_label(
                                ui,
                                &fmt_speed(speed),
                                display(11.5),
                                &p.speed_gradient(),
                            );
                        }

                        let mut meta: Vec<String> = Vec::new();
                        match d.total_size {
                            Some(t) if d.status == Status::Completed => {
                                meta.push(fmt_size(t));
                            }
                            Some(t) => {
                                meta.push(format!("{} / {}", fmt_size(d.downloaded), fmt_size(t)))
                            }
                            None => meta.push(fmt_size(d.downloaded)),
                        }
                        if d.status.is_active() && speed > 1.0 {
                            if let Some(t) = d.total_size {
                                if t > d.downloaded {
                                    let eta_secs = ((t - d.downloaded) as f64 / speed).ceil() as u64;
                                    meta.push(format!("{} left", fmt_eta(eta_secs)));
                                }
                            }
                        }
                        if d.format.is_torrent() {
                            if d.status.is_active() {
                                meta.push(format!("{} peers", d.connections));
                            }
                        } else if !is_finished && d.connections > 1 {
                            meta.push(format!("{} conn", d.connections));
                        }
                        if !is_finished && d.retries_total > 0 {
                            meta.push(format!("{} retries", d.retries_total));
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(meta.join("  ·  ")).size(11.0).color(p.muted),
                            )
                            .truncate(),
                        );
                    });
                });
            });
        });

    ui.add_space(if is_finished { 8.0 } else { 10.0 });
}

fn action_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(11.5))
            .rounding(Rounding::same(7.0))
            .min_size(Vec2::new(0.0, 24.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------------------------------------------------------------------------
// Main frame
// ---------------------------------------------------------------------------

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(120));
        let p = Palette::for_mode(self.theme_mode);
        apply_visuals(ctx, self.theme_mode);
        self.frames = self.frames.saturating_add(1);

        // ---- native folder picker result (completed on background thread) ----
        let picked = self.folder_picker_pending.lock().unwrap().take();
        if let Some((target, outcome)) = picked {
            match outcome {
                NativeFolderOutcome::Selected(chosen) => {
                    self.apply_folder_selection(target, chosen);
                }
                NativeFolderOutcome::Fallback(start) => {
                    self.folder_browser = Some(FolderBrowser {
                        current: start,
                        target,
                    });
                }
                NativeFolderOutcome::Canceled => {}
            }
        }

        // ---- quit request (tray menu / settings button) ----
        if self.engine.take_quit_request() {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // ---- auto-restart / auto-close after an in-app update completes ----
        if !self.auto_restart_triggered {
            let upd = self.update_state.lock().unwrap().clone();
            match upd {
                crate::updater::UpdateState::ReadyToRestart { restart_path, .. } => {
                    self.auto_restart_triggered = true;
                    self.restart_app(ctx, restart_path.as_deref());
                }
                crate::updater::UpdateState::InstallerLaunched(_) => {
                    self.auto_restart_triggered = true;
                    self.quitting = true;
                    self.engine.request_quit();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                _ => {}
            }
        }

        // ---- run-in-background: cancel close + hide, keep downloads + bridge alive.
        // Only hide when a tray icon exists; otherwise closing must really exit so
        // the app can never become invisible and unreachable.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && self.run_background
            && self.tray_available
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            if !self.background_notified {
                self.background_notified = true;
                crate::tray::notify_background();
            }
        }
        // restore window on request (e.g. `/show`, tray click, browser handoff)
        if self.engine.take_show_request() {
            self.start_hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            crate::tray::focus_window_on_ui_thread();
            ctx.request_repaint();
        }

        // Autostart `--hidden`: on Linux/X11 eframe shows the window after the first painted
        // frame, so hide on frame 2. On Windows `.with_visible(false)` already starts hidden,
        // and hiding again on frame 2 would race with the user opening the window from tray.
        #[cfg(not(target_os = "windows"))]
        if self.start_hidden && self.frames >= 2 {
            self.start_hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        #[cfg(target_os = "windows")]
        if self.start_hidden {
            self.start_hidden = false;
        }

        // accept dropped `.torrent` files onto the window
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            if let Some(path) = f.path {
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("torrent"))
                    .unwrap_or(false)
                {
                    self.open_popup_opts(
                        AddOptions {
                            url: path.to_string_lossy().to_string(),
                            format: Some(MediaFormat::Torrent),
                            ..Default::default()
                        },
                        ".torrent file",
                    );
                    break;
                }
            }
        }

        // pull downloads requested from the browser bridge; show popup
        for opts in self.engine.drain_pending() {
            self.pending.push(opts);
        }
        if self.add_popup.is_none() && !self.pending.is_empty() {
            let o = self.pending.remove(0);
            self.open_popup_opts(o, "browser");
        }

        let list = self.engine.list();
        self.update_speeds(&list);

        // ---------------- neon top accent bar ----------------
        egui::TopBottomPanel::top("od_accent_bar")
            .exact_height(2.5)
            .show_separator_line(false)
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                paint_gradient_rect(ui.painter(), rect, 0.0, &p.progress_gradient());
            });

        // ---------------- header + add bar ----------------
        egui::TopBottomPanel::top("od_top")
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(p.bg).inner_margin(Margin {
                left: 20.0,
                right: 20.0,
                top: 14.0,
                bottom: 10.0,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    brand_icon(ui, self.logo.as_ref(), &p);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        gradient_label(ui, "OpenDownloader", display(20.0), &p.brand_gradient());
                        ui.label(
                            RichText::new("Parallel download manager")
                                .size(10.5)
                                .color(p.muted),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let settings_btn = if self.show_settings {
                            egui::Button::new(
                                RichText::new("Settings").size(12.5).color(p.accent_text),
                            )
                            .fill(p.surface_hi)
                            .stroke(Stroke::new(1.0_f32, p.accent_text))
                            .rounding(Rounding::same(8.0))
                        } else {
                            button_ghost("Settings")
                        };
                        if ui
                            .add_sized([90.0, 30.0], settings_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.show_settings = !self.show_settings;
                        }
                    });
                });

                ui.add_space(12.0);

                egui::Frame::none()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .rounding(Rounding::same(12.0))
                    .inner_margin(Margin::symmetric(6.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let button_w = 114.0;
                            let input_w = (ui.available_width() - button_w - 14.0).max(120.0);
                            let resp = ui.add_sized(
                                [input_w, 34.0],
                                egui::TextEdit::singleline(&mut self.new_url)
                                    .frame(false)
                                    .margin(Margin::symmetric(10.0, 8.0))
                                    .hint_text("Paste a download link, YouTube URL, or magnet: link…"),
                            );
                            let pressed_enter =
                                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                            let add = gradient_button(
                                ui,
                                Vec2::new(button_w, 34.0),
                                "Download",
                                true,
                                &p,
                            )
                            .clicked()
                                || pressed_enter;

                            if add {
                                let url = self.new_url.trim().to_string();
                                if !url.is_empty() {
                                    self.open_popup(url, "pasted link");
                                    self.new_url.clear();
                                }
                            }
                        });
                    });
            });

        // ---------------- settings drawer ----------------
        self.render_settings(ctx, &p);

        // ---------------- download list ----------------
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(p.bg).inner_margin(Margin {
                left: 20.0,
                right: 20.0,
                top: 4.0,
                bottom: 6.0,
            }))
            .show(ctx, |ui| {
                if list.is_empty() {
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), ui.available_height()),
                        Layout::top_down(Align::Center),
                        |ui| {
                            ui.add_space((ui.available_height() * 0.22).max(32.0));
                            empty_icon(ui, self.logo.as_ref(), &p);
                            ui.add_space(16.0);
                            gradient_label(
                                ui,
                                "Nothing downloading",
                                display(19.0),
                                &p.brand_gradient(),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Paste a link or magnet: URI above, drop a .torrent file here, or send from your browser.")
                                    .size(12.5)
                                    .color(p.muted),
                            );
                        },
                    );
                    return;
                }

                let mut sorted = list.clone();
                sort_downloads_for_display(&mut sorted);

                let (ongoing, finished): (Vec<&DownloadSnapshot>, Vec<&DownloadSnapshot>) = sorted
                    .iter()
                    .partition(|d| !is_finished_status(d.status));
                let active_count = ongoing.iter().filter(|d| d.status.is_active()).count();
                let paused_count = ongoing.iter().filter(|d| d.status == Status::Paused).count();

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if !ongoing.is_empty() {
                            ui.horizontal(|ui| {
                                section_label(
                                    ui,
                                    &format!("IN PROGRESS ({})", ongoing.len()),
                                    &p,
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if active_count > 1
                                        && ui
                                            .add(button_quiet("Pause all", &p))
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                    {
                                        for d in &ongoing {
                                            if d.status.is_active() {
                                                self.engine.pause(d.id);
                                            }
                                        }
                                    }
                                    if paused_count > 1
                                        && ui
                                            .add(button_quiet("Resume all", &p))
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                    {
                                        for d in &ongoing {
                                            if d.status == Status::Paused {
                                                self.engine.resume(d.id);
                                            }
                                        }
                                    }
                                });
                            });
                            ui.add_space(6.0);

                            for d in &ongoing {
                                draw_download(
                                    ui,
                                    d,
                                    self.speeds.get(&d.id).copied().unwrap_or(0.0),
                                    &self.engine,
                                    &p,
                                );
                            }
                        }

                        if !finished.is_empty() {
                            if !ongoing.is_empty() {
                                ui.add_space(6.0);
                                ui.separator();
                                ui.add_space(8.0);
                            }
                            ui.horizontal(|ui| {
                                section_label(
                                    ui,
                                    &format!("FINISHED ({})", finished.len()),
                                    &p,
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add(button_quiet("Clear finished", &p))
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.engine.clear_finished();
                                    }
                                });
                            });
                            ui.add_space(6.0);

                            for d in &finished {
                                draw_download(
                                    ui,
                                    d,
                                    self.speeds.get(&d.id).copied().unwrap_or(0.0),
                                    &self.engine,
                                    &p,
                                );
                            }
                        }
                    });
            });

        // ---------------- status bar ----------------
        egui::TopBottomPanel::bottom("od_bottom")
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(p.bg).inner_margin(Margin {
                left: 20.0,
                right: 20.0,
                top: 6.0,
                bottom: 10.0,
            }))
            .show(ctx, |ui| {
                ui.separator();
                ui.add_space(2.0);
                let active = list.iter().filter(|d| d.status.is_active()).count();
                let done = list
                    .iter()
                    .filter(|d| d.status == Status::Completed)
                    .count();
                let total_speed: f64 = self.speeds.values().sum();

                ui.horizontal(|ui| {
                    let summary = if list.is_empty() {
                        "Ready".to_string()
                    } else {
                        format!(
                            "{} downloads  ·  {} active  ·  {} done",
                            list.len(),
                            active,
                            done
                        )
                    };
                    ui.label(RichText::new(summary).size(11.0).color(p.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("a product family of openslops.com")
                                        .size(10.0)
                                        .color(p.muted),
                                )
                                .frame(false),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            open_path("https://openslops.com");
                        }
                        if active > 0 {
                            ui.add_space(8.0);
                            gradient_label(
                                ui,
                                &fmt_speed(total_speed),
                                display(11.5),
                                &p.speed_gradient(),
                            );
                            status_dot(ui, p.accent_text, true);
                        }
                    });
                });
            });

        // modals on top
        self.render_popup(ctx, &p);
        self.render_folder_browser(ctx, &p);
        self.render_cookies_modal(ctx, &p);
    }
}

fn open_path(p: &str) {
    crate::updater::open_url(p);
}

pub fn fmt_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut b = bytes as f64;
    let mut u = 0;
    while b >= 1024.0 && u < UNITS.len() - 1 {
        b /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} {}", UNITS[u])
    } else {
        format!("{b:.1} {}", UNITS[u])
    }
}

pub fn fmt_speed(bps: f64) -> String {
    format!("{}/s", fmt_size(bps as u64))
}

pub fn fmt_eta(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::{fmt_eta, gradient_job, sample_gradient, sort_downloads_for_display, Palette};
    use crate::engine::{DownloadSnapshot, MediaFormat, Status};
    use eframe::egui::{Color32, FontId};
    use std::path::PathBuf;

    fn mock_snap(id: u64, status: Status, added: u64, finished: Option<u64>) -> DownloadSnapshot {
        DownloadSnapshot {
            id,
            url: format!("https://example.com/{id}.bin"),
            final_url: None,
            filename: format!("{id}.bin"),
            forced_name: None,
            dest_dir: PathBuf::from("/tmp"),
            dest_path: format!("/tmp/{id}.bin"),
            total_size: Some(100),
            downloaded: 50,
            speed_bps: 0.0,
            status,
            error: None,
            connections: 8,
            retries_total: 0,
            added_unix: added,
            finished_unix: finished,
            referrer: None,
            cookies: None,
            headers: Vec::new(),
            sha256: None,
            format: MediaFormat::Direct,
        }
    }

    #[test]
    fn finished_downloads_sort_to_bottom() {
        let mut list = vec![
            mock_snap(1, Status::Completed, 10, Some(100)),
            mock_snap(2, Status::Paused, 20, None),
            mock_snap(3, Status::Downloading, 30, None),
            mock_snap(4, Status::Completed, 40, Some(200)),
            mock_snap(5, Status::Queued, 50, None),
            mock_snap(6, Status::Canceled, 60, Some(150)),
        ];
        sort_downloads_for_display(&mut list);
        let ids: Vec<u64> = list.iter().map(|d| d.id).collect();
        // Active newest-first (5, 3), then Paused/Failed (2), then Finished most-recent-first (4, 6, 1)
        assert_eq!(ids, vec![5, 3, 2, 4, 6, 1]);
    }

    #[test]
    fn formats_eta_cleanly() {
        assert_eq!(fmt_eta(42), "42s");
        assert_eq!(fmt_eta(125), "2m 05s");
        assert_eq!(fmt_eta(3720), "1h 02m");
    }

    #[test]
    fn gradient_interpolates_endpoints_and_midpoint() {
        let p = Palette::dark();
        let stops = p.brand_gradient();
        assert_eq!(sample_gradient(&stops, 0.0), stops[0]);
        assert_eq!(sample_gradient(&stops, 0.5), stops[1]);
        assert_eq!(sample_gradient(&stops, 1.0), stops[2]);
    }

    #[test]
    fn gradient_job_preserves_text_and_sections() {
        let stops = [
            Color32::from_rgb(0x9A, 0x2A, 0xEA),
            Color32::from_rgb(0x1F, 0xFF, 0xDA),
        ];
        let job = gradient_job("OpenDownloader", FontId::proportional(18.0), &stops);
        assert_eq!(job.text, "OpenDownloader");
        assert_eq!(job.sections.len(), "OpenDownloader".chars().count());
    }
}
