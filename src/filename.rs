use percent_encoding::percent_decode_str;
use std::path::{Path, PathBuf};

/// Sanitize a filename for Linux: strip directory components, NULs and control chars,
/// avoid empty/`.`/`..`, and truncate to a safe length.
pub fn sanitize(name: &str) -> String {
    // Take only the final path component; handle both `/` and `\`.
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch == '\0' || ch.is_control() {
            continue;
        }
        out.push(ch);
    }
    let trimmed = out.trim_matches(|c| c == ' ' || c == '.').to_string();
    let mut cleaned = if trimmed.is_empty() { "download".to_string() } else { trimmed };
    if cleaned == "." || cleaned == ".." {
        cleaned = "download".to_string();
    }
    // Keep well under NAME_MAX (255 bytes); truncate on a char boundary.
    truncate_chars(&cleaned, 200)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max).collect()
}

/// Parse a `Content-Disposition` header value and extract a filename.
/// Supports `filename="..."`, `filename=...`, and RFC 5987 `filename*=UTF-8''...`.
pub fn parse_content_disposition(value: &str) -> Option<String> {
    let mut filename: Option<String> = None;
    let mut filename_star: Option<String> = None;

    for part in split_disposition_params(value) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        // split on first '='
        let (key, val) = match part.split_once('=') {
            Some(kv) => kv,
            None => continue,
        };
        let key = key.trim().to_ascii_lowercase();
        let val = val.trim().trim_matches('"').to_string();
        match key.as_str() {
            "filename" => {
                if !val.is_empty() {
                    filename = Some(val);
                }
            }
            "filename*" => {
                // RFC 5987 form: charset'lang'value
                let mut it = val.splitn(3, '\'');
                let _charset = it.next();
                let _lang = it.next();
                if let Some(data) = it.next() {
                    let decoded = percent_decode_str(data).decode_utf8_lossy().to_string();
                    if !decoded.is_empty() {
                        filename_star = Some(decoded);
                    }
                }
            }
            _ => {}
        }
    }

    // `filename*` takes precedence per RFC 5987.
    filename_star.or(filename).map(|s| sanitize(&s)).filter(|s| !s.is_empty())
}

/// Split disposition params on `;` but not inside quotes.
fn split_disposition_params(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in value.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                cur.push(ch);
            }
            ';' if !in_quotes => {
                parts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    parts
}

/// Extract a filename from a URL path (percent-decoded). Returns `None` if there is no usable segment.
pub fn filename_from_url(url: &url::Url) -> Option<String> {
    let seg = url.path_segments()?.filter(|s| !s.is_empty()).next_back()?;
    let decoded = percent_decode_str(seg).decode_utf8_lossy().to_string();
    let name = sanitize(&decoded);
    if name == "download" && decoded.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// Produce a non-colliding path in `dir` for `name`, appending ` (n)` before the extension.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = Path::new(name).extension().and_then(|s| s.to_str());
    for n in 1..10_000 {
        let new_name = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let candidate = dir.join(new_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem} ({})", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_paths() {
        assert_eq!(sanitize("a/b/c.txt"), "c.txt");
        assert_eq!(sanitize("..\\evil.sh"), "evil.sh");
        assert_eq!(sanitize(".."), "download");
        assert_eq!(sanitize(""), "download");
        assert_eq!(sanitize(" leading.txt "), "leading.txt");
    }

    #[test]
    fn parses_content_disposition() {
        assert_eq!(
            parse_content_disposition("attachment; filename=\"report.pdf\""),
            Some("report.pdf".into())
        );
        assert_eq!(
            parse_content_disposition("attachment; filename=plain.zip"),
            Some("plain.zip".into())
        );
        assert_eq!(
            parse_content_disposition("attachment; filename*=UTF-8''%E2%82%AC%20rates.csv"),
            Some("€ rates.csv".into())
        );
        assert_eq!(parse_content_disposition("inline"), None);
    }

    #[test]
    fn filename_from_url_path() {
        let u = url::Url::parse("https://example.com/files/my%20file.tar.gz?x=1").unwrap();
        assert_eq!(filename_from_url(&u), Some("my file.tar.gz".into()));
        let root = url::Url::parse("https://example.com/").unwrap();
        assert_eq!(filename_from_url(&root), None);
    }
}
