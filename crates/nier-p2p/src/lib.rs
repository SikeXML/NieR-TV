//! Pure-Rust open-source BitTorrent-to-HTTP Range streaming engine powered by `librqbit`.
//! Zero proprietary shared libraries, zero OpenSSL, works identically on LG webOS, Windows, and Android.
//! - Resolves magnet/info-hash metadata via DHT + public UDP/HTTPS trackers.
//! - Selects only the requested (or largest video) file so other files in season packs are never downloaded.
//! - Serves `GET`/`HEAD /stream` with RFC 9110 `Range` (`206 Partial Content`) + DLNA headers and
//!   dynamic sequential piece prioritization on seek.
//! - Exposes `GET /stats` (peers, seeders, speed, progress) and `GET /health`.
#![deny(dead_code, unused_imports, unused_variables)]

use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ManagedTorrent, Session,
    SessionOptions,
};
use serde_json::json;
use std::fs;
use std::io::SeekFrom;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const DEFAULT_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.bittor.pw:1337/announce",
    "https://tracker.tamersunion.org:443/announce",
];

#[derive(Debug, Clone)]
pub struct P2pConfig {
    /// Info-hash hex (40 chars) or full `magnet:?xt=...` URI.
    pub source: String,
    /// Optional explicit file index inside the torrent.
    pub file_idx: Option<u32>,
    /// Temporary cache directory (cleaned before start and on shutdown).
    pub cache_dir: PathBuf,
    /// Upload rate limit in bytes/sec (default 128 KiB/s).
    pub upload_limit_bps: u32,
    /// Timeout waiting for torrent metadata from peers/DHT.
    pub metadata_timeout: Duration,
}

impl Default for P2pConfig {
    fn default() -> Self {
        Self {
            source: String::new(),
            file_idx: None,
            cache_dir: std::env::temp_dir().join("nier-p2p"),
            upload_limit_bps: 128 * 1024,
            metadata_timeout: Duration::from_secs(45),
        }
    }
}

#[derive(Debug, Clone)]
pub struct P2pStreamInfo {
    pub stream_url: String,
    pub stats_url: String,
    pub file_idx: usize,
    pub file_name: String,
    pub file_bytes: u64,
}

pub struct P2pServer {
    pub info: P2pStreamInfo,
    shutdown_tx: watch::Sender<bool>,
    payload_dir: PathBuf,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl P2pServer {
    /// Starts the BitTorrent session and local HTTP Range server on a background Tokio runtime.
    /// Blocks until metadata is resolved and the local HTTP stream URL is ready to accept connections.
    pub fn start(cfg: P2pConfig) -> Result<Self, String> {
        let payload_dir = cfg.cache_dir.join("window");
        let _ = fs::remove_dir_all(&payload_dir);
        fs::create_dir_all(&payload_dir).map_err(|e| format!("create cache dir: {e}"))?;

        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<P2pStreamInfo, String>>();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let payload_clone = payload_dir.clone();

        let worker = std::thread::Builder::new()
            .name("nier-p2p".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("tokio runtime: {e}")));
                        return;
                    }
                };
                rt.block_on(run_server(cfg, payload_clone, ready_tx, shutdown_rx));
            })
            .map_err(|e| format!("spawn p2p thread: {e}"))?;

        match ready_rx.recv() {
            Ok(Ok(info)) => Ok(Self {
                info,
                shutdown_tx,
                payload_dir,
                worker: Some(worker),
            }),
            Ok(Err(e)) => {
                let _ = shutdown_tx.send(true);
                let _ = worker.join();
                let _ = fs::remove_dir_all(&payload_dir);
                Err(e)
            }
            Err(_) => {
                let _ = shutdown_tx.send(true);
                let _ = worker.join();
                let _ = fs::remove_dir_all(&payload_dir);
                Err("p2p worker terminated unexpectedly".into())
            }
        }
    }

    pub fn stop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        let _ = fs::remove_dir_all(&self.payload_dir);
    }
}

impl Drop for P2pServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn build_magnet_uri(source: &str) -> Result<String, String> {
    let trimmed = source.trim();
    if trimmed.starts_with("magnet:?") {
        return Ok(trimmed.to_string());
    }
    if trimmed.len() < 32 {
        return Err("invalid info hash".into());
    }
    let mut uri = format!("magnet:?xt=urn:btih:{}", trimmed.to_ascii_lowercase());
    for tr in DEFAULT_TRACKERS {
        uri.push_str("&tr=");
        for b in tr.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                uri.push(b as char);
            } else {
                uri.push_str(&format!("%{b:02X}"));
            }
        }
    }
    Ok(uri)
}

pub fn is_video_ext(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    [".mkv", ".mp4", ".avi", ".mov", ".webm", ".m4v", ".ts", ".m2ts"]
        .iter()
        .any(|ext| low.ends_with(ext))
}

