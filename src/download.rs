use crate::engine::{now_unix, Inner, CONTROL_CANCEL, CONTROL_PAUSE};
use crate::error::DownloadError;
use crate::retry::RetryPolicy;
use crate::state::{self, Chunk, DownloadState};
use futures::StreamExt;
use reqwest::header::{HeaderMap, HeaderValue, CONTENT_RANGE, RANGE};
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MIN_CHUNK: u64 = 256 * 1024; // 256 KiB minimum chunk
const MAX_CHUNK: u64 = 16 * 1024 * 1024; // 16 MiB max chunk so huge files grow sequentially
const MAX_WINDOW: u64 = 256 * 1024 * 1024; // cap active write-ahead window to 256 MiB
const WRITE_BUF_SIZE: usize = 256 * 1024; // 256 KiB RAM write buffer per worker
const CHECKPOINT_INTERVAL_SECS: u64 = 5; // sync_data(.part) + durable .odlstate at most once every 5s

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
    last_checkpoint: Arc<AtomicU64>,
    checkpoint_in_flight: Arc<AtomicBool>,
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
    let resume_state = find_resume_state_for(&snap, &download_dir, &url);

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

    // Fail fast if destination volume does not have enough free disk space.
    if let Some(total) = probe.total_size {
        let already_on_disk = file_len(&part_path);
        let needed = total.saturating_sub(already_on_disk);
        if let Some(avail) = state::free_disk_space(&download_dir) {
            if avail < needed {
                fail(
                    &inner,
                    id,
                    format!(
                        "Not enough free disk space in {}: need {}, only {} available",
                        download_dir.display(),
                        state::format_bytes(needed),
                        state::format_bytes(avail)
                    ),
                );
                return;
            }
        }
    }

    let final_filename = dest_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download")
        .to_string();

    crate::engine::update(&inner, id, |d| {
        d.filename = final_filename.clone();
        d.final_url = Some(probe.final_url.to_string());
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
        last_checkpoint: Arc::new(AtomicU64::new(0)),
        checkpoint_in_flight: Arc::new(AtomicBool::new(false)),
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
                run_single(&ctx, None, false).await
            }
            Err(e) => Err(e),
        }
    } else {
        run_single(&ctx, resume_state.as_ref(), true).await
    };

    match result {
        Ok(()) => finish_ok(&ctx).await,
        Err(DownloadError::Paused) => {
            crate::engine::set_status(&inner, id, crate::engine::Status::Paused)
        }
        Err(DownloadError::Canceled) => {
            let part = ctx.part_path.clone();
            let st = ctx.state_path.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let _ = std::fs::remove_file(&part);
                let _ = std::fs::remove_file(&st);
            })
            .await;
            crate::engine::set_status(&inner, id, crate::engine::Status::Canceled);
        }
        Err(e) => fail(&inner, id, e.to_string()),
    }
}

async fn finish_ok(ctx: &Ctx) {
    let part_path = ctx.part_path.clone();
    let dest_path = ctx.dest_path.clone();
    let state_path = ctx.state_path.clone();
    let expected_total = ctx.total_size;
    let sha256_expected = ctx.sha256_expected.clone();

    let res = tokio::task::spawn_blocking(move || -> Result<u64, String> {
        // verify size
        let actual_len = file_len(&part_path);
        if let Some(total) = expected_total {
            if actual_len != total {
                return Err(DownloadError::SizeMismatch {
                    got: actual_len,
                    expected: total,
                }
                .to_string());
            }
        }
        // verify checksum
        if let Some(expected) = &sha256_expected {
            match sha256_file(&part_path) {
                Ok(actual) if actual.eq_ignore_ascii_case(expected) => {}
                Ok(actual) => {
                    return Err(format!(
                        "{}: expected {expected}, got {actual}",
                        DownloadError::Checksum
                    ));
                }
                Err(e) => {
                    return Err(format!("could not read file for checksum: {e}"));
                }
            }
        }
        // flush data to disk, then atomic publish
        if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&part_path) {
            let _ = f.sync_all();
        }
        std::fs::rename(&part_path, &dest_path)
            .map_err(|e| format!("could not move file into place: {e}"))?;
        let _ = std::fs::remove_file(&state_path);
        Ok(expected_total.unwrap_or(actual_len))
    })
    .await;

    match res {
        Ok(Ok(final_bytes)) => {
            crate::engine::update(&ctx.inner, ctx.id, |d| {
                d.status = crate::engine::Status::Completed;
                d.downloaded = final_bytes;
                d.finished_unix = Some(now_unix());
                d.speed_bps = 0.0;
            });
        }
        Ok(Err(msg)) => fail(&ctx.inner, ctx.id, msg),
        Err(join_err) => fail(&ctx.inner, ctx.id, format!("finalize task failed: {join_err}")),
    }
}

