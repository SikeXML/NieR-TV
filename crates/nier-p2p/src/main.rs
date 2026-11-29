//! Isolated out-of-process pure-Rust P2P torrent streaming worker for Nier TV.
//! Spawned ONLY when playing a P2P torrent link and killed immediately on player exit.
//! Uses 0 MB RAM / 0% CPU during Debrid playback, and isolates torrent networking & storage
//! cleanly from the UI process.
#![deny(dead_code, unused_imports, unused_variables)]

use nier_p2p::{P2pConfig, P2pServer};
use std::io::{self, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

fn main() {
    let mut cfg = P2pConfig::default();

    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--hash" | "--magnet" => {
                if let Some(v) = args.next() {
                    cfg.source = v;
                }
            }
            "--idx" => {
                if let Some(v) = args.next() {
                    cfg.file_idx = v.parse().ok();
                }
            }
            "--cache" => {
                if let Some(v) = args.next() {
                    cfg.cache_dir = PathBuf::from(v);
                }
            }
            _ => {}
        }
    }

    if cfg.source.trim().is_empty() {
        eprintln!("Usage: nier-p2p --hash <infohash|magnet> [--idx <n>] [--cache <dir>]");
        std::process::exit(2);
    }

    let _server = match P2pServer::start(cfg) {
        Ok(srv) => {
            let _ = writeln!(io::stdout(), "READY {}", srv.info.stream_url);
            let _ = io::stdout().flush();
            srv
        }
        Err(e) => {
            eprintln!("[nier-p2p] error: {e}");
            std::process::exit(11);
        }
    };

    // Keep serving local HTTP Range requests until parent terminates us on playback exit.
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}
