use crate::error::DownloadError;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT_ENCODING, CONTENT_DISPOSITION, RETRY_AFTER};
use reqwest::{Client, StatusCode, Url};
use std::time::Duration;

/// Information gathered by probing a URL before starting a download.
#[derive(Debug, Clone)]
pub struct Probe {
    pub total_size: Option<u64>,
    pub accept_ranges: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub suggested_filename: Option<String>,
    #[allow(dead_code)]
    pub content_type: Option<String>,
    pub final_url: Url,
}

/// Build a shared reqwest client.
///
/// NOTE: we deliberately do NOT enable gzip/brotli/deflate. Auto-decompression would break
/// `Content-Length` and `Range` semantics. We request `Accept-Encoding: identity`.
pub fn build_client() -> reqwest::Result<Client> {
    Client::builder()
        .user_agent(concat!("OpenDownloader/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30)) // stall detection: max idle time per read
        .pool_max_idle_per_host(64)
        .pool_idle_timeout(Duration::from_secs(60))
        .tcp_keepalive(Some(Duration::from_secs(30)))
        .http2_adaptive_window(true)
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
}

/// Apply per-request headers (referer, cookies, custom) + `Accept-Encoding: identity`.
pub fn base_headers(extra: &HeaderMap) -> HeaderMap {
    let mut h = extra.clone();
    h.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    h
}

/// Probe a URL to learn size, range support, validators, and a suggested filename.
pub async fn probe(client: &Client, url: &str, extra: &HeaderMap) -> Result<Probe, DownloadError> {
    let url = Url::parse(url).map_err(|e| DownloadError::Url(e.to_string()))?;
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(DownloadError::Url(format!("unsupported scheme '{other}'"))),
    }

    // First try a cheap HEAD.
    let head = client.head(url.clone()).headers(base_headers(extra)).send().await;
    if let Ok(resp) = head {
        if resp.status().is_success() {
            let p = probe_from_headers(resp.status(), resp.headers(), resp.url().clone(), None);
            // If we learned the total size (and range support isn't contradicted), we're done.
            if p.total_size.is_some() {
                return Ok(p);
            }
            // else fall through to a ranged GET to learn the length / test range support.
        }
        // Some servers reject HEAD (405) but allow GET; fall through.
    }

    // Fall back to GET with `Range: bytes=0-0` to test range support + learn total size.
    let mut range_headers = base_headers(extra);
    range_headers.insert(reqwest::header::RANGE, HeaderValue::from_static("bytes=0-0"));
    let resp = client
        .get(url.clone())
        .headers(range_headers)
        .send()
        .await
        .map_err(crate::error::map_reqwest_error)?;

    let status = resp.status();
    if !status.is_success() {
        return Err(status_error(status, resp.headers()));
    }

    let headers = resp.headers().clone();
    let final_url = resp.url().clone();
    // We don't need the body; dropping `resp` cancels it.
    let mut probe = probe_from_headers(status, &headers, final_url, None);

    if status == StatusCode::PARTIAL_CONTENT {
        // `Accept-Ranges` may be absent; a 206 + `Content-Range` proves range support.
        probe.accept_ranges = true;
        // `Content-Range` total is authoritative; it overrides the tiny `Content-Length` of this 1-byte reply.
        match parse_content_range_total(&headers) {
            Some(total) => probe.total_size = Some(total),
            None => probe.total_size = None, // unknown total
        }
    } else {
        // Server ignored `Range` (returned 200): full body length is total; range support isn't proven.
        // `total_size` from `Content-Length` already set by probe_from_headers.
    }
    Ok(probe)
}

fn probe_from_headers(
    _status: StatusCode,
    headers: &HeaderMap,
    final_url: Url,
    _unused: Option<()>,
) -> Probe {
    let header = |name: reqwest::header::HeaderName| -> Option<String> {
        headers.get(name).and_then(|v| v.to_str().ok()).map(|s| s.to_string())
    };

    let accept_ranges = header(reqwest::header::ACCEPT_RANGES)
        .map(|v| v.eq_ignore_ascii_case("bytes"))
        .unwrap_or(false);

    let total_size = headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());

    let suggested_filename = header(CONTENT_DISPOSITION)
        .and_then(|v| crate::filename::parse_content_disposition(&v))
        .or_else(|| crate::filename::filename_from_url(&final_url));

    Probe {
        total_size,
        accept_ranges,
        etag: header(reqwest::header::ETAG),
        last_modified: header(reqwest::header::LAST_MODIFIED),
        suggested_filename,
        content_type: header(reqwest::header::CONTENT_TYPE),
        final_url,
    }
}

/// `Content-Range: bytes 0-0/12345` -> total `12345`. `*` total -> None.
fn parse_content_range_total(headers: &HeaderMap) -> Option<u64> {
    let v = headers.get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let total = v.rsplit('/').next()?.trim();
    if total == "*" {
        None
    } else {
        total.parse::<u64>().ok()
    }
}

pub fn status_error(status: StatusCode, headers: &HeaderMap) -> DownloadError {
    let retry_after_ms = headers
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_retry_after_ms);
    DownloadError::Status { code: status.as_u16(), retry_after_ms }
}

/// Parse `Retry-After` (seconds integer or HTTP-date). We support integer seconds; dates fall back to None.
fn parse_retry_after_ms(v: &str) -> Option<u64> {
    let v = v.trim();
    if let Ok(secs) = v.parse::<u64>() {
        return Some(secs.saturating_mul(1000));
    }
    None
}

/// Convert a simple `name: value` map into reqwest headers.
pub fn headers_from_pairs(pairs: &[(String, String)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (k, v) in pairs {
        if let (Ok(name), Ok(value)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
            map.insert(name, value);
        }
    }
    map
}
