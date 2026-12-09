use crate::engine::{now_unix, Inner, CONTROL_CANCEL, CONTROL_PAUSE};
use crate::error::DownloadError;
use crate::retry::RetryPolicy;
use crate::state::{self, Chunk, DownloadState};
use futures::StreamExt;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_RANGE, RANGE};
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MIN_CHUNK: u64 = 256 * 1024; // 256 KiB minimum chunk
const STATE_FLUSH_EVERY: u64 = 4 * 1024 * 1024; // persist progress at least every 4 MiB

/// Shared, clonable download context. All fields are owned or `Arc`.
#[derive(Clone)]
struct Ctx {
    inner: Arc<Inner>,
    id: u64,
    control: Arc<AtomicU8>,
    client: reqwest::Client,
    extra_headers: HeaderMap,
    policy: RetryPolicy,
    part_path: PathBuf,
    state_path: PathBuf,
    url: String,
    final_url: String,
    filename: String,
    dest_path: PathBuf,
    total_size: Option<u64>,
    accept_ranges: bool,
    etag: Option<String>,
    last_modified: Option<String>,
    sha256_expected: Option<String>,
    connections: usize,
}

/// Run a single download to completion (or pause/cancel/failure). Never panics on network errors.
pub(crate) async fn execute(inner: Arc<Inner>, id: u64) {
    // bound concurrency across simultaneous downloads
    let _permit = inner.permits.clone().acquire_owned().await;
    let control = match inner.control_for(id) {
        Some(c) => c,
        None => return,
    };

    crate::engine::set_status(&inner, id, crate::engine::Status::Probing);

    let snap = match inner.snapshot(id) {
        Some(s) => s,
        None => return,
    };

    let url = snap.url.clone();
    let policy = inner.retry_policy();
    let connections = snap.connections.max(1);
    let extra_headers = build_extra_headers(&snap);

    let download_dir = snap.dest_dir.clone();
    if let Err(e) = std::fs::create_dir_all(&download_dir) {
        fail(&inner, id, format!("cannot create download directory: {e}"));
        return;
    }

    // ---- resume from an existing sidecar if present ----
    let resume_state = find_resume_state(&download_dir, &url);

    let forced_name = snap.forced_name.clone().filter(|s| !s.trim().is_empty());
    let filename = forced_name
        .clone()
        .or_else(|| resume_state.as_ref().map(|s| s.filename.clone()))
        .unwrap_or_else(|| "download".to_string());

    let (mut part_path, mut dest_path, mut state_path);
    if let Some(st) = &resume_state {
        part_path = PathBuf::from(&st.part_path);
        dest_path = PathBuf::from(&st.dest_path);
        state_path = state::state_path_for(&part_path);
    } else {
        dest_path = crate::filename::unique_path(&download_dir, &filename);
        part_path = part_with_suffix(&dest_path);
        state_path = state::state_path_for(&part_path);
    }

    // total size + range support (reuse persisted on resume)
    let probe = match resume_state.as_ref() {
        Some(st) => crate::http::Probe {
            total_size: st.total_size,
            accept_ranges: st.accept_ranges,
            etag: st.etag.clone(),
            last_modified: st.last_modified.clone(),
            suggested_filename: Some(st.filename.clone()),
            content_type: None,
            final_url: reqwest::Url::parse(st.final_url.as_deref().unwrap_or(&st.url))
                .unwrap_or_else(|_| reqwest::Url::parse("http://localhost").unwrap()),
        },
        None => match crate::http::probe(&inner.client, &url, &extra_headers).await {
            Ok(p) => p,
            Err(e) => {
                fail(&inner, id, e.to_string());
                return;
            }
        },
    };

    // refine filename from server suggestion if user didn't force one and we're not resuming
    if resume_state.is_none() && forced_name.is_none() {
        if let Some(sug) = probe.suggested_filename.as_deref().map(crate::filename::sanitize) {
            if !sug.is_empty() && sug != "download" {
                dest_path = crate::filename::unique_path(&download_dir, &sug);
                part_path = part_with_suffix(&dest_path);
                state_path = state::state_path_for(&part_path);
            }
        }
    }

    let final_filename = dest_path.file_name().and_then(|s| s.to_str()).unwrap_or("download").to_string();

    crate::engine::update(&inner, id, |d| {
        d.filename = final_filename.clone();
        d.total_size = probe.total_size;
        d.dest_path = dest_path.to_string_lossy().to_string();
        d.status = crate::engine::Status::Downloading;
    });

    let ctx = Ctx {
        inner: inner.clone(),
        id,
        control,
        client: inner.client.clone(),
        extra_headers,
        policy,
        part_path: part_path.clone(),
        state_path: state_path.clone(),
        url,
        final_url: probe.final_url.to_string(),
        filename: final_filename,
        dest_path: dest_path.clone(),
        total_size: probe.total_size,
        accept_ranges: probe.accept_ranges,
        etag: probe.etag.clone(),
        last_modified: probe.last_modified.clone(),
        sha256_expected: snap.sha256.clone(),
        connections,
    };

    // choose mode
    let use_chunked = ctx.accept_ranges && ctx.total_size.map(|t| t > MIN_CHUNK).unwrap_or(false);

    let result = if use_chunked {
        match run_chunked(&ctx, resume_state.as_ref()).await {
            Ok(()) => Ok(()),
            Err(DownloadError::RangeNotSupported) => {
                // server lied about ranges -> restart cleanly single-stream
                let _ = std::fs::remove_file(&ctx.part_path);
                let _ = std::fs::remove_file(&ctx.state_path);
                crate::engine::update(&inner, id, |d| d.downloaded = 0);
                run_single(&ctx, false).await
            }
            Err(e) => Err(e),
        }
    } else {
        run_single(&ctx, true).await
    };

    match result {
        Ok(()) => finish_ok(&ctx).await,
        Err(DownloadError::Paused) => crate::engine::set_status(&inner, id, crate::engine::Status::Paused),
        Err(DownloadError::Canceled) => {
            let _ = std::fs::remove_file(&ctx.part_path);
            let _ = std::fs::remove_file(&ctx.state_path);
            crate::engine::set_status(&inner, id, crate::engine::Status::Canceled);
        }
        Err(e) => fail(&inner, id, e.to_string()),
    }
}

