use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 256 * 1024;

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
    // Strip authKey / password tokens if ever present in URLs or JSON snippets.
    let mut out = msg.to_string();
    for marker in ["authKey=", "\"authKey\":\"", "\"password\":\""] {
        if let Some(idx) = out.find(marker) {
            let start = idx + marker.len();
            let end = out[start..]
                .find(['"', '&', ' ', '\n'])
                .map(|o| start + o)
                .unwrap_or(out.len());
            out.replace_range(start..end, "***");
        }
    }
    out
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
pub fn share_logs() -> Result<String, String> {
    let body = {
        let lock = LOGGER.get().ok_or_else(|| "logger uninitialized".to_string())?;
        let guard = lock.lock().map_err(|_| "logger lock poisoned".to_string())?;
        fs::read_to_string(&guard.data_log).unwrap_or_default()
    };
    if body.is_empty() {
        return Err("log is empty".into());
    }
    let trimmed = if body.len() > 200_000 {
        &body[body.len() - 200_000..]
    } else {
        &body
    };
    let mut resp = ureq::post("https://paste.rs/")
        .header("Content-Type", "text/plain; charset=utf-8")
        .send(trimmed)
        .map_err(|e| format!("upload failed: {e}"))?;
    let url = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("read reply failed: {e}"))?;
    Ok(url.trim().to_string())
}
