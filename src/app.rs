use crate::engine::{AddOptions, DownloadSnapshot, Engine, Status};
use eframe::egui;
use eframe::egui::{
    Align, Align2, Color32, FontFamily, FontId, Layout, Margin, Rect, Response, RichText, Rounding,
    Sense, Stroke, TextStyle, Ui, Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Design tokens — dark navy canvas, cream type, one orange accent.
// ---------------------------------------------------------------------------

/// 071B2B — app background.
pub const C_BG: Color32 = Color32::from_rgb(0x07, 0x1B, 0x2B);
/// Slightly raised surface for cards and the settings drawer.
pub const C_SURFACE: Color32 = Color32::from_rgb(0x0B, 0x23, 0x35);
/// Hover / control surface.
pub const C_SURFACE_HI: Color32 = Color32::from_rgb(0x10, 0x2C, 0x40);
/// Hairline borders and progress tracks.
pub const C_LINE: Color32 = Color32::from_rgb(0x1B, 0x3B, 0x50);
/// EFE8DD — primary text.
pub const C_TEXT: Color32 = Color32::from_rgb(0xEF, 0xE8, 0xDD);
/// Muted secondary text.
pub const C_MUTED: Color32 = Color32::from_rgb(0x8C, 0xA2, 0xAD);
/// FF5722 — the single accent: brand, primary action, active progress.
pub const C_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0x57, 0x22);

// Status semantics (kept distinct from the theme accent).
pub const C_SUCCESS: Color32 = Color32::from_rgb(0x6F, 0xCF, 0x97);
pub const C_WARN: Color32 = Color32::from_rgb(0xE3, 0xB3, 0x4E);
pub const C_DANGER: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x6C);

// Compatibility aliases.
pub const C_LIGHT: Color32 = C_TEXT;
pub const C_DARK: Color32 = C_BG;

fn tint(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// Display family: Inter SemiBold when available, otherwise a safe fallback.
fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Display".into()))
}

/// Build egui visuals: dark mode, rounded controls, 3-colour palette.
pub fn theme() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = C_BG;
    v.window_fill = C_SURFACE;
    v.faint_bg_color = C_SURFACE;
    v.extreme_bg_color = Color32::from_rgb(0x05, 0x15, 0x22);
    v.window_stroke = Stroke::new(1.0_f32, C_LINE);
    v.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 30.0,
        spread: 0.0,
        color: Color32::from_black_alpha(140),
    };
    v.popup_shadow = v.window_shadow;
    v.override_text_color = Some(C_TEXT);
    v.hyperlink_color = C_PRIMARY;
    v.selection.bg_fill = C_PRIMARY;
    v.selection.stroke = Stroke::new(1.0_f32, C_BG);
    v.text_cursor.stroke = Stroke::new(1.5_f32, C_PRIMARY);

    v.widgets.noninteractive.bg_fill = C_SURFACE;
    v.widgets.noninteractive.weak_bg_fill = C_SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, C_LINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, C_TEXT);
    v.widgets.noninteractive.rounding = Rounding::same(8.0);

    v.widgets.inactive.bg_fill = C_SURFACE_HI;
    v.widgets.inactive.weak_bg_fill = C_SURFACE_HI;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, C_LINE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, C_TEXT);
    v.widgets.inactive.rounding = Rounding::same(8.0);

    v.widgets.hovered.bg_fill = C_LINE;
    v.widgets.hovered.weak_bg_fill = C_LINE;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, C_TEXT);
    v.widgets.hovered.rounding = Rounding::same(8.0);

    v.widgets.active.bg_fill = C_PRIMARY;
    v.widgets.active.weak_bg_fill = C_PRIMARY;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, C_BG);
    v.widgets.active.rounding = Rounding::same(8.0);

    v.widgets.open.bg_fill = C_SURFACE_HI;
    v.widgets.open.weak_bg_fill = C_SURFACE_HI;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, C_TEXT);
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
    ]);
    let semibold = first_existing(&[
        "/usr/share/fonts/truetype/inter-zorin-os/Inter-SemiBold.ttf",
        "/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf",
        "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf",
    ]);
    let mono = first_existing(&[
        "/usr/share/fonts/truetype/jetbrains-mono-zorin-os/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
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

fn configure_style(ctx: &egui::Context) {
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
    style.visuals = theme();
    ctx.set_style(style);
}

/// Re-assert our visuals every frame so the system theme can never win.
fn apply_visuals(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut style = (*ctx.style()).clone();
    style.visuals = theme();
    ctx.set_style(style);
}

// ---------------------------------------------------------------------------
// Small reusable widgets
// ---------------------------------------------------------------------------

fn button_primary(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).font(display(13.0)).color(C_BG))
        .fill(C_PRIMARY)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(9.0))
}