async fn finish_ok(ctx: &Ctx) {
    // verify size
    if let Some(total) = ctx.total_size {
        let got = file_len(&ctx.part_path);
        if got != total {
            fail(&ctx.inner, ctx.id, DownloadError::SizeMismatch { got, expected: total }.to_string());
            return;
        }
    }
    // verify checksum
    if let Some(expected) = &ctx.sha256_expected {
        match sha256_file(&ctx.part_path) {
            Ok(actual) if actual.eq_ignore_ascii_case(expected) => {}
            Ok(actual) => {
                fail(&ctx.inner, ctx.id, format!("{}: expected {expected}, got {actual}", DownloadError::Checksum));
                return;
            }
            Err(e) => {
                fail(&ctx.inner, ctx.id, format!("could not read file for checksum: {e}"));
                return;
            }
        }
    }
    // flush data to disk, then atomic publish
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&ctx.part_path) {
        let _ = f.sync_all();
    }
    if let Err(e) = std::fs::rename(&ctx.part_path, &ctx.dest_path) {
        fail(&ctx.inner, ctx.id, format!("could not move file into place: {e}"));
        return;
    }
    let _ = std::fs::remove_file(&ctx.state_path);
    let dest = ctx.dest_path.clone();
    let total = ctx.total_size;
    crate::engine::update(&ctx.inner, ctx.id, |d| {
        d.status = crate::engine::Status::Completed;
        d.downloaded = total.unwrap_or_else(|| file_len(&dest));
        d.finished_unix = Some(now_unix());
        d.speed_bps = 0.0;
    });
}