pub fn mime_for_filename(path: &str) -> &'static str {
    let low = path.to_ascii_lowercase();
    if low.ends_with(".mkv") {
        "video/x-matroska"
    } else if low.ends_with(".mp4") || low.ends_with(".m4v") {
        "video/mp4"
    } else if low.ends_with(".webm") {
        "video/webm"
    } else if low.ends_with(".avi") {
        "video/x-msvideo"
    } else if low.ends_with(".mov") {
        "video/quicktime"
    } else if low.ends_with(".ts") || low.ends_with(".m2ts") {
        "video/mp2t"
    } else {
        "application/octet-stream"
    }
}

/// Picks `want_idx` when valid; otherwise picks the largest non-sample video file (falling back to largest file).
pub fn select_video_file(files: &[(String, u64)], want_idx: Option<u32>) -> Option<usize> {
    if files.is_empty() {
        return None;
    }
    if let Some(idx) = want_idx {
        if (idx as usize) < files.len() {
            return Some(idx as usize);
        }
    }
    // Prefer largest non-sample video file.
    let non_sample_vid = files
        .iter()
        .enumerate()
        .filter(|(_, (name, _))| {
            let low = name.to_ascii_lowercase();
            is_video_ext(&low) && !low.contains("sample")
        })
        .max_by_key(|(_, (_, sz))| *sz)
        .map(|(i, _)| i);
    if non_sample_vid.is_some() {
        return non_sample_vid;
    }
    // Fallback to any video file.
    let any_vid = files
        .iter()
        .enumerate()
        .filter(|(_, (name, _))| is_video_ext(name))
        .max_by_key(|(_, (_, sz))| *sz)
        .map(|(i, _)| i);
    if any_vid.is_some() {
        return any_vid;
    }
    // Fallback to largest file overall.
    files
        .iter()
        .enumerate()
        .max_by_key(|(_, (_, sz))| *sz)
        .map(|(i, _)| i)
}

/// Parses an RFC 9110 single byte-range header (`Range: bytes=START-END`, `bytes=START-`, `bytes=-SUFFIX`).
/// Returns `Ok(Some((start, end_inclusive)))`, `Ok(None)` if no Range header was present, or `Err(())` for 416.
#[allow(clippy::result_unit_err)]
pub fn parse_byte_range(header: Option<&str>, total_len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(raw) = header else {
        return Ok(None);
    };
    if total_len == 0 {
        return Err(());
    }
    let val = raw.trim();
    let spec = val
        .strip_prefix("bytes=")
        .or_else(|| val.strip_prefix("BYTES="))
        .ok_or(())?;
    // Handle only the first range if comma-separated.
    let first = spec.split(',').next().unwrap_or("").trim();
    let (s_part, e_part) = first.split_once('-').ok_or(())?;
    let s_part = s_part.trim();
    let e_part = e_part.trim();

    if s_part.is_empty() {
        // Suffix range: bytes=-N
        let suffix: u64 = e_part.parse().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        let start = total_len.saturating_sub(suffix);
        return Ok(Some((start, total_len - 1)));
    }

    let start: u64 = s_part.parse().map_err(|_| ())?;
    if start >= total_len {
        return Err(());
    }
    let end = if e_part.is_empty() {
        total_len - 1
    } else {
        let parsed: u64 = e_part.parse().map_err(|_| ())?;
        if parsed < start {
            return Err(());
        }
        parsed.min(total_len - 1)
    };
    Ok(Some((start, end)))
}

