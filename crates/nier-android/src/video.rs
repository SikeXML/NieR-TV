//! Android Media3/ExoPlayer bridge + on-demand in-process pure-Rust `nier-p2p` streaming.
//! - Queues JSON commands drained each frame by Kotlin's `MainActivity` on the Android UI thread
//!   (zero JNI thread-attach issues or UI-thread deadlocks).
//! - For `p2p://<hash>[?idx=N]` URIs, launches `nier_p2p::P2pServer` on a worker thread and feeds
//!   the local `http://127.0.0.1:<port>/stream` URL straight to ExoPlayer; immediately shuts down
//!   `P2pServer` on `unload()` so idle RAM is 0 MB.

use nier_p2p::{P2pConfig, P2pServer};
use nier_platform::video::{MediaTrack, VideoBackend, VideoSnapshot, VideoState};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub struct AndroidVideoBridge {
    pub snap: VideoSnapshot,
    pub cmds: Vec<Value>,
}

impl Default for AndroidVideoBridge {
    fn default() -> Self {
        Self {
            snap: VideoSnapshot::default(),
            cmds: Vec::new(),
        }
    }
}

struct P2pStartResult {
    gen: u64,
    start_sec: f64,
    volume_pct: Option<u8>,
    result: Result<P2pServer, String>,
}

pub struct AndroidVideo {
    bridge: Arc<Mutex<AndroidVideoBridge>>,
    cache_dir: PathBuf,
    pending_seek: Option<(f64, Instant)>,
    p2p_gen: u64,
    p2p_server: Option<P2pServer>,
    p2p_rx: Option<mpsc::Receiver<P2pStartResult>>,
}

impl AndroidVideo {
    pub fn new(bridge: Arc<Mutex<AndroidVideoBridge>>, cache_dir: PathBuf) -> Self {
        Self {
            bridge,
            cache_dir,
            pending_seek: None,
            p2p_gen: 0,
            p2p_server: None,
            p2p_rx: None,
        }
    }

    fn push_cmd(&self, cmd: Value) {
        if let Ok(mut b) = self.bridge.lock() {
            b.cmds.push(cmd);
        }
    }

    fn stop_p2p(&mut self) {
        self.p2p_gen = self.p2p_gen.wrapping_add(1);
        self.p2p_rx = None;
        if let Some(mut srv) = self.p2p_server.take() {
            // Stop off the GL render thread so UI never hitches on Back press.
            std::thread::spawn(move || srv.stop());
        }
    }
}

impl VideoBackend for AndroidVideo {
    fn init(&mut self, _app_id: &str, _surf_w: i32, _surf_h: i32) -> bool {
        true
    }

    fn set_loading(&mut self) {
        if let Ok(mut b) = self.bridge.lock() {
            b.snap = VideoSnapshot {
                state: VideoState::Loading,
                ..Default::default()
            };
        }
    }

    fn load(&mut self, url: &str, start_sec: f64, volume_pct: Option<u8>) {
        self.pending_seek = None;
        self.stop_p2p();

        if let Ok(mut b) = self.bridge.lock() {
            b.snap = VideoSnapshot {
                state: VideoState::Loading,
                position_s: start_sec.max(0.0),
                ..Default::default()
            };
        }

        if let Some(rest) = url.strip_prefix("p2p://") {
            let (hash, idx) = match rest.split_once("?idx=") {
                Some((h, i)) => (h.to_string(), i.parse::<u32>().ok()),
                None => (rest.to_string(), None),
            };
            self.p2p_gen = self.p2p_gen.wrapping_add(1);
            let gen = self.p2p_gen;
            let cache_dir = self.cache_dir.join("p2p-tmp");
            let (tx, rx) = mpsc::channel();
            self.p2p_rx = Some(rx);
            std::thread::spawn(move || {
                let cfg = P2pConfig {
                    source: hash,
                    file_idx: idx,
                    cache_dir,
                    ..Default::default()
                };
                let result = P2pServer::start(cfg);
                let _ = tx.send(P2pStartResult {
                    gen,
                    start_sec,
                    volume_pct,
                    result,
                });
            });
            return;
        }

        self.push_cmd(json!({
            "cmd": "load",
            "url": url,
            "startMs": (start_sec.max(0.0) * 1000.0) as i64,
            "volume": volume_pct,
        }));
    }

    fn unload(&mut self) {
        self.pending_seek = None;
        self.stop_p2p();
        if let Ok(mut b) = self.bridge.lock() {
            b.snap = VideoSnapshot::default();
            b.cmds.push(json!({ "cmd": "unload" }));
        }
    }

    fn toggle_pause(&mut self) {
        let now_paused = self
            .bridge
            .lock()
            .map(|b| b.snap.state != VideoState::Paused)
            .unwrap_or(false);
        self.set_paused(now_paused);
    }

    fn set_paused(&mut self, paused: bool) {
        if let Ok(mut b) = self.bridge.lock() {
            if b.snap.state == VideoState::Idle {
                return;
            }
            b.snap.state = if paused { VideoState::Paused } else { VideoState::Playing };
            b.cmds.push(json!({ "cmd": if paused { "pause" } else { "play" } }));
        }
    }

