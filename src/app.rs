use crate::engine::{AddOptions, DownloadSnapshot, Engine, Status};
use eframe::egui;
use eframe::egui::Color32;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

// ---- dark theme, 3-color palette (matches logo) ----
pub const C_BG: Color32 = Color32::from_rgb(0x07, 0x1B, 0x2B); // 071B2B dark navy background
pub const C_LIGHT: Color32 = Color32::from_rgb(0xEF, 0xE8, 0xDD); // EFE8DD cream text
pub const C_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0x57, 0x22); // FF5722 orange accent
// alias kept for readability; dark text on orange
pub const C_DARK: Color32 = C_BG;

/// Build egui visuals: dark mode + 3-color palette.
/// `C_BG` background, `C_LIGHT` text, `C_PRIMARY` orange accent (title + progress + active).
pub fn theme() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = C_BG;
    v.window_fill = C_BG;
    v.faint_bg_color = C_BG;
    v.extreme_bg_color = C_BG;
    v.window_stroke = egui::Stroke::new(1.0_f32, C_PRIMARY);
    v.override_text_color = Some(C_LIGHT);
    v.hyperlink_color = C_PRIMARY;
    // progress bar + selection = orange
    v.selection.bg_fill = C_PRIMARY;
    v.selection.stroke = egui::Stroke::new(1.0_f32, C_LIGHT);

    v.widgets.noninteractive.bg_fill = C_BG;
    v.widgets.noninteractive.weak_bg_fill = C_BG;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);

    v.widgets.inactive.bg_fill = C_BG;
    v.widgets.inactive.weak_bg_fill = C_BG;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);

    v.widgets.hovered.bg_fill = C_BG;
    v.widgets.hovered.weak_bg_fill = C_BG;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);

    v.widgets.active.bg_fill = C_PRIMARY;
    v.widgets.active.weak_bg_fill = C_PRIMARY;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);

    v.widgets.open.bg_fill = C_BG;
    v.widgets.open.weak_bg_fill = C_BG;
    v.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);

    v
}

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

#[derive(Clone)]
struct FolderBrowser {
    current: PathBuf,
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
    let mut out = vec![SubDir { name: "/ (root)".into(), path: PathBuf::from("/") }];
    if let Some(h) = dirs::home_dir() {
        out.push(SubDir { name: "Home".into(), path: h });
    }
    if let Some(d) = dirs::download_dir() {
        out.push(SubDir { name: "Downloads".into(), path: d });
    }
    for base in ["/mnt", "/media", "/run/media"] {
        let b = PathBuf::from(base);
        if b.is_dir() {
            out.push(SubDir { name: base.into(), path: b.clone() });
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
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, engine: Engine) -> App {
        cc.egui_ctx.set_visuals(theme());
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
        }
    }

    fn default_dest(&self) -> String {
        self.engine.settings().download_dir.to_string_lossy().to_string()
    }

    fn open_popup(&mut self, url: String, source: &'static str) {
        self.open_popup_opts(AddOptions { url, ..Default::default() }, source);
    }

