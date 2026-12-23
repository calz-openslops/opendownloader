//! Cross-platform system-tray integration.
//!
//! - **Linux:** freedesktop StatusNotifierItem via `ksni` (D-Bus, no GTK/AppIndicator deps).
//! - **Windows:** native Win32 notification-area icon via `tray-icon`.
//!
//! The tray keeps OpenDownloader discoverable while its window is hidden in
//! background mode, and exposes Show / Quit.

use std::sync::OnceLock;

/// The egui context is installed once the GUI is created. Tray callbacks use it
/// to wake the UI immediately instead of waiting for the next animation frame.
static UI_CTX: OnceLock<egui::Context> = OnceLock::new();

pub fn set_ui_context(ctx: egui::Context) {
    let _ = UI_CTX.set(ctx);
}

#[cfg(target_os = "windows")]
static WIN_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Capture the native window handle so background threads (tray & localhost bridge)
/// can unhide/restore or close a hidden Win32 window even when Windows stops delivering
/// `WM_PAINT` messages to hidden windows.
pub fn set_window_handle(_cc: &eframe::CreationContext<'_>) {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = _cc.window_handle() {
            if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                WIN_HWND.store(win32.hwnd.get(), std::sync::atomic::Ordering::SeqCst);
            }
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn wake() {
    if let Some(ctx) = UI_CTX.get() {
        ctx.request_repaint();
    }
}

/// Request an immediate egui repaint from any background thread.
pub fn wake_ui() {
    if let Some(ctx) = UI_CTX.get() {
        ctx.request_repaint();
    }
}

#[cfg(target_os = "windows")]
mod win32 {
    pub const SW_SHOWNOACTIVATE: i32 = 4;
    pub const SW_SHOW: i32 = 5;
    pub const SW_RESTORE: i32 = 9;
    pub const WM_CLOSE: u32 = 0x0010;
    pub const RDW_INVALIDATE: u32 = 0x0001;
    pub const RDW_INTERNALPAINT: u32 = 0x0002;

    #[link(name = "user32")]
    extern "system" {
        pub fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
        pub fn ShowWindowAsync(hwnd: isize, n_cmd_show: i32) -> i32;
        pub fn IsIconic(hwnd: isize) -> i32;
        pub fn IsWindowVisible(hwnd: isize) -> i32;
        pub fn BringWindowToTop(hwnd: isize) -> i32;
        pub fn SetForegroundWindow(hwnd: isize) -> i32;
        pub fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        pub fn RedrawWindow(
            hwnd: isize,
            lprc_update: *const core::ffi::c_void,
            hrgn_update: isize,
            flags: u32,
        ) -> i32;
    }
}

/// Wake and reveal the main window from any thread (tray icon, localhost bridge, etc.).
pub fn wake_show() {
    #[cfg(target_os = "windows")]
    {
        let hwnd = WIN_HWND.load(std::sync::atomic::Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let cmd = if win32::IsIconic(hwnd) != 0 {
                    win32::SW_RESTORE
                } else {
                    win32::SW_SHOW
                };
                win32::ShowWindowAsync(hwnd, cmd);
                win32::RedrawWindow(
                    hwnd,
                    core::ptr::null(),
                    0,
                    win32::RDW_INVALIDATE | win32::RDW_INTERNALPAINT,
                );
                win32::BringWindowToTop(hwnd);
                win32::SetForegroundWindow(hwnd);
            }
        }
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    wake();
}

/// Wake the main window so a tray/background Quit request is always processed immediately.
pub fn wake_quit() {
    #[cfg(target_os = "windows")]
    {
        let hwnd = WIN_HWND.load(std::sync::atomic::Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                if win32::IsWindowVisible(hwnd) == 0 {
                    // Hidden Win32 windows do not receive WM_PAINT; briefly reveal without
                    // stealing focus so winit/eframe immediately runs the close frame.
                    win32::ShowWindowAsync(hwnd, win32::SW_SHOWNOACTIVATE);
                }
                win32::PostMessageW(hwnd, win32::WM_CLOSE, 0, 0);
            }
        }
        // Fail-safe: guarantee Quit from tray always terminates even if the GL surface stalls.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            std::process::exit(0);
        });
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    wake();
}