fn fail(inner: &Arc<Inner>, id: u64, msg: String) {
    crate::engine::update(inner, id, |d| {
        d.status = crate::engine::Status::Failed;
        d.error = Some(msg);
        d.speed_bps = 0.0;
    });
}

// ---------------------------------------------------------------- chunked

async fn run_chunked(ctx: &Ctx, resume: Option<&DownloadState>) -> Result<(), DownloadError> {
    let total = ctx.total_size.unwrap_or(0);
    let connections = ctx.connections.max(1);

    let chunks: Vec<Chunk> = match resume {
        Some(st) if st.mode == "chunked" && st.total_size == Some(total) && !st.chunks.is_empty() => st.chunks.clone(),
        _ => state::plan_chunks(total, connections, MIN_CHUNK),
    };

    // ensure part file exists and is pre-allocated to full size
    {
        let f = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(&ctx.part_path)
            .map_err(|e| DownloadError::Io(e.to_string()))?;
        f.set_len(total).map_err(|e| DownloadError::Io(e.to_string()))?;
    }

    let downloaded = Arc::new(AtomicU64::new(chunks.iter().map(|c| c.done).sum()));
    let retries = Arc::new(AtomicU64::new(resume.map(|s| s.retries_total).unwrap_or(0)));
    let shared = Arc::new(Mutex::new(chunks.clone()));
    let queue = Arc::new(Mutex::new(
        chunks.iter().enumerate().filter(|(_, c)| !c.complete()).map(|(i, _)| i).collect::<VecDeque<usize>>(),
    ));

    crate::engine::update(&ctx.inner, ctx.id, |d| d.downloaded = downloaded.load(Ordering::Relaxed));
    persist(ctx, "chunked", &shared.lock().unwrap(), retries.load(Ordering::Relaxed), 0);

    let mut workers = Vec::new();
    for _ in 0..connections {
        let ctx = ctx.clone();
        let queue = queue.clone();
        let shared = shared.clone();
        let downloaded = downloaded.clone();
        let retries = retries.clone();
        workers.push(tokio::spawn(async move { chunk_worker(ctx, queue, shared, downloaded, retries).await }));
    }

    let results = futures::future::join_all(workers).await;
    persist(ctx, "chunked", &shared.lock().unwrap(), retries.load(Ordering::Relaxed), 0);

    let mut err: Option<DownloadError> = None;
    for r in results {
        match r {
            Ok(Ok(())) => {}
            Ok(Err(e)) => err = prefer_error(err, e),
            Err(join) => err = prefer_error(err, DownloadError::Request(format!("worker task failed: {join}"))),
        }
    }
    if let Some(e) = err {
        return Err(e);
    }
    let chunks = shared.lock().unwrap();
    if chunks.iter().all(|c| c.complete()) {
        Ok(())
    } else {
        Err(DownloadError::Truncated { got: downloaded.load(Ordering::Relaxed), expected: total })
    }
}

fn prefer_error(cur: Option<DownloadError>, new: DownloadError) -> Option<DownloadError> {
    fn rank(e: &DownloadError) -> u8 {
        match e {
            DownloadError::Canceled => 3,
            DownloadError::Paused => 2,
            DownloadError::RangeNotSupported => 1,
            _ => 0,
        }
    }
    match cur {
        Some(c) if rank(&c) >= rank(&new) => Some(c),
        _ => Some(new),
    }
}

async fn chunk_worker(
    ctx: Ctx,
    queue: Arc<Mutex<VecDeque<usize>>>,
    shared: Arc<Mutex<Vec<Chunk>>>,
    downloaded: Arc<AtomicU64>,
    retries: Arc<AtomicU64>,
) -> Result<(), DownloadError> {
    loop {
        check_control(&ctx.control)?;
        let idx = queue.lock().unwrap().pop_front();
        let idx = match idx {
            Some(i) => i,
            None => return Ok(()),
        };
        download_chunk(&ctx, idx, &shared, &downloaded, &retries).await?;
    }
}

