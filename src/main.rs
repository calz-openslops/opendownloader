//! OpenDownloader — fast, robust, multithreaded downloader for Linux.
//!
//! Native egui GUI + multithreaded segmented download engine + localhost bridge
//! for the browser extension. See `browser-extension/`.

use opendownloader::{app, bridge, engine::Engine};

fn main() -> anyhow::Result<()> {
    // tokio multi-thread runtime for all networking
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;

    let config_dir = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from(".")).join("opendownloader");
    std::fs::create_dir_all(&config_dir).ok();

    let engine = {
        let _guard = rt.enter();
        Engine::new(rt.handle().clone(), config_dir.clone())
    };

    // browser-extension bridge on 127.0.0.1
    {
        let _guard = rt.enter();
        let port = std::env::var("OPENDOWNLOADER_PORT")
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(bridge::DEFAULT_PORT);
        let token = std::env::var("OPENDOWNLOADER_TOKEN").ok().filter(|s| !s.is_empty());
        bridge::spawn(engine.clone(), port, token, config_dir.clone());
    }

    // GUI on the main thread; keep `rt` alive for networking
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenDownloader")
            .with_inner_size([1000.0, 640.0])
            .with_min_inner_size([520.0, 320.0])
            .with_app_id("opendownloader"),
        ..Default::default()
    };

    let engine_for_app = engine.clone();
    let run_result = eframe::run_native(
        "OpenDownloader",
        native_options,
        Box::new(move |_cc| Ok(Box::new(app::App::new(engine_for_app)) as Box<dyn eframe::App>)),
    );

    rt.shutdown_timeout(std::time::Duration::from_secs(2));
    match run_result {
        Ok(()) => Ok(()),
        Err(e) => Err(anyhow::anyhow!("GUI error: {e}")),
    }
}