async fn run_server(
    cfg: P2pConfig,
    payload_dir: PathBuf,
    ready_tx: std::sync::mpsc::Sender<Result<P2pStreamInfo, String>>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let magnet = match build_magnet_uri(&cfg.source) {
        Ok(m) => m,
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return;
        }
    };

    let mut session_opts = SessionOptions {
        dht: Some(DhtSessionConfig {
            bootstrap_addrs: None,
            port: None,
            persistence: None,
        }),
        persistence: None,
        disable_local_service_discovery: true,
        fastresume: false,
        ratelimits: LimitsConfig {
            upload_bps: NonZeroU32::new(cfg.upload_limit_bps),
            download_bps: None,
        },
        peer_limit: Some(48),
        client_name_and_version: Some(format!("NierTV {}", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    };
    session_opts.trackers = DEFAULT_TRACKERS
        .iter()
        .filter_map(|t| t.parse().ok())
        .collect();

    let session = match Session::new_with_opts(payload_dir.clone(), session_opts).await {
        Ok(s) => s,
        Err(e) => {
            let _ = ready_tx.send(Err(format!("session init: {e}")));
            return;
        }
    };

    // Stage 1: Resolve torrent metadata & file list without writing any files yet.
    let list_fut = session.add_torrent(
        AddTorrent::from_url(magnet.clone()),
        Some(AddTorrentOptions {
            list_only: true,
            overwrite: true,
            ..Default::default()
        }),
    );
    let list_resp = match tokio::time::timeout(cfg.metadata_timeout, list_fut).await {
        Ok(Ok(AddTorrentResponse::ListOnly(l))) => l,
        Ok(Ok(_)) => {
            let _ = ready_tx.send(Err("unexpected add_torrent response".into()));
            return;
        }
        Ok(Err(e)) => {
            let _ = ready_tx.send(Err(format!("metadata fetch: {e}")));
            return;
        }
        Err(_) => {
            let _ = ready_tx.send(Err("metadata timeout".into()));
            return;
        }
    };

    let files: Vec<(String, u64)> = list_resp
        .info
        .iter_file_details()
        .map(|d| (d.filename.to_string(), d.len))
        .collect();
    let Some(chosen_idx) = select_video_file(&files, cfg.file_idx) else {
        let _ = ready_tx.send(Err("torrent contains no files".into()));
        return;
    };
    let (file_name, file_bytes) = files[chosen_idx].clone();

    // Stage 2: Start downloading strictly the chosen file, reusing resolved bytes & seen peers!
    let add_src = if !list_resp.torrent_bytes.is_empty() {
        AddTorrent::from_bytes(list_resp.torrent_bytes)
    } else {
        AddTorrent::from_url(magnet)
    };
    let trackers_vec: Vec<String> = DEFAULT_TRACKERS.iter().map(|s| (*s).to_string()).collect();
    let handle = match session
        .add_torrent(
            add_src,
            Some(AddTorrentOptions {
                paused: false,
                overwrite: true,
                only_files: Some(vec![chosen_idx]),
                initial_peers: if list_resp.seen_peers.is_empty() {
                    None
                } else {
                    Some(list_resp.seen_peers)
                },
                trackers: Some(trackers_vec),
                ..Default::default()
            }),
        )
        .await
    {
        Ok(resp) => match resp.into_handle() {
            Some(h) => h,
            None => {
                let _ = ready_tx.send(Err("failed to acquire torrent handle".into()));
                return;
            }
        },
        Err(e) => {
            let _ = ready_tx.send(Err(format!("start torrent: {e}")));
            return;
        }
    };

    if let Err(e) = tokio::time::timeout(Duration::from_secs(20), handle.wait_until_initialized())
        .await
        .map_err(|_| "torrent init timeout".to_string())
        .and_then(|r| r.map_err(|e| format!("torrent init: {e}")))
    {
        let _ = ready_tx.send(Err(e));
        return;
    }

    let listener = match TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await {
        Ok(l) => l,
        Err(e) => {
            let _ = ready_tx.send(Err(format!("bind local http: {e}")));
            return;
        }
    };
    let port = match listener.local_addr() {
        Ok(a) => a.port(),
        Err(e) => {
            let _ = ready_tx.send(Err(format!("local addr: {e}")));
            return;
        }
    };

    let info = P2pStreamInfo {
        stream_url: format!("http://127.0.0.1:{port}/stream"),
        stats_url: format!("http://127.0.0.1:{port}/stats"),
        file_idx: chosen_idx,
        file_name: file_name.clone(),
        file_bytes,
    };
    if ready_tx.send(Ok(info)).is_err() {
        return;
    }

    let shared = Arc::new(HttpContext {
        handle,
        file_idx: chosen_idx,
        file_name,
        file_bytes,
    });

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _)) => {
                        let ctx = Arc::clone(&shared);
                        tokio::spawn(async move {
                            let _ = handle_http_client(stream, ctx).await;
                        });
                    }
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
        }
    }

    session.stop().await;
}

struct HttpContext {
    handle: Arc<ManagedTorrent>,
    file_idx: usize,
    file_name: String,
    file_bytes: u64,
}