fn fail(inner: &Arc<Inner>, id: u64, msg: String) {
    crate::engine::update(inner, id, |d| {
        d.status = crate::engine::Status::Failed;
        d.error = Some(msg);
        d.speed_bps = 0.0;
    });
}

// ---------------------------------------------------------------- sliding-window chunk scheduler

#[derive(Debug, Clone)]
struct ActiveChunk {
    id: u64,
    chunk: Chunk,
    in_flight: bool,
}

/// Dispenses bounded chunks sequentially from front to back (`0 -> total`) so huge
/// downloads (e.g. 200 GiB+) grow `.part` monotonically within a ~256 MiB window instead
/// of seeking to 175 GiB on the first packet and forcing non-sparse filesystems (exFAT,
/// NTFS, FUSE, USB drives, Windows) to zero-fill 200 GiB synchronously in kernel `D` state.
struct ChunkScheduler {
    total: u64,
    chunk_size: u64,
    next_offset: u64,
    next_chunk_id: u64,
    active: Vec<ActiveChunk>,
}

impl ChunkScheduler {
    fn new(
        total: u64,
        connections: usize,
        resume: Option<&DownloadState>,
        actual_part_len: u64,
    ) -> Self {
        let conns = connections.max(1) as u64;
        let max_chunk = (MAX_WINDOW / conns).clamp(4 * 1024 * 1024, MAX_CHUNK);
        let chunk_size = if total == 0 {
            MIN_CHUNK
        } else {
            (total / conns).clamp(MIN_CHUNK, max_chunk)
        };

        let mut next_offset = 0u64;
        let mut active = Vec::new();
        let mut next_chunk_id = 1u64;

        if let Some(st) = resume {
            if st.mode == "chunked" && st.total_size == Some(total) {
                if st.next_offset > 0 {
                    next_offset = st.next_offset.min(total);
                } else if !st.chunks.is_empty() {
                    // Legacy `.odlstate` format where `chunks` covered the entire file.
                    next_offset = total;
                }
                // Crash-recovery guard: if `.part` on disk is shorter than `next_offset`
                // (e.g. abrupt power loss dropped unflushed tail writes), pull `next_offset`
                // back to `actual_part_len` and clamp active chunks so every byte beyond
                // `actual_part_len` is cleanly re-downloaded with zero gaps or zero-filled holes.
                if actual_part_len < next_offset {
                    next_offset = actual_part_len;
                }
                for c in &st.chunks {
                    if c.start > c.end || c.end >= total || c.start >= next_offset {
                        continue;
                    }
                    let clamped_end = c.end.min(next_offset.saturating_sub(1));
                    let new_len = clamped_end - c.start + 1;
                    let clamped_done = c.done.min(new_len);
                    let chunk = Chunk {
                        start: c.start,
                        end: clamped_end,
                        done: clamped_done,
                    };
                    if !chunk.complete() {
                        active.push(ActiveChunk {
                            id: next_chunk_id,
                            chunk,
                            in_flight: false,
                        });
                        next_chunk_id += 1;
                    }
                }
            }
        }

        Self {
            total,
            chunk_size,
            next_offset,
            next_chunk_id,
            active,
        }
    }

    /// Pop the next incomplete chunk (preferring resumed/retried chunks at lowest offset).
    fn pop_next(&mut self) -> Option<(u64, Chunk)> {
        if let Some(slot) = self
            .active
            .iter_mut()
            .filter(|a| !a.in_flight && !a.chunk.complete())
            .min_by_key(|a| a.chunk.start)
        {
            slot.in_flight = true;
            return Some((slot.id, slot.chunk.clone()));
        }

        if self.next_offset < self.total {
            let start = self.next_offset;
            let end = start
                .saturating_add(self.chunk_size)
                .saturating_sub(1)
                .min(self.total - 1);
            self.next_offset = end + 1;
            let id = self.next_chunk_id;
            self.next_chunk_id += 1;
            let chunk = Chunk { start, end, done: 0 };
            self.active.push(ActiveChunk {
                id,
                chunk: chunk.clone(),
                in_flight: true,
            });
            return Some((id, chunk));
        }

        None
    }

