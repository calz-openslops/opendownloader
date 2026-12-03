//! End-to-end test: serve a file over HTTP with `Range` support and verify the
//! multithreaded engine reproduces it byte-for-byte, plus single-stream fallback.

use opendownloader::engine::{AddOptions, Engine, Status};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tiny_http::{Header, Method, Response, Server};

fn tmpdir(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("od-e2e-{}-{}-{}", tag, std::process::id(), n));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Spawn a tiny HTTP server. `support_ranges` toggles 206/`Accept-Ranges`. Returns the bound port.
fn spawn_server(file: PathBuf, support_ranges: bool) -> u16 {
    let server = Server::http(("127.0.0.1", 0)).unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let len = std::fs::metadata(&file).unwrap().len();
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let method = req.method().clone();
            let range = req
                .headers()
                .iter()
                .find(|h| h.field.as_str().to_string().eq_ignore_ascii_case("range"))
                .map(|h| h.value.as_str().to_string());

            let mut hdrs = vec![
                Header::from_bytes(&b"Content-Type"[..], &b"application/octet-stream"[..]).unwrap(),
                Header::from_bytes(&b"ETag"[..], &b"\"test-etag\""[..]).unwrap(),
            ];
            if support_ranges {
                hdrs.push(Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap());
            }

            if method == Method::Head {
                hdrs.push(Header::from_bytes(&b"Content-Length"[..], len.to_string().into_bytes()).unwrap());
                let mut resp = Response::empty(200);
                for h in hdrs {
                    resp = resp.with_header(h);
                }
                let _ = req.respond(resp);
                continue;
            }
            if method != Method::Get {
                let _ = req.respond(Response::empty(405));
                continue;
            }

            let mut start = 0u64;
            let mut end = len.saturating_sub(1);
            let mut partial = false;
            if support_ranges {
                if let Some(r) = range.as_deref().and_then(|r| r.strip_prefix("bytes=")) {
                    let mut it = r.split('-');
                    let s = it.next().unwrap_or("").trim();
                    let e = it.next().unwrap_or("").trim();
                    if !s.is_empty() {
                        start = s.parse().unwrap_or(0);
                    }
                    if !e.is_empty() {
                        end = e.parse().unwrap_or(end).min(len.saturating_sub(1));
                    }
                    partial = true;
                }
            }
            if start >= len {
                let _ = req.respond(Response::empty(416));
                continue;
            }

            let count = (end - start + 1) as usize;
            let mut buf = vec![0u8; count];
            {
                let mut f = std::fs::File::open(&file).unwrap();
                f.seek(SeekFrom::Start(start)).unwrap();
                let _ = f.read(&mut buf);
            }

            let mut resp = if partial {
                hdrs.push(
                    Header::from_bytes(&b"Content-Range"[..], format!("bytes {start}-{end}/{len}").into_bytes()).unwrap(),
                );
                Response::from_data(buf).with_status_code(206)
            } else {
                Response::from_data(buf).with_status_code(200)
            };
            for h in hdrs {
                resp = resp.with_header(h);
            }
            let _ = req.respond(resp);
        }
    });
    port
}