async fn handle_http_client(mut sock: TcpStream, ctx: Arc<HttpContext>) -> Result<(), std::io::Error> {
    let _ = sock.set_nodelay(true);
    let mut req_buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 1024];
    loop {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        req_buf.extend_from_slice(&tmp[..n]);
        if req_buf.windows(4).any(|w| w == b"\r\n\r\n") || req_buf.len() >= 16384 {
            break;
        }
    }

    let req_str = String::from_utf8_lossy(&req_buf);
    let mut lines = req_str.split("\r\n");
    let first_line = lines.next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let clean_path = path.split('?').next().unwrap_or(path);

    let mut range_hdr: Option<String> = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range_hdr = Some(v.trim().to_string());
            }
        }
    }

    if clean_path == "/health" {
        let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
        sock.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    if clean_path == "/stats" {
        let st = ctx.handle.stats();
        let (peers, seeders, down_bps, up_bps) = match st.live {
            Some(ref live) => (
                live.snapshot.peer_stats.live,
                live.snapshot.peer_stats.live_seeders,
                live.download_speed.as_bytes(),
                live.upload_speed.as_bytes(),
            ),
            None => (0, 0, 0, 0),
        };
        let pct = if st.total_bytes > 0 {
            (st.progress_bytes as f64 / st.total_bytes as f64) * 100.0
        } else {
            0.0
        };
        let body = json!({
            "peers": peers,
            "seeders": seeders,
            "download_bps": down_bps,
            "upload_bps": up_bps,
            "progress_pct": pct,
            "downloaded_bytes": st.progress_bytes,
            "total_bytes": st.total_bytes,
            "file_name": ctx.file_name,
            "file_bytes": ctx.file_bytes,
        })
        .to_string();
        let hdr = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        sock.write_all(hdr.as_bytes()).await?;
        sock.write_all(body.as_bytes()).await?;
        return Ok(());
    }

    if !clean_path.starts_with("/stream") {
        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        sock.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    if method != "GET" && method != "HEAD" {
        let resp = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        sock.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    let total = ctx.file_bytes;
    let parsed_range = match parse_byte_range(range_hdr.as_deref(), total) {
        Ok(r) => r,
        Err(()) => {
            let resp = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            sock.write_all(resp.as_bytes()).await?;
            return Ok(());
        }
    };

    let mime = mime_for_filename(&ctx.file_name);
    let (status_line, start, length, content_range_line) = match parsed_range {
        Some((s, e)) => (
            "HTTP/1.1 206 Partial Content",
            s,
            e - s + 1,
            format!("Content-Range: bytes {s}-{e}/{total}\r\n"),
        ),
        None => ("HTTP/1.1 200 OK", 0, total, String::new()),
    };

    let headers = format!(
        "{status_line}\r\n\
         Content-Type: {mime}\r\n\
         Accept-Ranges: bytes\r\n\
         Content-Length: {length}\r\n\
         {content_range_line}\
         transferMode.dlna.org: Streaming\r\n\
         contentFeatures.dlna.org: DLNA.ORG_OP=01;DLNA.ORG_CI=0\r\n\
         Connection: close\r\n\r\n"
    );
    sock.write_all(headers.as_bytes()).await?;
    sock.flush().await?;

    if method == "HEAD" || length == 0 {
        return Ok(());
    }

    let mut stream = match Arc::clone(&ctx.handle).stream(ctx.file_idx).await {
        Ok(s) => s,
        Err(_) => return Ok(()),
    };
    if start > 0 && stream.seek(SeekFrom::Start(start)).await.is_err() {
        return Ok(());
    }

    let mut remaining = length;
    let mut chunk = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let want = (remaining as usize).min(chunk.len());
        let n = stream.read(&mut chunk[..want]).await?;
        if n == 0 {
            break;
        }
        sock.write_all(&chunk[..n]).await?;
        remaining -= n as u64;
    }
    let _ = sock.flush().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_http_byte_ranges() {
        assert_eq!(parse_byte_range(None, 1000), Ok(None));
        assert_eq!(parse_byte_range(Some("bytes=0-"), 1000), Ok(Some((0, 999))));
        assert_eq!(parse_byte_range(Some("bytes=0-99"), 1000), Ok(Some((0, 99))));
        assert_eq!(parse_byte_range(Some("bytes=500-9999"), 1000), Ok(Some((500, 999))));
        assert_eq!(parse_byte_range(Some("bytes=-256"), 1000), Ok(Some((744, 999))));
        assert_eq!(parse_byte_range(Some("bytes=1000-"), 1000), Err(()));
        assert_eq!(parse_byte_range(Some("bytes=500-400"), 1000), Err(()));
    }

    #[test]
    fn selects_largest_non_sample_video() {
        let files = vec![
            ("sample.mkv".to_string(), 80_000_000),
            ("readme.txt".to_string(), 1_024),
            ("Movie.2024.1080p.mkv".to_string(), 2_400_000_000),
            ("Subs/eng.srt".to_string(), 55_000),
        ];
        assert_eq!(select_video_file(&files, None), Some(2));
        assert_eq!(select_video_file(&files, Some(0)), Some(0));
        assert_eq!(select_video_file(&files, Some(99)), Some(2));
    }

    #[test]
    fn detects_video_mimes() {
        assert_eq!(mime_for_filename("Show.S01E01.MKV"), "video/x-matroska");
        assert_eq!(mime_for_filename("bbb.mp4"), "video/mp4");
        assert_eq!(mime_for_filename("clip.webm"), "video/webm");
    }
}