    fn get_chunk(&self, id: u64) -> Option<Chunk> {
        self.active.iter().find(|a| a.id == id).map(|a| a.chunk.clone())
    }

    fn record_progress(&mut self, id: u64, delta: u64) {
        if let Some(a) = self.active.iter_mut().find(|a| a.id == id) {
            a.chunk.done = a.chunk.done.saturating_add(delta).min(a.chunk.len());
        }
    }

    fn finish_chunk(&mut self, id: u64) {
        self.active.retain(|a| !(a.id == id && a.chunk.complete()));
    }

    fn release_chunk(&mut self, id: u64) {
        if let Some(a) = self.active.iter_mut().find(|a| a.id == id) {
            a.in_flight = false;
        }
        self.active.retain(|a| !a.chunk.complete());
    }

    fn total_downloaded(&self) -> u64 {
        let remaining_active: u64 = self
            .active
            .iter()
            .map(|a| a.chunk.len().saturating_sub(a.chunk.done))
            .sum();
        self.next_offset.saturating_sub(remaining_active)
    }

    fn is_all_done(&self) -> bool {
        self.next_offset >= self.total && self.active.iter().all(|a| a.chunk.complete())
    }

    fn snapshot_state(&self) -> (u64, Vec<Chunk>) {
        let chunks = self
            .active
            .iter()
            .filter(|a| !a.chunk.complete())
            .map(|a| a.chunk.clone())
            .collect();
        (self.next_offset, chunks)
    }
}

// ---------------------------------------------------------------- chunked

async fn run_chunked(ctx: &Ctx, resume: Option<&DownloadState>) -> Result<(), DownloadError> {
    let total = ctx.total_size.unwrap_or(0);
    let connections = ctx.connections.max(1);

    // Create/open the `.part` file WITHOUT calling `set_len(total)` up front!
    // Pre-allocating 200+ GiB via `set_len` forces non-sparse filesystems to zero-fill
    // the entire file synchronously in uninterruptible kernel D-state. Instead, our
    // sliding-window scheduler grows `.part` smoothly from offset 0 -> total.
    let part_path = ctx.part_path.clone();
    tokio::task::spawn_blocking(move || {
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&part_path)
    })
    .await
    .map_err(|e| DownloadError::Io(e.to_string()))?
    .map_err(|e| DownloadError::Io(e.to_string()))?;

    let actual_part_len = file_len(&ctx.part_path);
    let scheduler = Arc::new(Mutex::new(ChunkScheduler::new(
        total,
        connections,
        resume,
        actual_part_len,
    )));
    let initial_done = scheduler.lock().unwrap().total_downloaded();
    let downloaded = Arc::new(AtomicU64::new(initial_done));
    let retries = Arc::new(AtomicU64::new(resume.map(|s| s.retries_total).unwrap_or(0)));

    crate::engine::update(&ctx.inner, ctx.id, |d| d.downloaded = initial_done);
    persist_scheduler(ctx, &scheduler, retries.load(Ordering::Relaxed), true).await;

    let mut workers = Vec::new();
    for _ in 0..connections {
        let ctx = ctx.clone();
        let scheduler = scheduler.clone();
        let downloaded = downloaded.clone();
        let retries = retries.clone();
        workers.push(tokio::spawn(async move {
            chunk_worker(ctx, scheduler, downloaded, retries).await
        }));
    }

    let results = futures::future::join_all(workers).await;
    persist_scheduler(ctx, &scheduler, retries.load(Ordering::Relaxed), true).await;

    let mut err: Option<DownloadError> = None;
    for r in results {
        match r {
            Ok(Ok(())) => {}
            Ok(Err(e)) => err = prefer_error(err, e),
            Err(join) => {
                err = prefer_error(err, DownloadError::Request(format!("worker task failed: {join}")))
            }
        }
    }
    if let Some(e) = err {
        return Err(e);
    }
    let sched = scheduler.lock().unwrap();
    if sched.is_all_done() {
        Ok(())
    } else {
        Err(DownloadError::Truncated {
            got: sched.total_downloaded(),
            expected: total,
        })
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
    scheduler: Arc<Mutex<ChunkScheduler>>,
    downloaded: Arc<AtomicU64>,
    retries: Arc<AtomicU64>,
) -> Result<(), DownloadError> {
    loop {
        check_control(&ctx.control)?;
        let next = scheduler.lock().unwrap().pop_next();
        let Some((chunk_id, _)) = next else {
            return Ok(());
        };
        match download_chunk(&ctx, chunk_id, &scheduler, &downloaded, &retries).await {
            Ok(()) => {
                scheduler.lock().unwrap().finish_chunk(chunk_id);
            }
            Err(e) => {
                scheduler.lock().unwrap().release_chunk(chunk_id);
                return Err(e);
            }
        }
    }
}