    fn seek_debounced(&mut self, target_sec: f64) {
        if let Ok(mut b) = self.bridge.lock() {
            let clamped = if b.snap.duration_s > 0.0 {
                target_sec.clamp(0.0, (b.snap.duration_s - 1.0).max(0.0))
            } else {
                target_sec.max(0.0)
            };
            b.snap.position_s = clamped;
            self.pending_seek = Some((clamped, Instant::now() + Duration::from_millis(160)));
        }
    }

    fn seek_immediate(&mut self, target_sec: f64) {
        let clamped = if let Ok(mut b) = self.bridge.lock() {
            let c = if b.snap.duration_s > 0.0 {
                target_sec.clamp(0.0, (b.snap.duration_s - 1.0).max(0.0))
            } else {
                target_sec.max(0.0)
            };
            b.snap.position_s = c;
            c
        } else {
            target_sec.max(0.0)
        };
        self.pending_seek = None;
        self.push_cmd(json!({ "cmd": "seek", "posMs": (clamped * 1000.0) as i64 }));
    }

    fn pump(&mut self) {
        if let Some((sec, at)) = self.pending_seek {
            if Instant::now() >= at {
                self.pending_seek = None;
                self.push_cmd(json!({ "cmd": "seek", "posMs": (sec * 1000.0) as i64 }));
            }
        }

        if let Some(ref rx) = self.p2p_rx {
            if let Ok(res) = rx.try_recv() {
                self.p2p_rx = None;
                if res.gen == self.p2p_gen {
                    match res.result {
                        Ok(srv) => {
                            let url = srv.info.stream_url.clone();
                            self.p2p_server = Some(srv);
                            self.push_cmd(json!({
                                "cmd": "load",
                                "url": url,
                                "startMs": (res.start_sec.max(0.0) * 1000.0) as i64,
                                "volume": res.volume_pct,
                            }));
                        }
                        Err(e) => {
                            if let Ok(mut b) = self.bridge.lock() {
                                b.snap.state = VideoState::Error;
                                b.snap.error_msg = format!("P2P error: {e}");
                            }
                        }
                    }
                } else if let Ok(mut stale) = res.result {
                    std::thread::spawn(move || stale.stop());
                }
            }
        }
    }

    fn select_audio(&mut self, index: usize) {
        if let Ok(mut b) = self.bridge.lock() {
            b.snap.current_audio = index;
            b.cmds.push(json!({ "cmd": "selectAudio", "index": index }));
        }
    }

    fn select_embedded_text(&mut self, index: i32) {
        if let Ok(mut b) = self.bridge.lock() {
            b.snap.current_text = index;
            b.cmds.push(json!({ "cmd": "selectText", "index": index }));
        }
    }

    fn apply_aspect(&mut self, mode: u8) {
        self.push_cmd(json!({ "cmd": "aspect", "mode": mode }));
    }

    fn set_volume(&mut self, volume_pct: u8) {
        self.push_cmd(json!({ "cmd": "volume", "value": volume_pct.min(100) }));
    }

    fn snapshot(&self) -> VideoSnapshot {
        self.bridge
            .lock()
            .map(|b| b.snap.clone())
            .unwrap_or_default()
    }
}

pub fn apply_exo_state(
    bridge: &Arc<Mutex<AndroidVideoBridge>>,
    state_code: i32,
    pos_s: f64,
    dur_s: f64,
    buf_s: f64,
    width: i32,
    height: i32,
    current_audio: i32,
    current_text: i32,
    tracks_json: Option<&str>,
    error_msg: Option<&str>,
) {
    let Ok(mut b) = bridge.lock() else { return };
    b.snap.state = match state_code {
        1 => VideoState::Loading,
        2 => VideoState::Buffering,
        3 => VideoState::Playing,
        4 => VideoState::Paused,
        5 => VideoState::Ended,
        6 => VideoState::Error,
        _ => VideoState::Idle,
    };
    if pos_s >= 0.0 {
        b.snap.position_s = pos_s;
    }
    if dur_s > 0.0 {
        b.snap.duration_s = dur_s;
    }
    if buf_s >= 0.0 {
        b.snap.buffered_end_s = buf_s;
    }
    if width > 0 {
        b.snap.width = width;
    }
    if height > 0 {
        b.snap.height = height;
    }
    if current_audio >= 0 {
        b.snap.current_audio = current_audio as usize;
    }
    b.snap.current_text = current_text;
    if let Some(err) = error_msg {
        if !err.is_empty() {
            b.snap.error_msg = err.to_string();
        }
    }

    if let Some(raw) = tracks_json {
        if let Ok(v) = serde_json::from_str::<Value>(raw) {
            if let Some(auds) = v.get("audio").and_then(Value::as_array) {
                b.snap.audio_tracks = auds
                    .iter()
                    .enumerate()
                    .map(|(i, t)| MediaTrack {
                        index: i,
                        language: t.get("lang").and_then(Value::as_str).unwrap_or("").to_string(),
                        title: t.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                    })
                    .collect();
            }
            if let Some(subs) = v.get("text").and_then(Value::as_array) {
                b.snap.text_tracks = subs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| MediaTrack {
                        index: i,
                        language: t.get("lang").and_then(Value::as_str).unwrap_or("").to_string(),
                        title: t.get("title").and_then(Value::as_str).unwrap_or("").to_string(),
                    })
                    .collect();
            }
        }
    }
}
