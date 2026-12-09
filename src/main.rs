#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! OpenDownloader — fast, robust, multithreaded downloader for Linux and Windows.
//!
//! Native egui GUI + multithreaded segmented download engine + localhost bridge
//! for the browser extension. See `browser-extension/`.

use opendownloader::{app, bridge, engine::Engine, tray};

fn main() -> anyhow::Result<()> {
    // `--hidden` is used by the autostart entry: start straight into the tray.
    let start_hidden = std::env::args().any(|a| a == "--hidden");

    // tokio multi-thread runtime for all networking
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;

    let config_dir = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from(".")).join("opendownloader");
    std::fs::create_dir_all(&config_dir).ok();

    let port = std::env::var("OPENDOWNLOADER_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(bridge::DEFAULT_PORT);
    let token = std::env::var("OPENDOWNLOADER_TOKEN").ok().filter(|s| !s.is_empty());

    // Single instance: if already running, ask it to show its window and exit.
    // A hidden autostart launch stays quiet when the app is already up.
    if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
        if !start_hidden {
            request_show(port);
        }
        return Ok(());
    }

    let engine = {
        let _guard = rt.enter();
        Engine::new(rt.handle().clone(), config_dir.clone())
    };

    // Keep an existing autostart entry in sync (adds --hidden / current path).
    if engine.settings().auto_start {
        opendownloader::engine::apply_autostart(true);
    }

    // browser-extension bridge on 127.0.0.1
    {
        let _guard = rt.enter();
        bridge::spawn(engine.clone(), port, token.clone(), config_dir.clone());
    }

    // Tray icon first, so a hidden autostart launch knows whether the user can
    // restore the window from the panel.
    let tray = tray::start(engine.clone(), rt.handle());
    let tray_available = tray.is_available();
    if start_hidden && !tray_available {
        eprintln!("OpenDownloader: --hidden ignored (no system tray available)");
    }
    let hidden = start_hidden && tray_available;

    // GUI on the main thread; keep `rt` alive for networking
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("OpenDownloader")
        .with_inner_size([1000.0, 640.0])
        .with_min_inner_size([520.0, 320.0])
        .with_visible(!hidden)
        .with_app_id("opendownloader");
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let native_options = eframe::NativeOptions { viewport, ..Default::default() };

    let engine_for_app = engine.clone();
    let run_result = eframe::run_native(
        "OpenDownloader",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                engine_for_app,
                tray_available,
                hidden,
            )) as Box<dyn eframe::App>)
        }),
    );

    // Stop the tray service before tearing down the runtime.
    drop(tray);
    rt.shutdown_timeout(std::time::Duration::from_secs(2));
    match run_result {
        Ok(()) => Ok(()),
        Err(e) => Err(anyhow::anyhow!("GUI error: {e}")),
    }
}

/// Load the project icon (`icons/download.png`) as egui `IconData`.
fn load_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../icons/download.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width: w, height: h })
}

/// Tell an already-running instance to show + focus its window.
fn request_show(port: u16) {
    if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) {
        use std::io::Write;
        let _ = stream.write_all(b"GET /show HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n");
        let _ = stream.flush();
    }
}
