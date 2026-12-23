#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! OpenDownloader — fast, robust, multithreaded downloader for Linux and Windows.
//!
//! Native egui GUI + multithreaded segmented download engine + localhost bridge
//! for the browser extension. See `browser-extension/`.

use opendownloader::{app, bridge, engine::Engine, tray};

fn main() -> anyhow::Result<()> {
    // `--hidden` is used by the autostart entry: start straight into the tray.
    // `--restarting` is passed by in-app Restart / auto-update so the new instance
    // waits briefly for the previous process to release the bridge port.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start_hidden = args.iter().any(|a| a == "--hidden");
    let restarting = args.iter().any(|a| a == "--restarting");
    let launch_target = args.into_iter().find(|a| !a.starts_with("--"));

    // tokio multi-thread runtime for all networking
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;

    let config_dir = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from(".")).join("opendownloader");
    std::fs::create_dir_all(&config_dir).ok();

    let port = std::env::var("OPENDOWNLOADER_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(bridge::DEFAULT_PORT);
    let token = std::env::var("OPENDOWNLOADER_TOKEN").ok().filter(|s| !s.is_empty());

    if restarting {
        for _ in 0..150 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    // Single instance: if already running, forward any magnet/URL arg or ask it to show its window.
    if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
        if let Some(ref target) = launch_target {
            request_open_target(port, token.as_deref(), target);
        } else if !start_hidden {
            request_show(port);
        }
        return Ok(());
    }

    let engine = {
        let _guard = rt.enter();
        Engine::new(rt.handle().clone(), config_dir.clone())
    };

    if let Some(target) = launch_target {
        let format = if opendownloader::torrent::is_torrent_source(&target) {
            Some(opendownloader::engine::MediaFormat::Torrent)
        } else {
            None
        };
        engine.push_pending(opendownloader::engine::AddOptions {
            url: target,
            format,
            ..Default::default()
        });
    }

    // Keep an existing autostart entry in sync (adds --hidden / current path).
    if engine.settings().auto_start {
        opendownloader::engine::apply_autostart(true);
    }

    // browser-extension bridge on 127.0.0.1
    let bridge_handle = {
        let _guard = rt.enter();
        bridge::spawn(engine.clone(), port, token.clone(), config_dir.clone())
    };

    // On Unix/Linux, catch SIGTERM/SIGINT (sent during OS shutdown/reboot) so we
    // cleanly flush active `.part` + `.odlstate` + `downloads.json` before exiting.
    #[cfg(unix)]
    {
        let eng_sig = engine.clone();
        rt.spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};
            let mut sigterm = signal(SignalKind::terminate()).ok();
            let mut sigint = signal(SignalKind::interrupt()).ok();
            tokio::select! {
                _ = async {
                    if let Some(ref mut s) = sigterm { s.recv().await; } else { std::future::pending::<()>().await; }
                } => {}
                _ = async {
                    if let Some(ref mut s) = sigint { s.recv().await; } else { std::future::pending::<()>().await; }
                } => {}
            }
            eng_sig.request_quit();
        });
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

    // Free the localhost bridge port immediately so a `--restarting` instance can
    // take over without waiting, then cleanly flush all active downloads & state.
    bridge_handle.stop();
    engine.shutdown();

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

/// Forward a CLI magnet/URL/.torrent target to an already-running instance.
fn request_open_target(port: u16, token: Option<&str>, target: &str) {
    let payload = serde_json::json!({ "url": target }).to_string();
    if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) {
        use std::io::Write;
        let token_hdr = token
            .map(|t| format!("X-OpenDownloader-Token: {t}\r\n"))
            .unwrap_or_default();
        let req = format!(
            "POST /request HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n{token_hdr}Content-Length: {}\r\n\r\n{}",
            payload.len(),
            payload
        );
        let _ = stream.write_all(req.as_bytes());
        let _ = stream.flush();
    } else {
        request_show(port);
    }
}