fn button_ghost(label: &str) -> egui::Button<'static> {
    // No explicit fill/stroke: the theme supplies idle + hover feedback.
    egui::Button::new(RichText::new(label).size(12.5)).rounding(Rounding::same(8.0))
}

fn button_quiet(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).size(12.5).color(C_TEXT))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(7.0))
}

fn field_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(C_MUTED));
}

fn section_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(display(9.5)).color(C_MUTED));
}

fn pill(ui: &mut Ui, label: &str, color: Color32) {
    egui::Frame::none()
        .fill(tint(color, 28))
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

fn status_dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

fn toggle_row(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());

    let switch = Rect::from_min_size(
        egui::pos2(rect.right() - 42.0, rect.center().y - 11.0),
        Vec2::new(42.0, 22.0),
    );
    let bg = if *value { C_PRIMARY } else { C_LINE };
    ui.painter().rect_filled(switch, Rounding::same(11.0), bg);
    let knob_x = if *value {
        switch.right() - 12.0
    } else {
        switch.left() + 12.0
    };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, switch.center().y), 8.0, C_TEXT);
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        C_TEXT,
    );

    if resp.hovered() {
        ui.painter().rect_stroke(
            switch,
            Rounding::same(11.0),
            Stroke::new(1.0_f32, C_PRIMARY),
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
    ($ui:expr, $label:expr, $value:expr, $range:expr) => {{
        let mut changed = false;
        $ui.horizontal(|ui| {
            ui.label(RichText::new($label).size(12.5).color(C_TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed = ui
                    .add_sized([76.0, 26.0], egui::DragValue::new($value).range($range))
                    .changed();
            });
        });
        changed
    }};
}

fn progress_bar(ui: &mut Ui, frac: f32, color: Color32) {
    let width = ui.available_width().max(60.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 7.0), Sense::hover());
    let rounding = Rounding::same(3.5);
    ui.painter().rect_filled(rect, rounding, C_LINE);

    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.0 {
        let filled =
            Rect::from_min_size(rect.min, Vec2::new((width * frac).max(7.0), rect.height()));
        ui.painter().rect_filled(filled, rounding, color);
    }
}

fn brand_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(9.0), C_PRIMARY);
    let c = rect.center();
    let s = Stroke::new(1.9_f32, C_BG);
    p.line_segment([egui::pos2(c.x, c.y - 6.0), egui::pos2(c.x, c.y + 3.0)], s);
    p.line_segment(
        [egui::pos2(c.x - 4.5, c.y - 1.5), egui::pos2(c.x, c.y + 3.0)],
        s,
    );
    p.line_segment(
        [egui::pos2(c.x + 4.5, c.y - 1.5), egui::pos2(c.x, c.y + 3.0)],
        s,
    );
    p.line_segment(
        [
            egui::pos2(c.x - 7.0, c.y + 7.5),
            egui::pos2(c.x + 7.0, c.y + 7.5),
        ],
        s,
    );
}

fn empty_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(64.0, 64.0), Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    p.circle_stroke(c, 30.0, Stroke::new(1.5_f32, C_LINE));
    let s = Stroke::new(2.0_f32, C_MUTED);
    p.line_segment([egui::pos2(c.x, c.y - 13.0), egui::pos2(c.x, c.y + 7.0)], s);
    p.line_segment(
        [egui::pos2(c.x - 6.0, c.y + 1.0), egui::pos2(c.x, c.y + 7.0)],
        s,
    );
    p.line_segment(
        [egui::pos2(c.x + 6.0, c.y + 1.0), egui::pos2(c.x, c.y + 7.0)],
        s,
    );
    p.line_segment(
        [
            egui::pos2(c.x - 11.0, c.y + 14.0),
            egui::pos2(c.x + 11.0, c.y + 14.0),
        ],
        s,
    );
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
    let mut out = vec![SubDir {
        name: "/ (root)".into(),
        path: PathBuf::from("/"),
    }];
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
    out
}