async fn download_chunk(
    ctx: &Ctx,
    chunk_id: u64,
    scheduler: &Arc<Mutex<ChunkScheduler>>,
    downloaded: &Arc<AtomicU64>,
    retries: &Arc<AtomicU64>,
) -> Result<(), DownloadError> {
    let mut attempt = 0u32;
    loop {
        check_control(&ctx.control)?;
        attempt += 1;
        match attempt_chunk(ctx, chunk_id, scheduler, downloaded, retries).await {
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

async fn flush_chunk_buf(
    out: &Arc<std::fs::File>,
    buf: &mut Vec<u8>,
    buf_offset: &mut u64,
    ctx: &Ctx,
    chunk_id: u64,
    scheduler: &Arc<Mutex<ChunkScheduler>>,
    downloaded: &Arc<AtomicU64>,
) -> Result<u64, DownloadError> {
    if buf.is_empty() {
        return Ok(0);
    }
    let data = std::mem::replace(buf, Vec::with_capacity(WRITE_BUF_SIZE));
    let n = data.len() as u64;
    let offset = *buf_offset;
    let file = out.clone();
    tokio::task::spawn_blocking(move || write_all_at(&file, &data, offset))
        .await
        .map_err(|e| DownloadError::Io(e.to_string()))??;
    *buf_offset += n;
    let total_done = downloaded.fetch_add(n, Ordering::Relaxed) + n;
    scheduler.lock().unwrap().record_progress(chunk_id, n);
    crate::engine::update_downloaded(&ctx.inner, ctx.id, total_done);
    Ok(n)
}

async fn attempt_chunk(
    ctx: &Ctx,
    chunk_id: u64,
    scheduler: &Arc<Mutex<ChunkScheduler>>,
    downloaded: &Arc<AtomicU64>,
    retries: &Arc<AtomicU64>,
) -> Result<(), DownloadError> {
    let chunk = match scheduler.lock().unwrap().get_chunk(chunk_id) {
        Some(c) => c,
        None => return Ok(()),
    };
    if chunk.complete() {
        return Ok(());
    }
    let range_start = chunk.start + chunk.done;
    let end = chunk.end;
    let expected = end - range_start + 1;

    let mut req_headers = ctx.extra_headers.clone();
    req_headers.insert(
        RANGE,
        HeaderValue::from_str(&format!("bytes={range_start}-{end}")).unwrap(),
    );
    apply_if_range(ctx, &mut req_headers);

    let resp = ctx
        .client
        .get(&ctx.final_url)
        .headers(req_headers)
        .send()
        .await
        .map_err(crate::error::map_reqwest_error)?;

    let status = resp.status();
    if status == StatusCode::OK {
        return Err(DownloadError::RangeNotSupported); // server ignored Range
    }
    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        if scheduler
            .lock()
            .unwrap()
            .get_chunk(chunk_id)
            .map(|c| c.complete())
            .unwrap_or(true)
        {
            return Ok(());
        }
        return Err(DownloadError::Status {
            code: 416,
            retry_after_ms: None,
        });
    }
    if !status.is_success() {
        return Err(crate::http::status_error(status, resp.headers()));
    }
    if status != StatusCode::PARTIAL_CONTENT {
        return Err(DownloadError::RangeNotSupported);
    }
    if let Some(cr) = resp
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(got_start) = parse_content_range_start(cr) {
            if got_start != range_start {
                return Err(DownloadError::RangeNotSupported);
            }
        }
    }

    let mut stream = resp.bytes_stream();
    let mut written_this_attempt = 0u64;
    let mut buf_offset = range_start;
    let mut write_buf = Vec::with_capacity(WRITE_BUF_SIZE);

    // Open one dedicated write fd per worker attempt (off the async runtime).
    let part_path = ctx.part_path.clone();
    let out = Arc::new(
        tokio::task::spawn_blocking(move || {
            std::fs::OpenOptions::new().write(true).open(&part_path)
        })
        .await
        .map_err(|e| DownloadError::Io(e.to_string()))?
        .map_err(|e| DownloadError::Io(e.to_string()))?,
    );

    while let Some(item) = stream.next().await {
        match check_control(&ctx.control) {
            Ok(()) => {}
            Err(DownloadError::Paused) => {
                // Save already-buffered bytes before pausing.
                let _ = flush_chunk_buf(
                    &out,
                    &mut write_buf,
                    &mut buf_offset,
                    ctx,
                    chunk_id,
                    scheduler,
                    downloaded,
                )
                .await;
                return Err(DownloadError::Paused);
            }
            Err(e) => return Err(e),
        }

        let bytes = match item {
            Ok(b) => b,
            Err(e) => {
                let _ = flush_chunk_buf(
                    &out,
                    &mut write_buf,
                    &mut buf_offset,
                    ctx,
                    chunk_id,
                    scheduler,
                    downloaded,
                )
                .await;
                return Err(crate::error::map_reqwest_error(e));
            }
        };
        if bytes.is_empty() {
            continue;
        }
        let buffered_end = buf_offset + write_buf.len() as u64;
        let remaining = end + 1 - buffered_end;
        if bytes.len() as u64 > remaining {
            return Err(DownloadError::RangeNotSupported); // server overran chunk
        }
        write_buf.extend_from_slice(&bytes);

        if write_buf.len() >= WRITE_BUF_SIZE {
            let n = flush_chunk_buf(
                &out,
                &mut write_buf,
                &mut buf_offset,
                ctx,
                chunk_id,
                scheduler,
                downloaded,
            )
            .await?;
            written_this_attempt += n;
            maybe_checkpoint_scheduler(ctx, scheduler, retries.load(Ordering::Relaxed)).await;
        }
    }

    // Flush tail of chunk.
    let tail = flush_chunk_buf(
        &out,
        &mut write_buf,
        &mut buf_offset,
        ctx,
        chunk_id,
        scheduler,
        downloaded,
    )
    .await?;
    written_this_attempt += tail;

    if written_this_attempt != expected {
        return Err(DownloadError::Truncated {
            got: written_this_attempt,
            expected,
        });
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

async fn run_single(
    ctx: &Ctx,
    resume: Option<&DownloadState>,
    allow_resume: bool,
) -> Result<(), DownloadError> {
    let mut attempt = 0u32;
    let mut retries_total = resume.map(|s| s.retries_total).unwrap_or(0);
    let mut resume_cap = resume
        .filter(|s| s.mode == "single" && s.single_done > 0)
        .map(|s| s.single_done);
    loop {
        check_control(&ctx.control)?;
        attempt += 1;

        let have = if ctx.accept_ranges && allow_resume {
            let disk_len = file_len(&ctx.part_path);
            match resume_cap.take() {
                // On first attempt after crash/restart, never trust unflushed bytes past
                // the last `sync_data()`-backed `.odlstate` checkpoint.
                Some(durable_done) => disk_len.min(durable_done),
                None => disk_len,
            }
        } else {
            0
        };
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
                    let done = if ctx.accept_ranges {
                        file_len(&ctx.part_path)
                    } else {
                        0
                    };
                    persist_single(ctx, retries_total, done, true).await;
                    continue;
                }
                return Err(e);
            }
        }
    }
}