async fn download_chunk(
    ctx: &Ctx,
    idx: usize,
    shared: &Arc<Mutex<Vec<Chunk>>>,
    downloaded: &Arc<AtomicU64>,
    retries: &Arc<AtomicU64>,
) -> Result<(), DownloadError> {
    let mut attempt = 0u32;
    loop {
        check_control(&ctx.control)?;
        attempt += 1;
        match attempt_chunk(ctx, idx, shared, downloaded, retries).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                if e.retryable() && ctx.policy.should_retry(attempt) {
                    let r = retries.fetch_add(1, Ordering::Relaxed) + 1;
                    crate::engine::update(&ctx.inner, ctx.id, |d| d.retries_total = r);
                    let delay = ctx.policy.backoff_ms(attempt, e.retry_after_ms());
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    check_control(&ctx.control)?;
                    continue;
                }
                return Err(e);
            }
        }
    }
}

async fn attempt_chunk(
    ctx: &Ctx,
    idx: usize,
    shared: &Arc<Mutex<Vec<Chunk>>>,
    downloaded: &Arc<AtomicU64>,
    retries: &Arc<AtomicU64>,
) -> Result<(), DownloadError> {
    let (start, end, already) = {
        let chunks = shared.lock().unwrap();
        let c = &chunks[idx];
        (c.start, c.end, c.done)
    };
    if already >= (end - start + 1) {
        return Ok(());
    }
    let range_start = start + already;
    let expected = end - range_start + 1;

    let mut req_headers = ctx.extra_headers.clone();
    req_headers.insert(RANGE, HeaderValue::from_str(&format!("bytes={range_start}-{end}")).unwrap());
    apply_if_range(ctx, &mut req_headers);

    let resp = ctx.client.get(&ctx.final_url).headers(req_headers).send().await.map_err(crate::error::map_reqwest_error)?;

    let status = resp.status();
    if status == StatusCode::OK {
        return Err(DownloadError::RangeNotSupported); // server ignored Range
    }
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        if shared.lock().unwrap()[idx].complete() {
            return Ok(());
        }
        return Err(DownloadError::Status { code: 416, retry_after_ms: None });
    }
    if !status.is_success() {
        return Err(crate::http::status_error(status, resp.headers()));
    }
    if status != StatusCode::PARTIAL_CONTENT {
        return Err(DownloadError::RangeNotSupported);
    }
    if let Some(cr) = resp.headers().get(CONTENT_RANGE).and_then(|v| v.to_str().ok()) {
        if let Some(got_start) = parse_content_range_start(cr) {
            if got_start != range_start {
                return Err(DownloadError::RangeNotSupported);
            }
        }
    }

    let mut stream = resp.bytes_stream();
    let mut written_this_attempt = 0u64;
    let mut abs_offset = range_start;
    let mut since_flush = 0u64;
    // hold a single write fd for the whole attempt
    let out = std::fs::OpenOptions::new().write(true).open(&ctx.part_path).map_err(|e| DownloadError::Io(e.to_string()))?;

    while let Some(item) = stream.next().await {
        check_control(&ctx.control)?;
        let bytes = item.map_err(crate::error::map_reqwest_error)?;
        if bytes.is_empty() {
            continue;
        }
        let remaining = end + 1 - abs_offset;
        if bytes.len() as u64 > remaining {
            return Err(DownloadError::RangeNotSupported); // server overran chunk
        }
        write_all_at(&out, &bytes, abs_offset)?;
        let n = bytes.len() as u64;
        abs_offset += n;
        written_this_attempt += n;
        since_flush += n;
        downloaded.fetch_add(n, Ordering::Relaxed);
        shared.lock().unwrap()[idx].done += n;
        crate::engine::update_downloaded(&ctx.inner, ctx.id, downloaded.load(Ordering::Relaxed));
        if since_flush >= STATE_FLUSH_EVERY {
            since_flush = 0;
            let snap = shared.lock().unwrap().clone();
            persist(ctx, "chunked", &snap, retries.load(Ordering::Relaxed), 0);
        }
    }

    if written_this_attempt != expected {
        return Err(DownloadError::Truncated { got: written_this_attempt, expected });
    }
    Ok(())
}

