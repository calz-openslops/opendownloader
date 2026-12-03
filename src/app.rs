use crate::engine::{DownloadSnapshot, Engine, Status};
use eframe::egui;
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub struct App {
    engine: Engine,
    new_url: String,
    forced_name: String,
    extra_connections: usize,
    download_dir_edit: String,
    connections: usize,
    max_concurrent: usize,
    retry_max_attempts: u32,
    retry_base_ms: u64,
    retry_max_ms: u64,
    /// last (time, downloaded) sample per id for speed estimation
    samples: HashMap<u64, (Instant, u64)>,
    speeds: HashMap<u64, f64>,
    show_settings: bool,
}

impl App {
    pub fn new(engine: Engine) -> App {
        let s = engine.settings();
        App {
            engine,
            new_url: String::new(),
            forced_name: String::new(),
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
        }
    }

    fn add_download(&mut self) {
        let url = self.new_url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let forced = self.forced_name.trim();
        self.engine.add(crate::engine::AddOptions {
            url,
            filename: if forced.is_empty() { None } else { Some(forced.to_string()) },
            connections: Some(self.extra_connections),
            ..Default::default()
        });
        self.new_url.clear();
        self.forced_name.clear();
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

        let list = self.engine.list();
        self.update_speeds(&list);

        // ---------------- top bar ----------------
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("OpenDownloader").strong().size(18.0));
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
                if ui.button("Add").clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    self.add_download();
                }
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.forced_name)
                        .hint_text("optional output filename")
                        .desired_width(220.0),
                );
                ui.label("connections:");
                ui.add(egui::DragValue::new(&mut self.extra_connections).range(1..=64));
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
                        self.engine.set_download_dir(std::path::PathBuf::from(self.download_dir_edit.trim()));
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
                    ui.label("No downloads yet. Paste a link above or use the browser extension.");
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
    }
}

fn draw_download(ui: &mut egui::Ui, d: &DownloadSnapshot, speed: f64, engine: &Engine) {
    ui.horizontal(|ui| {
        // status dot
        let color = match d.status {
            Status::Completed => egui::Color32::from_rgb(80, 200, 120),
            Status::Failed => egui::Color32::from_rgb(220, 80, 80),
            Status::Paused => egui::Color32::from_rgb(220, 180, 60),
            Status::Canceled => egui::Color32::GRAY,
            Status::Downloading | Status::Probing | Status::Queued => egui::Color32::from_rgb(90, 160, 240),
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
            let bar = egui::ProgressBar::new(frac).desired_width(ui.available_width().max(120.0));
            ui.add(bar);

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
                    ui.label(egui::RichText::new(format!("· {err}")).color(egui::Color32::from_rgb(220, 120, 120)));
                }
                if !d.dest_path.is_empty() {
                    ui.label(egui::RichText::new(format!("· {}", d.dest_path)).weak());
                }
            });

            // controls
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