pub struct App {
    engine: Engine,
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
    quitting: bool,
    tray_available: bool,
    background_notified: bool,
    /// Hide once the first frame has been presented (autostart `--hidden`).
    start_hidden: bool,
    frames: u64,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        engine: Engine,
        tray_available: bool,
        start_hidden: bool,
    ) -> App {
        configure_style(&cc.egui_ctx);
        crate::tray::set_ui_context(cc.egui_ctx.clone());
        let s = engine.settings();
        App {
            engine,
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
            quitting: false,
            tray_available,
            background_notified: false,
            start_hidden: start_hidden && tray_available,
            frames: 0,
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
        self.add_popup = Some(AddPopup {
            url: o.url,
            filename: o.filename.unwrap_or_default(),
            dest_dir,
            connections,
            sha256: o.sha256.unwrap_or_default(),
            referrer: o.referrer,
            cookies: o.cookies,
            headers: o.headers,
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
        });
    }

    fn open_folder_browser(&mut self, start: &str, target: FolderTarget) {
        let p = PathBuf::from(start.trim());
        let current = if p.is_dir() {
            p
        } else {
            dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
        };
        self.folder_browser = Some(FolderBrowser { current, target });
    }

    // -----------------------------------------------------------------------
    // Add-download modal
    // -----------------------------------------------------------------------
    fn render_popup(&mut self, ctx: &egui::Context) {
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
            .default_width(400.0)
            .max_width(440.0)
            .frame(
                egui::Frame::none()
                    .fill(C_SURFACE)
                    .stroke(Stroke::new(1.0_f32, C_LINE))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(Margin::same(20.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 12.0),
                        blur: 36.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(150),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_min_width(360.0);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("New download")
                                .font(display(18.0))
                                .color(C_TEXT),
                        );
                        ui.label(
                            RichText::new(format!("From {}", pop.source))
                                .size(11.0)
                                .color(C_MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(20.0).color(C_MUTED))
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

                field_label(ui, "LINK");
                ui.add_space(2.0);
                ui.add(
                    egui::TextEdit::singleline(&mut pop.url)
                        .desired_width(f32::INFINITY)
                        .margin(Margin::symmetric(10.0, 8.0))
                        .hint_text("https://…"),
                );
                ui.add_space(10.0);

                field_label(ui, "SAVE TO");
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
                    if ui
                        .add_sized([browse_w, 34.0], button_ghost("Browse"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        browse = true;
                    }
                });
                ui.add_space(4.0);
                egui::CollapsingHeader::new(
                    RichText::new("Advanced options").size(12.0).color(C_MUTED),
                )
                .default_open(false)
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    field_label(ui, "SAVE AS (OPTIONAL)");
                    ui.add_space(2.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut pop.filename)
                            .desired_width(f32::INFINITY)
                            .margin(Margin::symmetric(10.0, 8.0))
                            .hint_text("Use the name from the server"),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Connections").size(12.5).color(C_TEXT));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add(egui::DragValue::new(&mut pop.connections).range(1..=64));
                        });
                    });
                    ui.add_space(6.0);
                    field_label(ui, "SHA-256 CHECKSUM (OPTIONAL)");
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
                let can_start = !pop.url.trim().is_empty();
                let start_resp = if can_start {
                    ui.add_sized([width, 38.0], button_primary("Start download"))
                } else {
                    ui.add_sized([width, 38.0], button_ghost("Start download"))
                };
                if start_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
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
    fn render_folder_browser(&mut self, ctx: &egui::Context) {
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
            .default_width(470.0)
            .max_width(540.0)
            .frame(
                egui::Frame::none()
                    .fill(C_SURFACE)
                    .stroke(Stroke::new(1.0_f32, C_LINE))
                    .rounding(Rounding::same(16.0))
                    .inner_margin(Margin::same(20.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 12.0),
                        blur: 36.0,
                        spread: 0.0,
                        color: Color32::from_black_alpha(150),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_min_width(430.0);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Choose a folder")
                            .font(display(18.0))
                            .color(C_TEXT),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(20.0).color(C_MUTED))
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
                    .fill(C_BG)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(fb.current.to_string_lossy().to_string())
                                    .font(FontId::monospace(12.0))
                                    .color(C_MUTED),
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
                        if let Some(p) = fb.current.parent() {
                            fb.current = p.to_path_buf();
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
                        section_label(ui, "DRIVES & MOUNTS");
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
                        section_label(ui, "FOLDERS");
                        let subs = list_subdirs(&fb.current);
                        if subs.is_empty() {
                            ui.label(
                                RichText::new("No subfolders here")
                                    .size(11.5)
                                    .color(C_MUTED),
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
                if ui
                    .add_sized([width, 38.0], button_primary("Select this folder"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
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
    // Settings drawer
    // -----------------------------------------------------------------------
    fn render_settings(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut close = false;
        let mut browse = false;

        egui::SidePanel::right("od_settings")
            .resizable(false)
            .exact_width(330.0)
            .frame(
                egui::Frame::none()
                    .fill(C_SURFACE)
                    .inner_margin(Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Settings").font(display(17.0)).color(C_TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(20.0).color(C_MUTED))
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

                        section_label(ui, "DOWNLOADS");
                        ui.add_space(2.0);
                        field_label(ui, "Save location");
                        ui.horizontal(|ui| {
                            let browse_w = 76.0;
                            let input_w = (ui.available_width() - browse_w - 14.0).max(100.0);
                            ui.add_sized(
                                [input_w, 32.0],
                                egui::TextEdit::singleline(&mut self.download_dir_edit)
                                    .margin(Margin::symmetric(9.0, 7.0))
                                    .font(TextStyle::Monospace),
                            );
                            if ui
                                .add_sized([browse_w, 32.0], button_ghost("Browse"))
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
                        if number_row!(ui, "Connections per file", &mut self.connections, 1..=64) {
                            self.engine.set_connections(self.connections);
                        }
                        if number_row!(
                            ui,
                            "Simultaneous downloads",
                            &mut self.max_concurrent,
                            1..=32
                        ) {
                            self.engine.set_max_concurrent(self.max_concurrent);
                        }

                        ui.add_space(14.0);
                        section_label(ui, "RETRIES");
                        ui.add_space(2.0);
                        number_row!(
                            ui,
                            "Max attempts (0 = forever)",
                            &mut self.retry_max_attempts,
                            0..=100
                        );
                        number_row!(ui, "Base delay (ms)", &mut self.retry_base_ms, 50..=60_000);
                        number_row!(ui, "Max delay (ms)", &mut self.retry_max_ms, 50..=300_000);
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
                        section_label(ui, "SYSTEM");
                        ui.add_space(2.0);
                        if toggle_row(ui, &mut self.auto_start, "Start on login") {
                            self.engine.set_auto_start(self.auto_start);
                        }
                        ui.label(
                            RichText::new(if self.tray_available {
                                "Launch OpenDownloader when you sign in, minimized to the tray."
                            } else {
                                "Launch OpenDownloader when you sign in."
                            })
                            .size(10.5)
                            .color(C_MUTED),
                        );
                        ui.add_space(4.0);
                        if toggle_row(ui, &mut self.run_background, "Keep running in background") {
                            self.engine.set_run_background(self.run_background);
                        }
                        ui.label(
                            RichText::new(if self.tray_available {
                                "Closing the window keeps downloads and browser handoff alive in the tray."
                            } else {
                                "System tray not detected — closing the window quits the app."
                            })
                            .size(10.5)
                            .color(if self.tray_available { C_MUTED } else { C_WARN }),
                        );

                        ui.add_space(14.0);
                        section_label(ui, "MAINTENANCE");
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
                                button_ghost("Quit OpenDownloader"),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.quitting = true;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }

                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("OpenDownloader 0.1.0")
                                .size(10.0)
                                .color(C_MUTED),
                        );
                    });
            });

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

fn status_color(status: Status) -> Color32 {
    match status {
        Status::Completed => C_SUCCESS,
        Status::Failed => C_DANGER,
        Status::Paused => C_WARN,
        Status::Canceled => C_MUTED,
        Status::Downloading | Status::Probing | Status::Queued => C_PRIMARY,
    }
}

fn draw_download(ui: &mut Ui, d: &DownloadSnapshot, speed: f64, engine: &Engine) {
    let color = status_color(d.status);
    let total = d.total_size.unwrap_or(0);
    let frac = if total > 0 {
        (d.downloaded as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };

    egui::Frame::none()
        .fill(C_SURFACE)
        .stroke(Stroke::new(1.0_f32, C_LINE))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;

            ui.horizontal(|ui| {
                status_dot(ui, color);
                let name_resp = ui.add(
                    egui::Label::new(RichText::new(&d.filename).font(display(13.5)).color(C_TEXT))
                        .truncate(),
                );
                name_resp.on_hover_text(format!("{}\n{}", d.url, d.dest_path));
            });

            progress_bar(ui, frac, color);

            if let Some(err) = &d.error {
                ui.add(egui::Label::new(RichText::new(err).size(11.0).color(C_DANGER)).truncate())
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
                                if action_button(ui, "Open folder").clicked() {
                                    if let Some(parent) =
                                        std::path::Path::new(&d.dest_path).parent()
                                    {
                                        open_path(&parent.to_string_lossy());
                                    }
                                }
                                if action_button(ui, "Open file").clicked() {
                                    open_path(&d.dest_path);
                                }
                            }
                        }
                    }

                    // Remaining width, laid out left-to-right for status + meta.
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        pill(ui, d.status.as_str(), color);

                        let mut meta: Vec<String> = Vec::new();
                        if total > 0 {
                            meta.push(format!("{:.0}%", frac * 100.0));
                        }
                        match d.total_size {
                            Some(t) => {
                                meta.push(format!("{} / {}", fmt_size(d.downloaded), fmt_size(t)))
                            }
                            None => meta.push(fmt_size(d.downloaded)),
                        }
                        if d.status.is_active() {
                            meta.push(fmt_speed(speed));
                        }
                        if d.connections > 1 {
                            meta.push(format!("{} conn", d.connections));
                        }
                        if d.retries_total > 0 {
                            meta.push(format!("{} retries", d.retries_total));
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(meta.join("  ·  ")).size(11.0).color(C_MUTED),
                            )
                            .truncate(),
                        );
                    });
                });
            });
        });

    ui.add_space(10.0);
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
        apply_visuals(ctx);
        self.frames = self.frames.saturating_add(1);

        // ---- quit request (tray menu / settings button) ----
        if self.engine.take_quit_request() {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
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
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.start_hidden = false;
        }

        // Autostart `--hidden`: eframe shows the window after the first painted
        // frame, so hide on the next frame (avoids a permanently visible window).
        if self.start_hidden && self.frames >= 2 {
            self.start_hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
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

        // ---------------- header + add bar ----------------
        egui::TopBottomPanel::top("od_top")
            .frame(egui::Frame::none().fill(C_BG).inner_margin(Margin {
                left: 20.0,
                right: 20.0,
                top: 14.0,
                bottom: 10.0,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    brand_icon(ui);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.label(RichText::new("Open").font(display(19.0)).color(C_TEXT));
                            ui.label(
                                RichText::new("Downloader")
                                    .font(display(19.0))
                                    .color(C_PRIMARY),
                            );
                        });
                        ui.label(
                            RichText::new("Parallel download manager")
                                .size(10.5)
                                .color(C_MUTED),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_sized([92.0, 30.0], button_ghost("Settings"))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.show_settings = !self.show_settings;
                        }
                    });
                });

                ui.add_space(12.0);

                egui::Frame::none()
                    .fill(C_SURFACE)
                    .stroke(Stroke::new(1.0_f32, C_LINE))
                    .rounding(Rounding::same(12.0))
                    .inner_margin(Margin::symmetric(6.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let button_w = 108.0;
                            let input_w = (ui.available_width() - button_w - 14.0).max(120.0);
                            let resp = ui.add_sized(
                                [input_w, 34.0],
                                egui::TextEdit::singleline(&mut self.new_url)
                                    .frame(false)
                                    .margin(Margin::symmetric(10.0, 8.0))
                                    .hint_text("Paste a download link…"),
                            );
                            let pressed_enter =
                                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                            let add = ui
                                .add_sized([button_w, 34.0], button_primary("Download"))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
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
        self.render_settings(ctx);

        // ---------------- download list ----------------
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(C_BG).inner_margin(Margin {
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
                            ui.add_space((ui.available_height() * 0.24).max(36.0));
                            empty_icon(ui);
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new("Nothing downloading")
                                    .font(display(18.0))
                                    .color(C_TEXT),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new("Paste a link above or send one from your browser.")
                                    .size(12.5)
                                    .color(C_MUTED),
                            );
                        },
                    );
                    return;
                }

                let finished = list
                    .iter()
                    .filter(|d| matches!(d.status, Status::Completed | Status::Canceled))
                    .count();
                ui.horizontal(|ui| {
                    section_label(ui, "DOWNLOADS");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if finished > 0
                            && ui
                                .add(button_quiet("Clear finished"))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        {
                            self.engine.clear_finished();
                        }
                    });
                });
                ui.add_space(6.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for d in &list {
                            draw_download(
                                ui,
                                d,
                                self.speeds.get(&d.id).copied().unwrap_or(0.0),
                                &self.engine,
                            );
                        }
                    });
            });

        // ---------------- status bar ----------------
        egui::TopBottomPanel::bottom("od_bottom")
            .frame(egui::Frame::none().fill(C_BG).inner_margin(Margin {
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
                    ui.label(RichText::new(summary).size(11.0).color(C_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if active > 0 {
                            ui.label(
                                RichText::new(fmt_speed(total_speed))
                                    .size(11.0)
                                    .color(C_TEXT),
                            );
                            status_dot(ui, C_PRIMARY);
                        }
                    });
                });
            });

        // modals on top
        self.render_popup(ctx);
        self.render_folder_browser(ctx);
    }
}

fn open_path(p: &str) {
    let _ = std::process::Command::new("xdg-open").arg(p).spawn();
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
