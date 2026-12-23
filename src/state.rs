use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// One segmented byte range `[start, end]` (inclusive end).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Chunk {
    pub start: u64,
    pub end: u64,
    /// Bytes of this chunk already written to disk.
    pub done: u64,
}

impl Chunk {
    pub fn len(&self) -> u64 {
        self.end - self.start + 1
    }
    pub fn complete(&self) -> bool {
        self.done >= self.len()
    }
}

/// Sidecar `.odlstate` file enabling resume across pauses and app restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadState {
    pub url: String,
    pub final_url: Option<String>,
    pub filename: String,
    /// Final destination path.
    pub dest_path: String,
    /// `.part` temporary path.
    pub part_path: String,
    pub total_size: Option<u64>,
    pub accept_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// `"chunked"` or `"single"`.
    pub mode: String,
    /// Active / incomplete chunks (sliding window) or legacy full chunk list.
    pub chunks: Vec<Chunk>,
    /// Sliding-window cursor: next unallocated byte offset in `[0, total_size]`.
    /// Every byte in `[0, next_offset)` not covered by `chunks` is already completed.
    /// `0` in legacy state files where `chunks` held the full file plan.
    #[serde(default)]
    pub next_offset: u64,
    /// For `"single"` mode: bytes already written to `.part`.
    pub single_done: u64,
    pub retries_total: u64,
    pub sha256: Option<String>,
}

pub fn state_path_for(part_path: &Path) -> PathBuf {
    let mut s = part_path.as_os_str().to_os_string();
    s.push(".odlstate");
    PathBuf::from(s)
}

/// Plan `n` chunks for a file of `total` bytes. Chunk count balances parallelism vs. min chunk size.
pub fn plan_chunks(total: u64, connections: usize, min_chunk: u64) -> Vec<Chunk> {
    if total == 0 {
        return Vec::new();
    }
    let connections = connections.max(1) as u64;
    let chunk_size = (total / connections).max(min_chunk).max(1);
    // don't create absurdly many tiny chunks
    let chunk_size = if total / chunk_size > connections * 8 {
        total / (connections * 8)
    } else {
        chunk_size
    };
    let mut chunks = Vec::new();
    let mut start = 0u64;
    while start < total {
        let end = (start + chunk_size - 1).min(total - 1);
        chunks.push(Chunk { start, end, done: 0 });
        start = end + 1;
    }
    chunks
}

fn unique_tmp_path(path: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(format!(".{}.{seq}.tmp", std::process::id()));
    PathBuf::from(tmp)
}

/// Atomically write `contents` to `path` (write unique temp + `sync_all` + rename).
pub fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    write_atomic_inner(path, contents, true)
}

/// Atomically write `contents` to `path` without calling `fsync` (suitable for
/// non-critical metadata where durability across sudden power loss is not required).
pub fn write_atomic_fast(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    write_atomic_inner(path, contents, false)
}

fn write_atomic_inner(path: &Path, contents: &[u8], fsync: bool) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = unique_tmp_path(path);
    let write_res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents)?;
        f.flush()?;
        if fsync {
            f.sync_all()?;
        }
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let rename_res = rename_with_retry(&tmp, path);
    if let Err(e) = rename_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    #[cfg(unix)]
    if fsync {
        if let Some(parent) = path.parent() {
            if let Ok(dir) = std::fs::File::open(parent) {
                let _ = dir.sync_all();
            }
        }
    }
    Ok(())
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // On Windows, AV scanners or Search Indexer can briefly hold a handle on `to`,
        // causing transient PermissionDenied / sharing violations during atomic replace.
        let mut last_err = None;
        for attempt in 0..6 {
            match std::fs::rename(from, to) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 5 {
                        std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1)));
                    }
                }
            }
        }
        Err(last_err.unwrap())
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)
    }
}

/// Flush file data for `path` to storage (`fdatasync` / `FlushFileBuffers`) so
/// any `.odlstate` checkpoint written afterward cannot reference unflushed bytes.
pub fn sync_file_data(path: &Path) -> std::io::Result<()> {
    let f = std::fs::OpenOptions::new().write(true).open(path)?;
    f.sync_data()
}