async fn wait_done(engine: &Engine, id: u64) -> Status {
    for _ in 0..600 {
        if let Some(d) = engine.list().into_iter().find(|d| d.id == id) {
            match d.status {
                Status::Completed | Status::Failed | Status::Canceled => return d.status,
                _ => {}
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("download did not finish in time");
}

fn make_source(dir: &Path, name: &str, len: usize) -> PathBuf {
    let p = dir.join(name);
    let mut data = Vec::with_capacity(len);
    let mut x: u32 = 0x12345678;
    for _ in 0..len {
        // xorshift PRNG for deterministic pseudo-random bytes
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        data.push((x & 0xFF) as u8);
    }
    std::fs::write(&p, &data).unwrap();
    p
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chunked_download_matches_source() {
    let src_dir = tmpdir("src");
    let out_dir = tmpdir("out");
    let src = make_source(&src_dir, "payload.bin", 3 * 1024 * 1024 + 12345);
    let port = spawn_server(src.clone(), true);

    let engine = Engine::new(tokio::runtime::Handle::current(), tmpdir("cfg"));
    let id = engine.add(AddOptions {
        url: format!("http://127.0.0.1:{port}/payload.bin"),
        filename: Some("payload.bin".into()),
        dest_dir: Some(out_dir.clone()),
        connections: Some(4),
        ..Default::default()
    });

    let status = wait_done(&engine, id).await;
    assert_eq!(status, Status::Completed, "expected completed");

    let got = std::fs::read(out_dir.join("payload.bin")).unwrap();
    let want = std::fs::read(&src).unwrap();
    assert_eq!(got.len(), want.len(), "length mismatch");
    assert_eq!(got, want, "content mismatch");
    // no partials left behind
    assert!(!out_dir.join("payload.bin.part").exists());
    assert!(!out_dir.join("payload.bin.part.odlstate").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn single_stream_fallback_when_no_ranges() {
    let src_dir = tmpdir("src");
    let out_dir = tmpdir("out");
    let src = make_source(&src_dir, "no-range.bin", 1 * 1024 * 1024 + 7);
    let port = spawn_server(src.clone(), false); // server rejects/ignores Range

    let engine = Engine::new(tokio::runtime::Handle::current(), tmpdir("cfg"));
    let id = engine.add(AddOptions {
        url: format!("http://127.0.0.1:{port}/no-range.bin"),
        filename: Some("no-range.bin".into()),
        dest_dir: Some(out_dir.clone()),
        connections: Some(8),
        ..Default::default()
    });

    let status = wait_done(&engine, id).await;
    assert_eq!(status, Status::Completed);
    let got = std::fs::read(out_dir.join("no-range.bin")).unwrap();
    let want = std::fs::read(&src).unwrap();
    assert_eq!(got, want);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retry_on_404_fails_cleanly() {
    let out_dir = tmpdir("out");
    // point at a server with no matching file -> server returns 416/404-ish; use unused port to force connect error
    let engine = Engine::new(tokio::runtime::Handle::current(), tmpdir("cfg"));
    let id = engine.add(AddOptions {
        url: "http://127.0.0.1:1/definitely-not-here.bin".into(),
        dest_dir: Some(out_dir.clone()),
        ..Default::default()
    });
    let status = wait_done(&engine, id).await;
    assert_eq!(status, Status::Failed);
}

/// Server that returns 503 once for the first real (multi-byte) ranged request, then behaves.
fn spawn_flaky_server(file: PathBuf) -> u16 {
    let server = Server::http(("127.0.0.1", 0)).unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let len = std::fs::metadata(&file).unwrap().len();
    let failed_once = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            let method = req.method().clone();
            let range = req
                .headers()
                .iter()
                .find(|h| h.field.as_str().to_string().eq_ignore_ascii_case("range"))
                .map(|h| h.value.as_str().to_string());

            if method == Method::Head {
                let resp = Response::empty(200)
                    .with_header(Header::from_bytes(&b"Content-Length"[..], len.to_string().into_bytes()).unwrap())
                    .with_header(Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap());
                let _ = req.respond(resp);
                continue;
            }
            if method != Method::Get {
                let _ = req.respond(Response::empty(405));
                continue;
            }

            let mut start = 0u64;
            let mut end = len.saturating_sub(1);
            if let Some(r) = range.as_deref().and_then(|r| r.strip_prefix("bytes=")) {
                let mut it = r.split('-');
                let s = it.next().unwrap_or("").trim();
                let e = it.next().unwrap_or("").trim();
                if !s.is_empty() { start = s.parse().unwrap_or(0); }
                if !e.is_empty() { end = e.parse().unwrap_or(end).min(len.saturating_sub(1)); }
            }

            // the "bytes=0-0" probe has no `end`; only flak out real chunk requests
            let is_real_chunk = range.is_some() && !(start == 0 && end == 0);
            if is_real_chunk && !failed_once.swap(true, Ordering::SeqCst) {
                let _ = req.respond(Response::empty(503)); // transient failure
                continue;
            }

            let count = (end - start + 1) as usize;
            let mut buf = vec![0u8; count];
            {
                let mut f = std::fs::File::open(&file).unwrap();
                f.seek(SeekFrom::Start(start)).unwrap();
                let _ = f.read(&mut buf);
            }
            let resp = Response::from_data(buf)
                .with_status_code(if range.is_some() { 206 } else { 200 })
                .with_header(Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap())
                .with_header(
                    Header::from_bytes(&b"Content-Range"[..], format!("bytes {start}-{end}/{len}").into_bytes()).unwrap(),
                );
            let _ = req.respond(resp);
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn retry_recovers_from_transient_503() {
    let src_dir = tmpdir("src");
    let out_dir = tmpdir("out");
    let src = make_source(&src_dir, "flaky.bin", 2 * 1024 * 1024 + 999);
    let port = spawn_flaky_server(src.clone());

    let engine = Engine::new(tokio::runtime::Handle::current(), tmpdir("cfg"));
    let id = engine.add(AddOptions {
        url: format!("http://127.0.0.1:{port}/flaky.bin"),
        filename: Some("flaky.bin".into()),
        dest_dir: Some(out_dir.clone()),
        connections: Some(4),
        ..Default::default()
    });

    let status = wait_done(&engine, id).await;
    assert_eq!(status, Status::Completed, "should recover via retry");

    let d = engine.list().into_iter().find(|d| d.id == id).unwrap();
    assert!(d.retries_total >= 1, "expected at least one retry, got {}", d.retries_total);

    let got = std::fs::read(out_dir.join("flaky.bin")).unwrap();
    let want = std::fs::read(&src).unwrap();
    assert_eq!(got, want, "content must match after retry");
}

// quick debug appended test
