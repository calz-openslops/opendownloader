use crate::engine::{AddOptions, Engine};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Method, Request, Response, Server};

/// Default port for the browser-extension bridge.
pub const DEFAULT_PORT: u16 = 7377;

/// Handle to the running localhost bridge thread. Call [`BridgeHandle::stop`] on
/// shutdown/restart so the bound port is released immediately before the new
/// instance connects.
#[derive(Clone)]
pub struct BridgeHandle {
    stopping: Arc<AtomicBool>,
    server: Arc<Mutex<Option<Arc<Server>>>>,
}

impl BridgeHandle {
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        if let Some(srv) = self.server.lock().unwrap().take() {
            srv.unblock();
        }
    }
}

/// Start the localhost bridge on a background thread. Binds `127.0.0.1` only.
/// Tries `port`, then a few subsequent ports if busy. Writes `bridge.json` describing
/// the chosen port + token into `config_dir`.
pub fn spawn(engine: Engine, port: u16, token: Option<String>, config_dir: PathBuf) -> BridgeHandle {
    let engine = engine.clone();
    let handle = BridgeHandle {
        stopping: Arc::new(AtomicBool::new(false)),
        server: Arc::new(Mutex::new(None)),
    };
    let handle_bg = handle.clone();
    // Plain OS thread (NOT tokio spawn_blocking): `serve` blocks forever on
    // `incoming_requests()` and must not be tracked by tokio's runtime shutdown.
    // `engine.add` uses the engine's own stored tokio Handle.
    std::thread::spawn(move || serve(engine, port, token, config_dir, handle_bg));
    handle
}

fn serve(
    engine: Engine,
    base_port: u16,
    token: Option<String>,
    config_dir: PathBuf,
    handle: BridgeHandle,
) {
    let mut server = None;
    let mut chosen_port = base_port;
    for p in base_port..base_port.saturating_add(8) {
        match Server::http(("127.0.0.1", p)) {
            Ok(s) => {
                server = Some(Arc::new(s));
                chosen_port = p;
                break;
            }
            Err(_) => continue,
        }
    }
    let server = match server {
        Some(s) => s,
        None => {
            eprintln!("OpenDownloader: could not bind browser bridge on 127.0.0.1:{base_port}+");
            return;
        }
    };
    if handle.stopping.load(Ordering::SeqCst) {
        return;
    }
    *handle.server.lock().unwrap() = Some(server.clone());
    // report the actual bound port (covers base_port == 0 and port-in-use fallback)
    if let Some(ip) = server.server_addr().to_ip() {
        chosen_port = ip.port();
    }

    // advertise how to reach us
    let info = serde_json::json!({
        "app": "opendownloader",
        "version": env!("CARGO_PKG_VERSION"),
        "port": chosen_port,
        "token": token,
        "add_endpoint": format!("http://127.0.0.1:{chosen_port}/add"),
    });
    if let Ok(data) = serde_json::to_vec_pretty(&info) {
        let _ = crate::state::write_atomic(&config_dir.join("bridge.json"), &data);
    }

    for request in server.incoming_requests() {
        if handle.stopping.load(Ordering::SeqCst) {
            break;
        }
        handle_request(request, &engine, token.as_deref());
    }
    let _ = handle.server.lock().unwrap().take();
}