async fn flush_single_buf(
    out: &Arc<Mutex<std::fs::File>>,
    buf: &mut Vec<u8>,
    written: &mut u64,
) -> Result<u64, DownloadError> {
    if buf.is_empty() {
        return Ok(0);
    }
    let data = std::mem::replace(buf, Vec::with_capacity(WRITE_BUF_SIZE));
    let n = data.len() as u64;
    let file = out.clone();
    tokio::task::spawn_blocking(move || {
        let mut f = file.lock().unwrap();
        f.write_all(&data)
            .map_err(|e| DownloadError::Io(e.to_string()))
    })
    .await
    .map_err(|e| DownloadError::Io(e.to_string()))??;
    *written += n;
    Ok(n)
}

async fn attempt_single(
    ctx: &Ctx,
    resume_offset: u64,
    retries_total: u64,
) -> Result<(), DownloadError> {
    let mut req_headers = ctx.extra_headers.clone();
    if resume_offset > 0 {
        req_headers.insert(
            RANGE,
            HeaderValue::from_str(&format!("bytes={resume_offset}-")).unwrap(),
        );
        if let Some(etag) = ctx.etag.as_deref() {
            if let Ok(v) = HeaderValue::from_str(etag) {
                req_headers.insert(reqwest::header::IF_RANGE, v);
            }
        }
    }

    let resp = ctx
        .client
        .get(&ctx.final_url)
        .headers(req_headers)
        .send()
        .await
        .map_err(crate::error::map_reqwest_error)?;
    let status = resp.status();
    if !status.is_success() {
        return Err(crate::http::status_error(status, resp.headers()));
    }

    let server_resumes = resume_offset > 0 && status == StatusCode::PARTIAL_CONTENT;
    let start_offset = if server_resumes { resume_offset } else { 0 };

    // open part file once off the async runtime: append if resuming, else truncate
    let part_path = ctx.part_path.clone();
    let out = Arc::new(Mutex::new(
        tokio::task::spawn_blocking(move || -> Result<std::fs::File, std::io::Error> {
            let f = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .append(server_resumes)
                .truncate(!server_resumes)
                .open(&part_path)?;
            if server_resumes {
                f.set_len(start_offset)?;
            }
            Ok(f)
        })
        .await
        .map_err(|e| DownloadError::Io(e.to_string()))?
        .map_err(|e| DownloadError::Io(e.to_string()))?,
    ));

    let expected_total = ctx.total_size;
    let mut written = start_offset;
    let mut stream = resp.bytes_stream();
    let mut write_buf = Vec::with_capacity(WRITE_BUF_SIZE);
    let mut last_flush = Instant::now();

    while let Some(item) = stream.next().await {
        match check_control(&ctx.control) {
            Ok(()) => {}
            Err(DownloadError::Paused) => {
                let _ = flush_single_buf(&out, &mut write_buf, &mut written).await;
                persist_single(ctx, retries_total, written, true).await;
                return Err(DownloadError::Paused);
            }
            Err(e) => return Err(e),
        }

        let bytes = match item {
            Ok(b) => b,
            Err(e) => {
                let _ = flush_single_buf(&out, &mut write_buf, &mut written).await;
                return Err(crate::error::map_reqwest_error(e));
            }
        };
        if bytes.is_empty() {
            continue;
        }
        write_buf.extend_from_slice(&bytes);

        if write_buf.len() >= WRITE_BUF_SIZE || last_flush.elapsed() >= Duration::from_millis(250) {
            flush_single_buf(&out, &mut write_buf, &mut written).await?;
            last_flush = Instant::now();
            crate::engine::update_downloaded(&ctx.inner, ctx.id, written);
            if should_checkpoint(ctx) {
                persist_single(ctx, retries_total, written, false).await;
            }
        }
    }

    flush_single_buf(&out, &mut write_buf, &mut written).await?;
    crate::engine::update_downloaded(&ctx.inner, ctx.id, written);
    let out_flush = out.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let _ = out_flush.lock().unwrap().flush();
    })
    .await;

    if let Some(total) = expected_total {
        if written != total {
            return Err(DownloadError::Truncated {
                got: written,
                expected: total,
            });
        }
    }
    persist_single(ctx, retries_total, written, true).await;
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