    fn open_popup_opts(&mut self, o: AddOptions, source: &'static str) {
        let connections = o.connections.unwrap_or(self.extra_connections);
        let dest_dir = o.dest_dir.map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| self.default_dest());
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
            filename: if forced.is_empty() { None } else { Some(forced.to_string()) },
            dest_dir: Some(PathBuf::from(p.dest_dir.trim())),
            connections: Some(p.connections),
            referrer: p.referrer.clone(),
            cookies: p.cookies.clone(),
            headers: p.headers.clone(),
            sha256: { let s = p.sha256.trim(); if s.is_empty() { None } else { Some(s.to_string()) } },
        });
    }

    fn render_popup(&mut self, ctx: &egui::Context) {
        if self.add_popup.is_none() {
            return;
        }
        let mut pop = self.add_popup.take().unwrap();
        let mut start = false;
        let mut close = false;

        egui::Window::new("Add download")
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(440.0)
            .max_width(520.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(format!("Source: {}", pop.source)).weak());
                ui.separator();
                ui.add_space(4.0);

                ui.label(egui::RichText::new("Download link").strong());
                ui.add(egui::TextEdit::singleline(&mut pop.url).desired_width(f32::INFINITY).hint_text("https://…"));
                ui.add_space(4.0);

                ui.label(egui::RichText::new("Output filename").strong());
                ui.label(egui::RichText::new("optional — leave empty to use the server's name").weak().small());
                ui.add(egui::TextEdit::singleline(&mut pop.filename).desired_width(f32::INFINITY));
                ui.add_space(4.0);

                ui.separator();
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Save to folder").strong());
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut pop.dest_dir).desired_width(f32::INFINITY));
                    if ui.button("Browse…").clicked() {
                        let start = if pop.dest_dir.trim().is_empty() { self.default_dest() } else { pop.dest_dir.clone() };
                        let cur = if std::path::Path::new(start.trim()).is_dir() {
                            PathBuf::from(start.trim())
                        } else {
                            dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
                        };
                        self.folder_browser = Some(FolderBrowser { current: cur });
                    }
                    if ui.button("Use default").clicked() {
                        pop.dest_dir = self.default_dest();
                    }
                });
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label("Connections:");
                    ui.add(egui::DragValue::new(&mut pop.connections).range(1..=64));
                });
                ui.add_space(4.0);

                ui.label(egui::RichText::new("SHA-256").strong());
                ui.label(egui::RichText::new("optional integrity check").weak().small());
                ui.add(egui::TextEdit::singleline(&mut pop.sha256).desired_width(f32::INFINITY).hint_text("hex digest"));
                ui.add_space(4.0);

                ui.separator();
                ui.add_space(4.0);
                let can_start = !pop.url.trim().is_empty();
                let w = ui.available_width().max(120.0);
                ui.vertical_centered(|ui| {
                    ui.add_enabled_ui(can_start, |ui| {
                        if ui
                            .add_sized([w, 28.0], egui::Button::new(egui::RichText::new("Start download").strong()))
                            .clicked()
                        {
                            start = true;
                        }
                    });
                });
                if ui.add_sized([w, 26.0], egui::Button::new("Cancel")).clicked() {
                    close = true;
                }
                ui.add_space(2.0);
            });

        if start {
            self.start_popup_download(&pop);
        } else if !close {
            self.add_popup = Some(pop);
        }
    }

    fn render_folder_browser(&mut self, ctx: &egui::Context) {
        if self.folder_browser.is_none() {
            return;
        }
        let mut fb = self.folder_browser.take().unwrap();
        let mut choose = false;
        let mut close = false;

        egui::Window::new("Choose download folder")
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(440.0)
            .max_width(520.0)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Current folder").strong());
                ui.label(egui::RichText::new(fb.current.to_string_lossy().to_string()).monospace());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Up").clicked() {
                        if let Some(p) = fb.current.parent() {
                            fb.current = p.to_path_buf();
                        }
                    }
                    if ui.button("Root /").clicked() {
                        fb.current = PathBuf::from("/");
                    }
                    if ui.button("Home").clicked() {
                        if let Some(h) = dirs::home_dir() {
                            fb.current = h;
                        }
                    }
                    if ui.button("Downloads").clicked() {
                        if let Some(d) = dirs::download_dir() {
                            fb.current = d;
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(420.0).auto_shrink([false, false]).show(ui, |ui| {
                    // mounted drives / external volumes
                    ui.label(egui::RichText::new("Drives & mounts").strong());
                    for m in list_mounts() {
                        if ui.selectable_label(false, format!("💾 {}", m.name)).clicked() {
                            fb.current = m.path;
                        }
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("Folders").strong());
                    let subs = list_subdirs(&fb.current);
                    if subs.is_empty() {
                        ui.label(egui::RichText::new("(no subfolders)").weak());
                    }
                    for sub in subs {
                        if ui.selectable_label(false, format!("📁 {}", sub.name)).clicked() {
                            fb.current = sub.path;
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(egui::RichText::new("Select this folder").strong()).clicked() {
                        choose = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });

        if choose {
            if let Some(pop) = &mut self.add_popup {
                pop.dest_dir = fb.current.to_string_lossy().to_string();
            }
        } else if !close {
            self.folder_browser = Some(fb);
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
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(120));
        // enforce dark theme + our visuals every frame
        ctx.set_theme(egui::Theme::Dark);
        ctx.set_visuals(theme());

        // ---- run-in-background: cancel close + hide, keep downloads + bridge alive ----
        if self.engine.settings().run_background && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        // restore window on request (e.g. `/show` or single-instance relaunch)
        if self.engine.take_show_request() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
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

        // ---------------- top bar ----------------
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("OpenDownloader").strong().size(18.0).color(C_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(if self.show_settings { "Hide settings" } else { "Settings" }).clicked() {
                        self.show_settings = !self.show_settings;
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.new_url)
                        .hint_text("Paste a download link (http/https)…")
                        .desired_width(f32::INFINITY),
                );
                let pressed_enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Add…").clicked() || pressed_enter {
                    let url = self.new_url.trim().to_string();
                    if !url.is_empty() {
                        self.open_popup(url, "pasted link");
                        self.new_url.clear();
                    }
                }
            });
            ui.add_space(4.0);
        });

        // ---------------- settings ----------------
        if self.show_settings {
            egui::TopBottomPanel::top("settings").show(ctx, |ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Download folder:");
                    ui.add(egui::TextEdit::singleline(&mut self.download_dir_edit).desired_width(f32::INFINITY));
                    if ui.button("Apply").clicked() {
                        self.engine.set_download_dir(PathBuf::from(self.download_dir_edit.trim()));
                    }
                    if ui.button("Open").clicked() {
                        open_path(&self.download_dir_edit);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Default connections per file:");
                    if ui.add(egui::DragValue::new(&mut self.connections).range(1..=64)).changed() {
                        self.engine.set_connections(self.connections);
                    }
                    ui.separator();
                    ui.label("Max simultaneous downloads:");
                    if ui.add(egui::DragValue::new(&mut self.max_concurrent).range(1..=32)).changed() {
                        self.engine.set_max_concurrent(self.max_concurrent);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Retry max attempts (0 = forever):");
                    ui.add(egui::DragValue::new(&mut self.retry_max_attempts).range(0..=100));
                    ui.label("backoff base ms:");
                    ui.add(egui::DragValue::new(&mut self.retry_base_ms).range(50..=60_000));
                    ui.label("backoff max ms:");
                    ui.add(egui::DragValue::new(&mut self.retry_max_ms).range(50..=300_000));
                    if ui.button("Apply retry").clicked() {
                        self.engine.set_retry(self.retry_max_attempts, self.retry_base_ms, self.retry_max_ms);
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut self.auto_start, "Start on login (auto-startup)").changed() {
                        self.engine.set_auto_start(self.auto_start);
                    }
                    if ui.checkbox(&mut self.run_background, "Run in background (keep active when window closed)").changed() {
                        self.engine.set_run_background(self.run_background);
                    }
                });
                ui.separator();
                if ui.button("Clear finished").clicked() {
                    self.engine.clear_finished();
                }
                ui.separator();
            });
        }

        // ---------------- list ----------------
        egui::CentralPanel::default().show(ctx, |ui| {
            if list.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label("No downloads yet. Paste a link above (Add…) or use the browser extension.");
                });
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for d in &list {
                    draw_download(ui, d, self.speeds.get(&d.id).copied().unwrap_or(0.0), &self.engine);
                    ui.separator();
                }
            });
        });

        // ---------------- bottom summary ----------------
        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            ui.add_space(2.0);
            let active = list.iter().filter(|d| d.status.is_active()).count();
            let total_speed: f64 = self.speeds.values().sum();
            let done = list.iter().filter(|d| d.status == Status::Completed).count();
            ui.horizontal(|ui| {
                ui.label(format!("{} downloads · {} active · {} done", list.len(), active, done));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{} total speed", fmt_speed(total_speed)));
                });
            });
            ui.add_space(2.0);
        });

        // popups on top
        self.render_popup(ctx);
        self.render_folder_browser(ctx);
    }
}