/// Ensure the native window is restored and focused on the UI thread after unhiding.
pub fn focus_window_on_ui_thread() {
    #[cfg(target_os = "windows")]
    {
        let hwnd = WIN_HWND.load(std::sync::atomic::Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let cmd = if win32::IsIconic(hwnd) != 0 {
                    win32::SW_RESTORE
                } else {
                    win32::SW_SHOW
                };
                win32::ShowWindow(hwnd, cmd);
                win32::BringWindowToTop(hwnd);
                win32::SetForegroundWindow(hwnd);
            }
        }
    }
}

// ===========================================================================
// Linux — StatusNotifierItem via `ksni`
// ===========================================================================

#[cfg(target_os = "linux")]
mod platform {
    use super::wake;
    use crate::engine::Engine;
    use ksni::{
        menu::{MenuItem, StandardItem},
        Icon, ToolTip, Tray, TrayMethods,
    };
    use std::sync::OnceLock;
    use std::time::Duration;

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
                drop(handle.shutdown());
            }
        }
    }

    pub fn start(engine: Engine, rt: &tokio::runtime::Handle) -> TrayHandle {
        let tray = OdTray { engine };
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

    pub(super) fn decode_icon(png: &[u8]) -> Option<Icon> {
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
}

// ===========================================================================
// Windows — Win32 notification area via `tray-icon`
// ===========================================================================

#[cfg(target_os = "windows")]
mod platform {
    use crate::engine::Engine;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct TrayHandle {
        _tray: Option<TrayIcon>,
    }

    impl TrayHandle {
        pub fn is_available(&self) -> bool {
            self._tray.is_some()
        }
    }

    fn load_win_icon() -> Option<Icon> {
        let png = include_bytes!("../browser-extension/icons/icon-32.png");
        let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .ok()?
            .into_rgba8();
        let (w, h) = img.dimensions();
        Icon::from_rgba(img.into_raw(), w, h).ok()
    }

    pub fn start(engine: Engine, _rt: &tokio::runtime::Handle) -> TrayHandle {
        let Some(icon) = load_win_icon() else {
            return TrayHandle { _tray: None };
        };

        let menu = Menu::new();
        let show_item = MenuItem::new("Show OpenDownloader", true, None);
        let quit_item = MenuItem::new("Quit OpenDownloader", true, None);
        let show_id = show_item.id().clone();
        let quit_id = quit_item.id().clone();

        let _ = menu.append(&show_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let built = TrayIconBuilder::new()
            .with_tooltip("OpenDownloader")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .build();

        let Ok(tray) = built else {
            return TrayHandle { _tray: None };
        };

        let eng_menu = engine.clone();
        std::thread::spawn(move || {
            let rx = MenuEvent::receiver();
            while let Ok(ev) = rx.recv() {
                if ev.id == show_id {
                    eng_menu.request_show();
                } else if ev.id == quit_id {
                    eng_menu.request_quit();
                }
            }
        });

        std::thread::spawn(move || {
            let rx = TrayIconEvent::receiver();
            while let Ok(ev) = rx.recv() {
                match ev {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        engine.request_show();
                    }
                    _ => {}
                }
            }
        });

        TrayHandle { _tray: Some(tray) }
    }

    pub fn notify_background() {
        // Tray icon remains visible in the Windows notification area.
    }
}

// ===========================================================================
// Fallback for other platforms
// ===========================================================================

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use crate::engine::Engine;

    pub struct TrayHandle;

    impl TrayHandle {
        pub fn is_available(&self) -> bool {
            false
        }
    }

    pub fn start(_engine: Engine, _rt: &tokio::runtime::Handle) -> TrayHandle {
        TrayHandle
    }

    pub fn notify_background() {}
}

pub use platform::{notify_background, start, TrayHandle};

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::platform::decode_icon;

    #[test]
    fn decodes_icons_to_argb() {
        let png = include_bytes!("../browser-extension/icons/icon-32.png");
        let icon = decode_icon(png).expect("icon decodes");
        assert_eq!(icon.width, 32);
        assert_eq!(icon.height, 32);
        assert_eq!(icon.data.len(), 32 * 32 * 4);
    }
}