fn should_checkpoint(ctx: &Ctx) -> bool {
    let now = now_unix();
    let prev = ctx.last_checkpoint.load(Ordering::Relaxed);
    if now.saturating_sub(prev) >= CHECKPOINT_INTERVAL_SECS {
        ctx.last_checkpoint
            .compare_exchange(prev, now, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
    } else {
        false
    }
}

async fn maybe_checkpoint_scheduler(
    ctx: &Ctx,
    scheduler: &Arc<Mutex<ChunkScheduler>>,
    retries_total: u64,
) {
    if should_checkpoint(ctx) {
        persist_scheduler(ctx, scheduler, retries_total, false).await;
    }
}

async fn persist_scheduler(
    ctx: &Ctx,
    scheduler: &Arc<Mutex<ChunkScheduler>>,
    retries_total: u64,
    durable: bool,
) {
    let (next_offset, chunks) = scheduler.lock().unwrap().snapshot_state();
    let st = build_state(ctx, "chunked", chunks, next_offset, retries_total, 0);
    let part_path = ctx.part_path.clone();

    if durable {
        let _ = tokio::task::spawn_blocking(move || {
            // Sync `.part` data BEFORE updating `.odlstate` so a sudden power loss
            // never leaves `.odlstate` claiming bytes that were not flushed to disk.
            let _ = state::sync_file_data(&part_path);
            let _ = state::save(&st);
        })
        .await;
    } else if ctx
        .checkpoint_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
        .is_ok()
    {
        let flag = ctx.checkpoint_in_flight.clone();
        tokio::task::spawn_blocking(move || {
            if state::sync_file_data(&part_path).is_ok() {
                let _ = state::save_checkpoint(&st);
            }
            flag.store(false, Ordering::SeqCst);
        });
    }
}

async fn persist_single(ctx: &Ctx, retries_total: u64, single_done: u64, durable: bool) {
    let st = build_state(ctx, "single", Vec::new(), 0, retries_total, single_done);
    let part_path = ctx.part_path.clone();

    if durable {
        let _ = tokio::task::spawn_blocking(move || {
            let _ = state::sync_file_data(&part_path);
            let _ = state::save(&st);
        })
        .await;
    } else if ctx
        .checkpoint_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::Relaxed)
        .is_ok()
    {
        let flag = ctx.checkpoint_in_flight.clone();
        tokio::task::spawn_blocking(move || {
            if state::sync_file_data(&part_path).is_ok() {
                let _ = state::save_checkpoint(&st);
            }
            flag.store(false, Ordering::SeqCst);
        });
    }
}