fn draw_download(ui: &mut egui::Ui, d: &DownloadSnapshot, speed: f64, engine: &Engine) {
    ui.horizontal(|ui| {
        let color = match d.status {
            Status::Completed => Color32::from_rgb(80, 200, 120),
            Status::Failed => Color32::from_rgb(220, 90, 90),
            Status::Paused => Color32::from_rgb(230, 180, 70),
            Status::Canceled => Color32::GRAY,
            Status::Downloading | Status::Probing | Status::Queued => C_PRIMARY,
        };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, color);

        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&d.filename).strong());
                ui.label(egui::RichText::new(format!("[{}]", d.status.as_str())).weak());
                if d.retries_total > 0 {
                    ui.label(egui::RichText::new(format!("· retried {}×", d.retries_total)).weak());
                }
            });

            let total = d.total_size.unwrap_or(0);
            let frac = if total > 0 { (d.downloaded as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            ui.add(egui::ProgressBar::new(frac).desired_width(ui.available_width().max(120.0)));

            ui.horizontal(|ui| {
                let size_txt = match d.total_size {
                    Some(t) => format!("{} / {}", fmt_size(d.downloaded), fmt_size(t)),
                    None => fmt_size(d.downloaded),
                };
                ui.label(size_txt);
                if d.status.is_active() {
                    ui.label(format!("· {}", fmt_speed(speed)));
                }
                ui.label(format!("· {} conn", d.connections));
                if let Some(err) = &d.error {
                    ui.label(egui::RichText::new(format!("· {err}")).color(Color32::from_rgb(200, 90, 90)));
                }
                if !d.dest_path.is_empty() {
                    ui.label(egui::RichText::new(format!("· {}", d.dest_path)).weak());
                }
            });

            ui.horizontal(|ui| {
                match d.status {
                    Status::Downloading | Status::Probing | Status::Queued => {
                        if ui.small_button("Pause").clicked() {
                            engine.pause(d.id);
                        }
                        if ui.small_button("Cancel").clicked() {
                            engine.cancel(d.id);
                        }
                    }
                    Status::Paused => {
                        if ui.small_button("Resume").clicked() {
                            engine.resume(d.id);
                        }
                        if ui.small_button("Cancel").clicked() {
                            engine.cancel(d.id);
                        }
                    }
                    Status::Failed => {
                        if ui.small_button("Retry").clicked() {
                            engine.retry(d.id);
                        }
                    }
                    _ => {}
                }
                if d.status == Status::Completed && !d.dest_path.is_empty() {
                    if ui.small_button("Open file").clicked() {
                        open_path(&d.dest_path);
                    }
                    if ui.small_button("Open folder").clicked() {
                        if let Some(parent) = std::path::Path::new(&d.dest_path).parent() {
                            open_path(&parent.to_string_lossy());
                        }
                    }
                }
                if ui.small_button("Remove").clicked() {
                    engine.remove(d.id);
                }
            });
        });
    });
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