fn apply_if_range(ctx: &Ctx, headers: &mut HeaderMap) {
    let validator = ctx.etag.as_deref().or(ctx.last_modified.as_deref());
    if let Some(v) = validator {
        if let Ok(hv) = HeaderValue::from_str(v) {
            headers.insert(reqwest::header::IF_RANGE, hv);
        }
    }
}

fn parse_content_range_start(cr: &str) -> Option<u64> {
    let rest = cr.strip_prefix("bytes").unwrap_or(cr).trim();
    let range = rest.split('/').next()?;
    range.split('-').next()?.trim().parse::<u64>().ok()
}

// ---------------------------------------------------------------- single stream

async fn run_single(ctx: &Ctx, allow_resume: bool) -> Result<(), DownloadError> {
    let mut attempt = 0u32;
    let mut retries_total = 0u64;
    loop {
        check_control(&ctx.control)?;
        attempt += 1;

        let have = if ctx.accept_ranges && allow_resume { file_len(&ctx.part_path) } else { 0 };
        if let Some(total) = ctx.total_size {
            if total > 0 && have >= total {
                return Ok(());
            }
        }
        let resume_offset = if ctx.accept_ranges { have } else { 0 };

        match attempt_single(ctx, resume_offset, retries_total).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                if e.retryable() && ctx.policy.should_retry(attempt) {
                    retries_total += 1;
                    crate::engine::update(&ctx.inner, ctx.id, |d| d.retries_total = retries_total);
                    let delay = ctx.policy.backoff_ms(attempt, e.retry_after_ms());
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    check_control(&ctx.control)?;
                    persist(ctx, "single", &[], retries_total, if ctx.accept_ranges { file_len(&ctx.part_path) } else { 0 });
                    continue;
                }
                return Err(e);
            }
        }
    }
}

async fn attempt_single(ctx: &Ctx, resume_offset: u64, retries_total: u64) -> Result<(), DownloadError> {
    let mut req_headers = ctx.extra_headers.clone();
    if resume_offset > 0 {
        req_headers.insert(RANGE, HeaderValue::from_str(&format!("bytes={resume_offset}-")).unwrap());
        if let Some(etag) = ctx.etag.as_deref() {
            if let Ok(v) = HeaderValue::from_str(etag) {
                req_headers.insert(reqwest::header::IF_RANGE, v);
            }
        }
    }

    let resp = ctx.client.get(&ctx.final_url).headers(req_headers).send().await.map_err(crate::error::map_reqwest_error)?;
    let status = resp.status();
    if !status.is_success() {
        return Err(crate::http::status_error(status, resp.headers()));
    }

    let server_resumes = resume_offset > 0 && status == StatusCode::PARTIAL_CONTENT;
    let start_offset = if server_resumes { resume_offset } else { 0 };

    // open part file once: append if resuming, else truncate
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .append(server_resumes)
        .truncate(!server_resumes)
        .open(&ctx.part_path)
        .map_err(|e| DownloadError::Io(e.to_string()))?;
    if server_resumes {
        out.set_len(start_offset).map_err(|e| DownloadError::Io(e.to_string()))?;
    }

    let expected_total = ctx.total_size;
    let mut written = start_offset;
    let mut stream = resp.bytes_stream();
    let mut since_flush = 0u64;

    while let Some(item) = stream.next().await {
        check_control(&ctx.control)?;
        let bytes = item.map_err(crate::error::map_reqwest_error)?;
        if bytes.is_empty() {
            continue;
        }
        out.write_all(&bytes).map_err(|e| DownloadError::Io(e.to_string()))?;
        let n = bytes.len() as u64;
        written += n;
        since_flush += n;
        crate::engine::update_downloaded(&ctx.inner, ctx.id, written);
        if since_flush >= STATE_FLUSH_EVERY {
            since_flush = 0;
            out.flush().ok();
            persist(ctx, "single", &[], retries_total, written);
        }
    }
    out.flush().ok();

    if let Some(total) = expected_total {
        if written != total {
            return Err(DownloadError::Truncated { got: written, expected: total });
        }
    }
    persist(ctx, "single", &[], retries_total, written);
    Ok(())
}

