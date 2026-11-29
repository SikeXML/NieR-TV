use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 256 * 1024;
const SHARE_TAIL_BYTES: usize = 48 * 1024;

struct Logger {
    data_log: PathBuf,
    tmp_log: PathBuf,
}

static LOGGER: OnceLock<Mutex<Logger>> = OnceLock::new();

pub fn init(app_id: &str, data_dir: &Path) {
    let data_log = data_dir.join("nier.log");
    let tmp_log = std::env::temp_dir().join(format!("{app_id}.log"));
    let _ = fs::create_dir_all(data_dir);

    // Rotate kept log if > 256 KB so TV flash is never filled.
    if let Ok(meta) = fs::metadata(&data_log) {
        if meta.len() > MAX_LOG_BYTES {
            let prev = data_dir.join("nier.prev.log");
            let _ = fs::rename(&data_log, prev);
        }
    }
    let _ = fs::write(&tmp_log, b"");

    let _ = LOGGER.set(Mutex::new(Logger { data_log, tmp_log }));

    // Install crash-safe panic hook so any fatal panic is persisted for Share Logs.
    std::panic::set_hook(Box::new(|info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        write_line("CRASH", &format!("panic at {loc}: {info}"));
    }));
}

fn scrub(msg: &str) -> String {
    // Strip authKey / password tokens wherever present in URLs or JSON snippets.
    let mut out = msg.to_string();
    for marker in ["authKey=", "\"authKey\":\"", "\"password\":\""] {
        let mut cursor = 0;
        while let Some(rel) = out[cursor..].find(marker) {
            let start = cursor + rel + marker.len();
            let end = out[start..]
                .find(['"', '&', ' ', '\n'])
                .map(|o| start + o)
                .unwrap_or(out.len());
            out.replace_range(start..end, "***");
            cursor = start + 3;
        }
    }
    out
}

fn utf8_tail(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len() - max_bytes;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    // Snap forward to the next newline for clean log output when possible.
    if let Some(nl) = s[start..].find('\n') {
        if start + nl + 1 < s.len() {
            return &s[start + nl + 1..];
        }
    }
    &s[start..]
}

fn parse_paste_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let first_line = trimmed.lines().next().unwrap_or("").trim();
    if first_line.starts_with("https://") || first_line.starts_with("http://") {
        Some(first_line.to_string())
    } else {
        None
    }
}

pub fn write_line(tag: &str, msg: &str) {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let clean = scrub(msg);
    let line = format!("{ts} [{tag}] {clean}\n");
    if let Some(lock) = LOGGER.get() {
        if let Ok(guard) = lock.lock() {
            for p in [&guard.tmp_log, &guard.data_log] {
                if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
                    let _ = f.write_all(line.as_bytes());
                }
            }
        }
    }
}

/// On-demand Share Logs upload (0 background CPU/RAM; only runs when triggered in Settings).
/// Uses a multi-host fallback chain (dpaste.com -> dpaste.org -> paste.c-net.org -> paste.rs)
/// so a single paste host outage or 500 error never breaks log sharing.
pub fn share_logs() -> Result<String, String> {
    let body = {
        let lock = LOGGER.get().ok_or_else(|| "logger uninitialized".to_string())?;
        let guard = lock.lock().map_err(|_| "logger lock poisoned".to_string())?;
        fs::read_to_string(&guard.data_log).unwrap_or_default()
    };
    upload_log_text(&body)
}

pub fn upload_log_text(body: &str) -> Result<String, String> {
    if body.trim().is_empty() {
        return Err("log is empty".into());
    }
    let trimmed = utf8_tail(body, SHARE_TAIL_BYTES);
    let agent = crate::http::agent();
    let encoded = crate::http::url_encode(trimmed);
    let mut last_err = String::from("upload failed");

    // 1. paste.c-net.org (fast plain-text POST -> 200 + clean URL)
    match agent
        .post("https://paste.c-net.org/")
        .header("Content-Type", "text/plain; charset=utf-8")
        .send(trimmed)
    {
        Ok(mut resp) => {
            if let Ok(text) = resp.body_mut().read_to_string() {
                if let Some(url) = parse_paste_url(&text) {
                    return Ok(url);
                }
            }
        }
        Err(e) => last_err = format!("paste.c-net.org: {e}"),
    }

    // 2. dpaste.com API v2 (returns 201 + plain URL)
    let form_dpaste_com = format!("content={encoded}&expiry_days=7");
    match agent
        .post("https://dpaste.com/api/v2/")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(&form_dpaste_com)
    {
        Ok(mut resp) => {
            if let Ok(text) = resp.body_mut().read_to_string() {
                if let Some(url) = parse_paste_url(&text) {
                    return Ok(url);
                }
            }
        }
        Err(e) => last_err = format!("dpaste.com: {e}"),
    }

    // 3. dpaste.org API (returns 200 + plain URL)
    let form_dpaste_org = format!("content={encoded}&format=url&expires=604800");
    match agent
        .post("https://dpaste.org/api/")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(&form_dpaste_org)
    {
        Ok(mut resp) => {
            if let Ok(text) = resp.body_mut().read_to_string() {
                if let Some(url) = parse_paste_url(&text) {
                    return Ok(url);
                }
            }
        }
        Err(e) => last_err = format!("dpaste.org: {e}"),
    }

    // 4. paste.rs (plain text POST fallback)
    match agent
        .post("https://paste.rs/")
        .header("Content-Type", "text/plain; charset=utf-8")
        .send(trimmed)
    {
        Ok(mut resp) => {
            if let Ok(text) = resp.body_mut().read_to_string() {
                if let Some(url) = parse_paste_url(&text) {
                    return Ok(url);
                }
            }
        }
        Err(e) => last_err = format!("paste.rs: {e}"),
    }

    Err(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_tail_never_panics_on_multibyte_boundary() {
        let line = "12345 [info] Nier TV · S01E01 ✓\n";
        let big = line.repeat(20);
        for cap in [1, 2, 3, 10, 25, 31, 32, 33, 64] {
            let tail = utf8_tail(&big, cap);
            assert!(tail.len() <= cap || tail.is_empty());
        }
    }

    #[test]
    fn scrub_redacts_multiple_secrets() {
        let s = scrub("url?authKey=secret1&x=1 \"password\":\"hunter2\" authKey=secret2");
        assert!(!s.contains("secret1"));
        assert!(!s.contains("hunter2"));
        assert!(!s.contains("secret2"));
    }

    #[test]
    fn parse_paste_url_validates_scheme() {
        assert_eq!(
            parse_paste_url("https://dpaste.com/ABC123\n").as_deref(),
            Some("https://dpaste.com/ABC123")
        );
        assert!(parse_paste_url("<html>500 Error</html>").is_none());
    }

    #[test]
    #[ignore]
    fn live_upload_log_text_succeeds() {
        let url = upload_log_text("1700000000 [test] Nier TV share logs smoke test\n")
            .expect("live share_logs upload must succeed");
        eprintln!("uploaded log url: {url}");
        assert!(url.starts_with("https://"));
    }
}
