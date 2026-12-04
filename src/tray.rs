//! System-tray integration (freedesktop StatusNotifierItem).
//!
//! Implemented with `ksni`, which talks to the desktop over D-Bus and needs no
//! GTK/AppIndicator C libraries. The tray keeps OpenDownloader discoverable
//! while its window is hidden in background mode, and exposes Show / Quit.

use crate::engine::Engine;
use ksni::{
    menu::{MenuItem, StandardItem},
    Icon, ToolTip, Tray, TrayMethods,
};
use std::sync::OnceLock;
use std::time::Duration;

/// The egui context is installed once the GUI is created. Tray callbacks use it
/// to wake the UI immediately instead of waiting for the next animation frame.
static UI_CTX: OnceLock<egui::Context> = OnceLock::new();

pub fn set_ui_context(ctx: egui::Context) {
    let _ = UI_CTX.set(ctx);
}

fn wake() {
    if let Some(ctx) = UI_CTX.get() {
        ctx.request_repaint();
    }
}

struct OdTray {
    engine: Engine,
}

impl OdTray {
    fn show(&self) {
        self.engine.request_show();
        wake();
    }

    fn quit(&self) {
        self.engine.request_quit();
        wake();
    }
}

impl Tray for OdTray {
    fn id(&self) -> String {
        "opendownloader".into()
    }

    fn title(&self) -> String {
        "OpenDownloader".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        tray_icons().to_vec()
    }

    fn tool_tip(&self) -> ToolTip {
        let active = self.engine.list().iter().filter(|d| d.status.is_active()).count();
        let description = if active > 0 {
            format!("{active} active download{}", if active == 1 { "" } else { "s" })
        } else {
            "Running in the background — waiting for downloads".to_string()
        };
        ToolTip {
            icon_name: "opendownloader".into(),
            icon_pixmap: tray_icons().to_vec(),
            title: "OpenDownloader".into(),
            description,
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let list = self.engine.list();
        let active = list.iter().filter(|d| d.status.is_active()).count();
        let summary = if active > 0 {
            format!("{active} active download{}", if active == 1 { "" } else { "s" })
        } else if list.is_empty() {
            "Idle — waiting for downloads".to_string()
        } else {
            format!("{} item{}", list.len(), if list.len() == 1 { "" } else { "s" })
        };
        vec![
            StandardItem {
                label: summary,
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Show OpenDownloader".into(),
                activate: Box::new(|this: &mut OdTray| this.show()),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit OpenDownloader".into(),
                activate: Box::new(|this: &mut OdTray| this.quit()),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.show();
    }
}

/// Owns the tray service for the lifetime of the app.
pub struct TrayHandle {
    available: bool,
    handle: Option<ksni::Handle<OdTray>>,
}

impl TrayHandle {
    /// True when a StatusNotifierItem was successfully registered. When false,
    /// the app must not hide its window on close (the user could not restore it).
    pub fn is_available(&self) -> bool {
        self.available
    }

    fn unavailable() -> Self {
        Self {
            available: false,
            handle: None,
        }
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            // Sends the shutdown request; we do not need to await it here.
            drop(handle.shutdown());
        }
    }
}

/// Register the tray icon. Never panics: if D-Bus or the StatusNotifierWatcher
/// is missing, `is_available()` returns false and the app keeps a normal
/// close-to-quit window.
pub fn start(engine: Engine, rt: &tokio::runtime::Handle) -> TrayHandle {
    let tray = OdTray { engine };
    // `assume_sni_available` keeps the icon registered even when the app starts
    // before the desktop panel (common at login) and reconnects if the panel
    // restarts. The timeout stops a broken D-Bus socket from blocking startup.
    let spawned = rt.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(5),
            tray.assume_sni_available(true).spawn(),
        )
        .await
    });
    match spawned {
        Ok(Ok(handle)) => TrayHandle {
            available: true,
            handle: Some(handle),
        },
        Ok(Err(e)) => {
            eprintln!("OpenDownloader: system tray unavailable: {e}");
            TrayHandle::unavailable()
        }
        Err(_) => {
            eprintln!("OpenDownloader: system tray registration timed out");
            TrayHandle::unavailable()
        }
    }
}

/// Best-effort desktop notification shown the first time the window hides.
/// Silently does nothing when `notify-send` is not installed.
pub fn notify_background() {
    let _ = std::process::Command::new("notify-send")
        .args([
            "--app-name=OpenDownloader",
            "--icon=opendownloader",
            "OpenDownloader is still running",
            "Downloads and browser handoff stay active. Click the tray icon to reopen.",
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn tray_icons() -> &'static [Icon] {
    static ICONS: OnceLock<Vec<Icon>> = OnceLock::new();
    ICONS.get_or_init(|| {
        [
            include_bytes!("../browser-extension/icons/icon-16.png").as_slice(),
            include_bytes!("../browser-extension/icons/icon-32.png").as_slice(),
            include_bytes!("../browser-extension/icons/icon-48.png").as_slice(),
            include_bytes!("../icons/download.png").as_slice(),
            include_bytes!("../browser-extension/icons/icon-128.png").as_slice(),
        ]
        .iter()
        .filter_map(|png| decode_icon(png))
        .collect()
    })
}

fn decode_icon(png: &[u8]) -> Option<Icon> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let (width, height) = img.dimensions();
    let mut data = img.into_raw();
    // StatusNotifierItem expects ARGB32 in network byte order.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    Some(Icon {
        width: width as i32,
        height: height as i32,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::decode_icon;

    #[test]
    fn decodes_icons_to_argb() {
        let png = include_bytes!("../browser-extension/icons/icon-32.png");
        let icon = decode_icon(png).expect("icon decodes");
        assert_eq!(icon.width, 32);
        assert_eq!(icon.height, 32);
        assert_eq!(icon.data.len(), 32 * 32 * 4);
    }
}