// ---------------------------------------------------------------- helpers

fn check_control(control: &AtomicU8) -> Result<(), DownloadError> {
    match control.load(Ordering::SeqCst) {
        CONTROL_CANCEL => Err(DownloadError::Canceled),
        CONTROL_PAUSE => Err(DownloadError::Paused),
        _ => Ok(()),
    }
}

fn persist(ctx: &Ctx, mode: &str, chunks: &[Chunk], retries_total: u64, single_done: u64) {
    let st = DownloadState {
        url: ctx.url.clone(),
        final_url: Some(ctx.final_url.clone()),
        filename: ctx.filename.clone(),
        dest_path: ctx.dest_path.to_string_lossy().to_string(),
        part_path: ctx.part_path.to_string_lossy().to_string(),
        total_size: ctx.total_size,
        accept_ranges: ctx.accept_ranges,
        etag: ctx.etag.clone(),
        last_modified: ctx.last_modified.clone(),
        mode: mode.to_string(),
        chunks: chunks.to_vec(),
        single_done,
        retries_total,
        sha256: ctx.sha256_expected.clone(),
    };
    let _ = state::save(&st);
}

#[cfg(unix)]
fn write_all_at(f: &std::fs::File, buf: &[u8], offset: u64) -> Result<(), DownloadError> {
    use std::os::unix::fs::FileExt;
    let mut buf = buf;
    let mut offset = offset;
    while !buf.is_empty() {
        let n = f.write_at(buf, offset).map_err(|e| DownloadError::Io(e.to_string()))?;
        if n == 0 {
            return Err(DownloadError::Io("write returned 0".into()));
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

#[cfg(windows)]
fn write_all_at(f: &std::fs::File, buf: &[u8], offset: u64) -> Result<(), DownloadError> {
    use std::os::windows::fs::FileExt;
    let mut buf = buf;
    let mut offset = offset;
    while !buf.is_empty() {
        let n = f.seek_write(buf, offset).map_err(|e| DownloadError::Io(e.to_string()))?;
        if n == 0 {
            return Err(DownloadError::Io("write returned 0".into()));
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn part_with_suffix(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_os_string();
    s.push(".part");
    PathBuf::from(s)
}

fn build_extra_headers(snap: &crate::engine::DownloadSnapshot) -> HeaderMap {
    let mut h = crate::http::headers_from_pairs(&snap.headers);
    if let Some(referrer) = &snap.referrer {
        if let Ok(v) = HeaderValue::from_str(referrer) {
            h.insert(reqwest::header::REFERER, v);
        }
    }
    if let Some(cookies) = &snap.cookies {
        if let Ok(v) = HeaderValue::from_str(cookies) {
            h.insert(reqwest::header::COOKIE, v);
        }
    }
    h
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Look for an existing `.odlstate` sidecar for this URL in `dir`.
fn find_resume_state(dir: &Path, url: &str) -> Option<DownloadState> {
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("odlstate") {
            continue;
        }
        if let Some(st) = state::load(&p) {
            if (st.url == url || st.final_url.as_deref() == Some(url)) && Path::new(&st.part_path).exists() {
                return Some(st);
            }
        }
    }
    None
}
