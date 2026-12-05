//! Isolated out-of-process pure-Rust P2P torrent streaming worker for Nier TV.
//! Spawned ONLY when playing a P2P torrent link and killed immediately on player exit.
//! Uses 0 MB RAM / 0% CPU during Debrid playback, and isolates torrent networking & storage
//! cleanly from the UI process.
#![deny(dead_code, unused_imports, unused_variables)]

use nier_p2p::{P2pConfig, P2pServer};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Set once the server is up; before that, a closed stdin ends the process directly.
static SERVING: AtomicBool = AtomicBool::new(false);

fn main() {
    let mut cfg = P2pConfig::default();
    let mut exit_with_parent = false;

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
            "--exit-with-parent" => exit_with_parent = true,
            _ => {}
        }
    }

    if cfg.source.trim().is_empty() {
        eprintln!("Usage: nier-p2p --hash <infohash|magnet> [--idx <n>] [--cache <dir>]");
        std::process::exit(2);
    }

    // With --exit-with-parent the app holds our stdin open. It closes when the app exits *or
    // is killed* (webOS kills apps without warning), so we stop instead of downloading orphaned
    // in the background. Watched from the start: the app can die while a torrent is looked up.
    let parent_gone = exit_with_parent.then(|| {
        let (tx, rx) = mpsc::channel::<()>();
        let window = cfg.cache_dir.join("window");
        thread::spawn(move || {
            let mut stdin = io::stdin();
            let mut buf = [0u8; 64];
            while matches!(stdin.read(&mut buf), Ok(n) if n > 0) {}
            if tx.send(()).is_err() || !SERVING.load(Ordering::SeqCst) {
                // Still starting: nothing will drop the server, so clean up and leave now.
                let _ = std::fs::remove_dir_all(&window);
                std::process::exit(0);
            }
        });
        rx
    });

    let server = match P2pServer::start(cfg) {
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
    SERVING.store(true, Ordering::SeqCst);

    // Keep serving local HTTP Range requests until playback ends.
    if let Some(rx) = parent_gone {
        let _ = rx.recv();
        drop(server); // stops the session and removes the downloaded pieces
        return;
    }
    let _server = server;
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}
