//! Verify the localhost browser-extension bridge: /ping, /add, /status, CORS.

use opendownloader::bridge;
use opendownloader::engine::Engine;
use std::sync::atomic::{AtomicUsize, Ordering};

fn tmpdir(tag: &str) -> std::path::PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("od-bridge-{}-{}-{}", tag, std::process::id(), n));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn bridge_ping_add_status() {
    let cfg = tmpdir("cfg");
    let engine = Engine::new(tokio::runtime::Handle::current(), tmpdir("eng"));
    let base_port = 17377u16;
    bridge::spawn(engine.clone(), base_port, None, cfg.clone());

    // wait for bridge.json to appear
    let mut port = base_port;
    for _ in 0..100 {
        if let Ok(data) = std::fs::read(cfg.join("bridge.json")) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&data) {
                port = v.get("port").and_then(|p| p.as_u64()).unwrap_or(base_port as u64) as u16;
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(3)).build().unwrap();
    let base = format!("http://127.0.0.1:{port}");

    // /ping
    let ping: serde_json::Value = client.get(format!("{base}/ping")).send().await.unwrap().json().await.unwrap();
    assert_eq!(ping["ok"], true);
    assert_eq!(ping["app"], "opendownloader");

    // CORS preflight
    let pre = client.request(reqwest::Method::OPTIONS, format!("{base}/add")).send().await.unwrap();
    assert_eq!(pre.status(), 204);
    assert!(pre.headers().get("access-control-allow-origin").is_some());

    // /add a (will-fail) download
    let add: serde_json::Value = client
        .post(format!("{base}/add"))
        .header("content-type", "application/json")
        .header("origin", "chrome-extension://abcdef")
        .json(&serde_json::json!({"url": "http://127.0.0.1:1/nope.bin", "connections": 4}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(add["ok"], true);
    let id = add["id"].as_u64().unwrap();
    assert!(id >= 1);

    // /add rejects bad url
    let bad: serde_json::Value = client
        .post(format!("{base}/add"))
        .json(&serde_json::json!({"url": "not-a-url"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(bad["ok"], false);

    // /add rejects disallowed origin
    let forbidden = client
        .post(format!("{base}/add"))
        .header("origin", "https://evil.example.com")
        .json(&serde_json::json!({"url": "http://127.0.0.1:1/x"}))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden.status(), 403);

    // /status returns a list
    let status: serde_json::Value = client.get(format!("{base}/status")).send().await.unwrap().json().await.unwrap();
    assert!(status.is_array());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn request_queues_pending_popup() {
    let cfg = tmpdir("cfg");
    let engine = Engine::new(tokio::runtime::Handle::current(), tmpdir("eng"));
    let base_port = 17388u16;
    bridge::spawn(engine.clone(), base_port, None, cfg.clone());
    for _ in 0..100 {
        if cfg.join("bridge.json").exists() { break; }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(3)).build().unwrap();
    let base = format!("http://127.0.0.1:{base_port}");

    let resp: serde_json::Value = client
        .post(format!("{base}/request"))
        .json(&serde_json::json!({"url": "http://example.com/file.zip", "referrer": "http://example.com/", "connections": 6, "format": "audio_mp3"}))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(resp["ok"], true);

    let pending = engine.drain_pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].url, "http://example.com/file.zip");
    assert_eq!(pending[0].connections, Some(6));
    assert_eq!(pending[0].format, Some(opendownloader::engine::MediaFormat::AudioMp3));
    // /request asks the GUI to surface its window (works while hidden in the tray).
    assert!(engine.take_show_request());
    // /request does NOT auto-start a download
    assert!(engine.list().is_empty());
    // drained
    assert!(engine.drain_pending().is_empty());

    // /ignored sync + enforcement
    let ign: serde_json::Value = client
        .post(format!("{base}/ignored"))
        .json(&serde_json::json!({"add": "https://www.example.com/watch"}))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(ign["ok"], true);
    assert_eq!(ign["ignored_sites"], serde_json::json!(["example.com"]));

    let blocked = client
        .post(format!("{base}/request"))
        .json(&serde_json::json!({"url": "https://cdn.example.com/file.zip"}))
        .send().await.unwrap();
    assert_eq!(blocked.status(), 403);
    let blocked_json: serde_json::Value = blocked.json().await.unwrap();
    assert_eq!(blocked_json["ignored"], true);
    assert!(engine.drain_pending().is_empty());

    // magnet: link accepted and auto-detected as Torrent
    let mag: serde_json::Value = client
        .post(format!("{base}/request"))
        .json(&serde_json::json!({"url": "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Ubuntu"}))
        .send().await.unwrap().json().await.unwrap();
    assert_eq!(mag["ok"], true);
    let mag_pending = engine.drain_pending();
    assert_eq!(mag_pending.len(), 1);
    assert_eq!(mag_pending[0].format, Some(opendownloader::engine::MediaFormat::Torrent));
}
