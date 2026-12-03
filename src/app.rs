use crate::engine::{AddOptions, DownloadSnapshot, Engine, Status};
use eframe::egui;
use eframe::egui::Color32;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

// ---- project color scheme ----
pub const C_BG: Color32 = Color32::from_rgb(0xF9, 0xF7, 0xF7); // F9F7F7
pub const C_LIGHT: Color32 = Color32::from_rgb(0xDB, 0xE2, 0xEF); // DBE2EF
pub const C_PRIMARY: Color32 = Color32::from_rgb(0x3F, 0x72, 0xAF); // 3F72AF
pub const C_DARK: Color32 = Color32::from_rgb(0x11, 0x2D, 0x4E); // 112D4E

/// Build egui visuals from the OpenDownloader palette.
pub fn theme() -> egui::Visuals {
    let mut v = egui::Visuals::light();
    v.panel_fill = C_BG;
    v.window_fill = C_BG;
    v.faint_bg_color = C_LIGHT;
    v.extreme_bg_color = C_LIGHT;
    v.window_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);
    v.override_text_color = Some(C_DARK);
    v.hyperlink_color = C_PRIMARY;
    v.selection.bg_fill = C_PRIMARY;
    v.selection.stroke = egui::Stroke::new(1.0_f32, C_DARK);

    // noninteractive (labels, separators)
    v.widgets.noninteractive.bg_fill = C_BG;
    v.widgets.noninteractive.weak_bg_fill = C_BG;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, C_DARK);

    // inactive controls
    v.widgets.inactive.bg_fill = C_LIGHT;
    v.widgets.inactive.weak_bg_fill = C_LIGHT;
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, C_LIGHT);
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, C_DARK);

    // hovered
    v.widgets.hovered.bg_fill = C_LIGHT;
    v.widgets.hovered.weak_bg_fill = C_LIGHT;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, C_DARK);

    // active / pressed
    v.widgets.active.bg_fill = C_PRIMARY;
    v.widgets.active.weak_bg_fill = C_PRIMARY;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);

    // open menus
    v.widgets.open.bg_fill = C_LIGHT;
    v.widgets.open.weak_bg_fill = C_LIGHT;
    v.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, C_PRIMARY);
    v.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, C_DARK);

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
    samples: HashMap<u64, (Instant, u64)>,
    speeds: HashMap<u64, f64>,
    show_settings: bool,
    // popup
    add_popup: Option<AddPopup>,
    pending: Vec<AddOptions>,
    folder_rx: Option<std::sync::mpsc::Receiver<Option<std::path::PathBuf>>>,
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
            samples: HashMap::new(),
            speeds: HashMap::new(),
            show_settings: false,
            add_popup: None,
            pending: Vec::new(),
            folder_rx: None,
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
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(format!("source: {}", pop.source)).weak());
                ui.separator();

                ui.label("Download link:");
                ui.add(egui::TextEdit::singleline(&mut pop.url).desired_width(f32::INFINITY).hint_text("https://…"));

                ui.label("Output filename (optional):");
                ui.add(egui::TextEdit::singleline(&mut pop.filename).desired_width(f32::INFINITY).hint_text("leave empty to use server name"));

                ui.separator();
                ui.label("Save to folder:");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut pop.dest_dir).desired_width(f32::INFINITY));
                    if ui.button("Browse…").clicked() {
                        let start_dir = if pop.dest_dir.trim().is_empty() {
                            self.default_dest()
                        } else {
                            pop.dest_dir.clone()
                        };
                        // Run the folder picker on its own thread (NOT inside egui's main
                        // thread / tokio runtime) and catch any panic so the app can't die.
                        let (tx, rx) = std::sync::mpsc::channel();
                        let ctx2 = ctx.clone();
                        std::thread::spawn(move || {
                            let chosen = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                let mut dlg = rfd::FileDialog::new().set_title("Choose download folder");
                                if !start_dir.trim().is_empty() {
                                    dlg = dlg.set_directory(start_dir);
                                }
                                dlg.pick_folder()
                            }))
                            .ok()
                            .flatten();
                            let _ = tx.send(chosen);
                            ctx2.request_repaint();
                        });
                        self.folder_rx = Some(rx);
                    }
                    if ui.button("Use default").clicked() {
                        pop.dest_dir = self.default_dest();
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Connections:");
                    ui.add(egui::DragValue::new(&mut pop.connections).range(1..=64));
                });

                ui.label("SHA-256 (optional, verify integrity):");
                ui.add(egui::TextEdit::singleline(&mut pop.sha256).desired_width(f32::INFINITY).hint_text("hex digest"));

                ui.separator();
                ui.horizontal(|ui| {
                    let can_start = !pop.url.trim().is_empty();
                    if ui.add_enabled(can_start, egui::Button::new("Start download")).clicked() {
                        start = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });

        if start {
            self.start_popup_download(&pop);
        } else if !close {
            self.add_popup = Some(pop);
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

        // pull any downloads requested from the browser bridge; show popup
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

        // apply async folder-picker result
        if let Some(rx) = &self.folder_rx {
            if let Ok(choice) = rx.try_recv() {
                if let Some(folder) = choice {
                    if let Some(pop) = &mut self.add_popup {
                        pop.dest_dir = folder.to_string_lossy().to_string();
                    }
                }
                self.folder_rx = None;
            }
        }

        // popup last (on top)
        self.render_popup(ctx);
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