fn handle_request(mut req: Request, engine: &Engine, token: Option<&str>) {
    let method = req.method().clone();
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").to_string();

    // CORS preflight
    if method == Method::Options {
        let _ = req.respond(cors(Response::empty(204)));
        return;
    }

    // Origin check: only allow browser-extension origins and local tools.
    if let Some(origin) = header(&req, "origin") {
        if !origin_allowed(&origin) {
            let _ = req.respond(cors(json_response(403, &serde_json::json!({"ok": false, "error": "origin not allowed"}))));
            return;
        }
    }

    // Optional shared token.
    if let Some(expected) = token {
        let got = header(&req, "x-opendownloader-token").unwrap_or_default();
        if got != expected {
            let _ = req.respond(cors(json_response(401, &serde_json::json!({"ok": false, "error": "bad token"}))));
            return;
        }
    }

    match (method.clone(), path.as_str()) {
        (Method::Get, "/ping") => {
            let body = serde_json::json!({
                "ok": true,
                "app": "opendownloader",
                "version": env!("CARGO_PKG_VERSION"),
            });
            let _ = req.respond(cors(json_response(200, &body)));
        }
        (Method::Get, "/show") | (Method::Post, "/show") => {
            engine.request_show();
            let _ = req.respond(cors(json_response(200, &serde_json::json!({"ok": true}))));
        }
        (Method::Get, "/status") => {
            let list = engine.list();
            let _ = req.respond(cors(json_response(200, &serde_json::to_value(list).unwrap_or(Value::Null))));
        }
        (Method::Get, "/ignored") => {
            let body = serde_json::json!({
                "ok": true,
                "ignored_sites": engine.ignored_sites(),
            });
            let _ = req.respond(cors(json_response(200, &body)));
        }
        (Method::Post, "/ignored") => {
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            if let Some(add) = parsed.get("add").and_then(|x| x.as_str()) {
                let _ = engine.add_ignored_site(add);
            }
            if let Some(rem) = parsed.get("remove").and_then(|x| x.as_str()) {
                engine.remove_ignored_site(rem);
            }
            let resp = serde_json::json!({
                "ok": true,
                "ignored_sites": engine.ignored_sites(),
            });
            let _ = req.respond(cors(json_response(200, &resp)));
        }
        (Method::Post, "/add") => {
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            match parse_add_json(&parsed) {
                Ok(opts) => {
                    if let Some(rule) = check_ignored(engine, &opts) {
                        let _ = req.respond(cors(json_response(
                            403,
                            &serde_json::json!({
                                "ok": false,
                                "ignored": true,
                                "rule": rule,
                                "error": format!("Site is in ignored list ({rule})"),
                            }),
                        )));
                        return;
                    }
                    let id = engine.add(opts);
                    let _ = req.respond(cors(json_response(200, &serde_json::json!({"ok": true, "id": id}))));
                }
                Err(msg) => {
                    let _ = req.respond(cors(json_response(400, &serde_json::json!({"ok": false, "error": msg}))));
                }
            }
        }
        (Method::Post, "/request") => {
            // Like /add, but ask the GUI to show a "choose folder" popup instead of auto-starting.
            let mut body = String::new();
            let _ = req.as_reader().read_to_string(&mut body);
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            match parse_add_json(&parsed) {
                Ok(opts) => {
                    if let Some(rule) = check_ignored(engine, &opts) {
                        let _ = req.respond(cors(json_response(
                            403,
                            &serde_json::json!({
                                "ok": false,
                                "ignored": true,
                                "rule": rule,
                                "error": format!("Site is in ignored list ({rule})"),
                            }),
                        )));
                        return;
                    }
                    engine.push_pending(opts);
                    // Surface the window even in background mode so the
                    // "choose folder" popup is visible immediately.
                    engine.request_show();
                    let _ = req.respond(cors(json_response(200, &serde_json::json!({"ok": true}))));
                }
                Err(msg) => {
                    let _ = req.respond(cors(json_response(400, &serde_json::json!({"ok": false, "error": msg}))));
                }
            }
        }
        _ => {
            let _ = req.respond(cors(json_response(404, &serde_json::json!({"ok": false, "error": "not found"}))));
        }
    }
}

fn parse_add_json(v: &Value) -> Result<AddOptions, String> {
    let url = v
        .get("url")
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "missing 'url'".to_string())?;

    // basic scheme check: allow http(s) and magnet: links
    match reqwest::Url::parse(&url) {
        Ok(u) if matches!(u.scheme(), "http" | "https" | "magnet") => {}
        _ => return Err("only http(s) and magnet: URLs are supported".to_string()),
    }

    let filename = v.get("filename").and_then(|x| x.as_str()).map(|s| s.to_string()).filter(|s| !s.is_empty());
    let referrer = v
        .get("referrer")
        .or_else(|| v.get("referer"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
    let cookies = v.get("cookies").and_then(|x| x.as_str()).map(|s| s.to_string()).filter(|s| !s.is_empty());
    let sha256 = v.get("sha256").and_then(|x| x.as_str()).map(|s| s.to_string()).filter(|s| !s.is_empty());
    let connections = v.get("connections").and_then(|x| x.as_u64()).map(|n| n as usize);
    let dest_dir = v.get("dest_dir").and_then(|x| x.as_str()).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
    let format = v
        .get("format")
        .and_then(|x| x.as_str())
        .and_then(crate::engine::MediaFormat::from_str_opt)
        .or_else(|| {
            if crate::torrent::is_torrent_source(&url) {
                Some(crate::engine::MediaFormat::Torrent)
            } else {
                None
            }
        });

    // optional extra headers object
    let mut headers = Vec::new();
    if let Some(obj) = v.get("headers").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            if let Some(val) = val.as_str() {
                headers.push((k.clone(), val.to_string()));
            }
        }
    }

    Ok(AddOptions { url, filename, dest_dir, connections, referrer, cookies, headers, sha256, format })
}

fn check_ignored(engine: &Engine, opts: &AddOptions) -> Option<String> {
    if let Some(r) = engine.match_ignored_url(&opts.url) {
        return Some(r);
    }
    if let Some(ref referrer) = opts.referrer {
        if let Some(r) = engine.match_ignored_url(referrer) {
            return Some(r);
        }
    }
    None
}

fn origin_allowed(origin: &str) -> bool {
    origin.starts_with("chrome-extension://")
        || origin.starts_with("moz-extension://")
        || origin.starts_with("safari-web-extension://")
        || origin.starts_with("http://127.0.0.1")
        || origin.starts_with("http://localhost")
}

fn header(req: &Request, name: &str) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().to_string().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}

fn json_response(status: u16, body: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
    let data = serde_json::to_vec(body).unwrap_or_default();
    Response::from_data(data).with_status_code(status).with_header(
        Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap(),
    )
}

fn cors<R: std::io::Read>(resp: Response<R>) -> Response<R> {
    resp.with_header(Header::from_bytes(&b"Access-Control-Allow-Origin"[..], &b"*"[..]).unwrap())
        .with_header(Header::from_bytes(&b"Access-Control-Allow-Methods"[..], &b"GET, POST, OPTIONS"[..]).unwrap())
        .with_header(
            Header::from_bytes(&b"Access-Control-Allow-Headers"[..], &b"Content-Type, X-OpenDownloader-Token"[..])
                .unwrap(),
        )
}
