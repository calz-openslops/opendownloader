use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// One segmented byte range `[start, end]` (inclusive end).
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub chunks: Vec<Chunk>,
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
    let chunk_size = if total / chunk_size > connections * 8 { total / (connections * 8) } else { chunk_size };
    let mut chunks = Vec::new();
    let mut start = 0u64;
    while start < total {
        let end = (start + chunk_size - 1).min(total - 1);
        chunks.push(Chunk { start, end, done: 0 });
        start = end + 1;
    }
    chunks
}

/// Atomically write `contents` to `path` (write temp + rename).
pub fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents)?;
        f.flush()?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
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
}