fn build_state(
    ctx: &Ctx,
    mode: &str,
    chunks: Vec<Chunk>,
    next_offset: u64,
    retries_total: u64,
    single_done: u64,
) -> DownloadState {
    DownloadState {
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
        chunks,
        next_offset,
        single_done,
        retries_total,
        sha256: ctx.sha256_expected.clone(),
    }
}

#[cfg(unix)]
fn write_all_at(f: &std::fs::File, buf: &[u8], offset: u64) -> Result<(), DownloadError> {
    use std::os::unix::fs::FileExt;
    let mut buf = buf;
    let mut offset = offset;
    while !buf.is_empty() {
        let n = f
            .write_at(buf, offset)
            .map_err(|e| DownloadError::Io(e.to_string()))?;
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
        let n = f
            .seek_write(buf, offset)
            .map_err(|e| DownloadError::Io(e.to_string()))?;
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

/// Look for an existing `.odlstate` sidecar matching `snap.dest_path` first, then by URL in `dir`.
fn find_resume_state_for(
    snap: &crate::engine::DownloadSnapshot,
    dir: &Path,
    url: &str,
) -> Option<DownloadState> {
    if !snap.dest_path.is_empty() {
        let part = part_with_suffix(Path::new(&snap.dest_path));
        let st_path = state::state_path_for(&part);
        if let Some(st) = state::load(&st_path) {
            if Path::new(&st.part_path).exists() {
                return Some(st);
            }
        }
    }
    find_resume_state(dir, url)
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
            if (st.url == url || st.final_url.as_deref() == Some(url))
                && Path::new(&st.part_path).exists()
            {
                return Some(st);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_200gb_file_keeps_initial_write_window_bounded() {
        let total_200gb = 200u64 * 1024 * 1024 * 1024;
        let mut sched = ChunkScheduler::new(total_200gb, 16, None, 0);
        let mut max_end = 0u64;
        let mut popped = Vec::new();
        for _ in 0..16 {
            let (id, c) = sched.pop_next().expect("chunk");
            max_end = max_end.max(c.end);
            popped.push((id, c));
        }
        // Previously worker 15 jumped straight to ~187 GiB on packet 1.
        // Now the entire initial window stays <= 256 MiB!
        assert!(
            max_end < MAX_WINDOW,
            "initial window exceeded 256 MiB: max_end={max_end}"
        );
        // Simulate partial progress + pause + resume roundtrip
        sched.record_progress(popped[0].0, 1024 * 1024);
        sched.record_progress(popped[1].0, popped[1].1.len());
        sched.finish_chunk(popped[1].0);
        let expected_done = 1024 * 1024 + popped[1].1.len();
        assert_eq!(sched.total_downloaded(), expected_done);

        let (next_off, active_chunks) = sched.snapshot_state();
        assert_eq!(active_chunks.len(), 15);
        let st = DownloadState {
            url: "https://example.com/huge.iso".into(),
            final_url: None,
            filename: "huge.iso".into(),
            dest_path: "/tmp/huge.iso".into(),
            part_path: "/tmp/huge.iso.part".into(),
            total_size: Some(total_200gb),
            accept_ranges: true,
            etag: None,
            last_modified: None,
            mode: "chunked".into(),
            chunks: active_chunks,
            next_offset: next_off,
            single_done: 0,
            retries_total: 0,
            sha256: None,
        };

        let resumed = ChunkScheduler::new(total_200gb, 16, Some(&st), next_off);
        assert_eq!(resumed.total_downloaded(), expected_done);
        assert!(!resumed.is_all_done());
    }

    #[test]
    fn scheduler_recovers_truncated_part_file_without_holes() {
        let total = 4u64 * 1024 * 1024;
        let st = DownloadState {
            url: "https://example.com/crash.bin".into(),
            final_url: None,
            filename: "crash.bin".into(),
            dest_path: "/tmp/crash.bin".into(),
            part_path: "/tmp/crash.bin.part".into(),
            total_size: Some(total),
            accept_ranges: true,
            etag: None,
            last_modified: None,
            mode: "chunked".into(),
            chunks: vec![
                // Chunk starting at 512 KiB with 128 KiB written, extending to 1.5 MiB
                Chunk {
                    start: 512 * 1024,
                    end: 1536 * 1024 - 1,
                    done: 128 * 1024,
                },
                // Chunk starting at 2 MiB (beyond truncated length of 1 MiB)
                Chunk {
                    start: 2 * 1024 * 1024,
                    end: 3 * 1024 * 1024 - 1,
                    done: 256 * 1024,
                },
            ],
            next_offset: 3 * 1024 * 1024,
            single_done: 0,
            retries_total: 0,
            sha256: None,
        };
        // Simulate abrupt power loss leaving `.part` truncated at 1 MiB
        let mut sched = ChunkScheduler::new(total, 4, Some(&st), 1024 * 1024);
        // Only [0..512KiB) + 128KiB of chunk 0 = 640 KiB is validly on disk
        assert_eq!(sched.total_downloaded(), 640 * 1024);

        // Drain all remaining chunks and verify every byte from 640KiB..total is covered
        let mut covered = 640 * 1024;
        while let Some((id, c)) = sched.pop_next() {
            let rem = c.len() - c.done;
            covered += rem;
            sched.record_progress(id, rem);
            sched.finish_chunk(id);
        }
        assert!(sched.is_all_done());
        assert_eq!(covered, total);
        assert_eq!(sched.total_downloaded(), total);
    }

    #[test]
    fn scheduler_handles_legacy_state_and_completes_exactly() {
        let total = 4u64 * 1024 * 1024;
        let legacy = DownloadState {
            url: "https://example.com/a.bin".into(),
            final_url: None,
            filename: "a.bin".into(),
            dest_path: "/tmp/a.bin".into(),
            part_path: "/tmp/a.bin.part".into(),
            total_size: Some(total),
            accept_ranges: true,
            etag: None,
            last_modified: None,
            mode: "chunked".into(),
            chunks: vec![
                Chunk { start: 0, end: 2 * 1024 * 1024 - 1, done: 2 * 1024 * 1024 },
                Chunk { start: 2 * 1024 * 1024, end: total - 1, done: 512 * 1024 },
            ],
            next_offset: 0, // legacy state had no next_offset
            single_done: 0,
            retries_total: 0,
            sha256: None,
        };
        let mut sched = ChunkScheduler::new(total, 2, Some(&legacy), total);
        assert_eq!(sched.total_downloaded(), 2 * 1024 * 1024 + 512 * 1024);

        let (id, c) = sched.pop_next().expect("remaining chunk");
        assert_eq!(c.start, 2 * 1024 * 1024);
        assert_eq!(c.done, 512 * 1024);
        sched.record_progress(id, c.len() - c.done);
        sched.finish_chunk(id);

        assert!(sched.pop_next().is_none());
        assert!(sched.is_all_done());
        assert_eq!(sched.total_downloaded(), total);
    }
}