pub fn load(path: &Path) -> Option<DownloadState> {
    let data = std::fs::read(path).ok()?;
    serde_json::from_slice(&data).ok()
}

pub fn save(state: &DownloadState) -> std::io::Result<()> {
    let path = state_path_for(Path::new(&state.part_path));
    let data = serde_json::to_vec_pretty(state).unwrap_or_default();
    write_atomic(&path, &data)
}

pub fn save_checkpoint(state: &DownloadState) -> std::io::Result<()> {
    let path = state_path_for(Path::new(&state.part_path));
    let data = serde_json::to_vec(state).unwrap_or_default();
    // `.odlstate` is only ~1-2 KiB, so `write_atomic` (`sync_all` + rename) is fast
    // and guarantees a sudden power loss never leaves a 0-byte corrupted sidecar.
    write_atomic(&path, &data)
}

/// Compute how many durable bytes are recorded in `state`, clamped to `part_len`.
pub fn recovered_downloaded_bytes(state: &DownloadState, part_len: u64) -> u64 {
    if state.mode == "chunked" {
        let total = state.total_size.unwrap_or(part_len);
        let next_off = if state.next_offset > 0 {
            state.next_offset.min(total)
        } else if !state.chunks.is_empty() {
            total
        } else {
            0
        };
        let eff_next = next_off.min(part_len);
        let mut remaining_active = 0u64;
        for c in &state.chunks {
            if c.start >= eff_next || c.start > c.end {
                continue;
            }
            let end = c.end.min(eff_next - 1);
            let len = end - c.start + 1;
            let done = c.done.min(len);
            remaining_active = remaining_active.saturating_add(len.saturating_sub(done));
        }
        eff_next.saturating_sub(remaining_active)
    } else if state.single_done > 0 {
        part_len.min(state.single_done)
    } else {
        part_len
    }
}

/// Return available free bytes for the calling user on the filesystem containing `dir`.
pub fn free_disk_space(dir: &Path) -> Option<u64> {
    // Walk up until an existing directory is found (in case `dir` isn't created yet).
    let mut probe = dir;
    while !probe.exists() {
        probe = probe.parent()?;
    }

    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let c_path = CString::new(probe.as_os_str().as_bytes()).ok()?;
        let mut vfs: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut vfs) };
        if rc == 0 {
            Some((vfs.f_bavail as u64).saturating_mul(vfs.f_frsize as u64))
        } else {
            None
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDiskFreeSpaceExW(
                lp_directory_name: *const u16,
                lp_free_bytes_available_to_caller: *mut u64,
                lp_total_number_of_bytes: *mut u64,
                lp_total_number_of_free_bytes: *mut u64,
            ) -> i32;
        }
        let wide: Vec<u16> = probe.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut avail: u64 = 0;
        let mut total: u64 = 0;
        let mut free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free)
        };
        if ok != 0 { Some(avail) } else { None }
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = probe;
        None
    }
}

/// Format a byte count into a human-readable string (e.g. `"199.4 GiB"`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_cover_exactly() {
        let chunks = plan_chunks(1000, 4, 1);
        assert_eq!(chunks.first().unwrap().start, 0);
        assert_eq!(chunks.last().unwrap().end, 999);
        let covered: u64 = chunks.iter().map(|c| c.len()).sum();
        assert_eq!(covered, 1000);
        // contiguous, non-overlapping
        for w in chunks.windows(2) {
            assert_eq!(w[0].end + 1, w[1].start);
        }
    }

    #[test]
    fn small_file_single_chunk() {
        let chunks = plan_chunks(10, 8, 1_000_000);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].end, 9);
    }

    #[test]
    fn empty_file_no_chunks() {
        assert!(plan_chunks(0, 4, 1).is_empty());
    }

    #[test]
    fn not_too_many_chunks() {
        let chunks = plan_chunks(1_000_000, 4, 1);
        assert!(chunks.len() <= 4 * 8, "got {} chunks", chunks.len());
    }

    #[test]
    fn reports_free_disk_space_for_temp_dir() {
        let avail = free_disk_space(&std::env::temp_dir());
        assert!(avail.is_some());
        assert!(avail.unwrap() > 0);
    }
}
