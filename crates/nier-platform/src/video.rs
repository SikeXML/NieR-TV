//! Cross-platform video backend trait supporting both underlay hardware planes
//! (LG webOS Luna, Android Media3 SurfaceView) and OpenGL render-callback playback (Windows libmpv).

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum VideoState {
    Idle,
    Loading,
    Buffering,
    Playing,
    Paused,
    Ended,
    Error,
}

#[derive(Debug, Clone)]
pub struct MediaTrack {
    pub index: usize,
    pub language: String,
    pub title: String,
}

#[derive(Debug, Clone)]
pub struct VideoSnapshot {
    pub state: VideoState,
    pub position_s: f64,
    pub duration_s: f64,
    pub buffered_end_s: f64,
    pub width: i32,
    pub height: i32,
    pub audio_tracks: Vec<MediaTrack>,
    pub text_tracks: Vec<MediaTrack>,
    pub current_audio: usize,
    pub current_text: i32,
    pub error_msg: String,
    pub pipeline_died: bool,
    pub audio_unsupported: bool,
}

impl Default for VideoSnapshot {
    fn default() -> Self {
        Self {
            state: VideoState::Idle,
            position_s: 0.0,
            duration_s: 0.0,
            buffered_end_s: 0.0,
            width: 0,
            height: 0,
            audio_tracks: Vec::new(),
            text_tracks: Vec::new(),
            current_audio: 0,
            current_text: -1,
            error_msg: String::new(),
            pipeline_died: false,
            audio_unsupported: false,
        }
    }
}

pub trait VideoBackend {
    fn init(&mut self, app_id: &str, surf_w: i32, surf_h: i32) -> bool;
    fn set_loading(&mut self);
    fn load(&mut self, url: &str, start_sec: f64, volume_pct: Option<u8>);
    fn unload(&mut self);
    fn toggle_pause(&mut self);
    fn set_paused(&mut self, paused: bool);
    fn seek_debounced(&mut self, target_sec: f64);
    fn seek_immediate(&mut self, target_sec: f64) {
        self.seek_debounced(target_sec);
    }
    fn pump(&mut self);
    fn select_audio(&mut self, index: usize);
    fn select_embedded_text(&mut self, index: i32);
    fn apply_aspect(&mut self, mode: u8);
    fn set_volume(&mut self, _volume_pct: u8) {}
    fn set_video_rect(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) {}
    fn snapshot(&self) -> VideoSnapshot;
    /// For OpenGL-composited backends (e.g. libmpv): renders current video frame into `fbo`
    /// and returns `true`. Underlay backends return `false`.
    fn render_frame_if_needed(&mut self, _fbo: u32, _drawable_w: i32, _drawable_h: i32) -> bool {
        false
    }
}

/// No-op backend for headless tests or platforms without video initialization.
#[derive(Default)]
pub struct NullVideoBackend {
    snap: VideoSnapshot,
}

impl VideoBackend for NullVideoBackend {
    fn init(&mut self, _app_id: &str, _surf_w: i32, _surf_h: i32) -> bool {
        true
    }
    fn set_loading(&mut self) {
        self.snap = VideoSnapshot {
            state: VideoState::Loading,
            ..Default::default()
        };
    }
    fn load(&mut self, _url: &str, start_sec: f64, _volume_pct: Option<u8>) {
        self.snap = VideoSnapshot {
            state: VideoState::Loading,
            position_s: start_sec.max(0.0),
            ..Default::default()
        };
    }
    fn unload(&mut self) {
        self.snap = VideoSnapshot::default();
    }
    fn toggle_pause(&mut self) {
        self.snap.state = match self.snap.state {
            VideoState::Paused => VideoState::Playing,
            VideoState::Playing => VideoState::Paused,
            other => other,
        };
    }
    fn set_paused(&mut self, paused: bool) {
        if matches!(self.snap.state, VideoState::Playing | VideoState::Paused) {
            self.snap.state = if paused { VideoState::Paused } else { VideoState::Playing };
        }
    }
    fn seek_debounced(&mut self, target_sec: f64) {
        self.snap.position_s = target_sec.max(0.0);
    }
    fn pump(&mut self) {}
    fn select_audio(&mut self, index: usize) {
        self.snap.current_audio = index;
    }
    fn select_embedded_text(&mut self, index: i32) {
        self.snap.current_text = index;
    }
    fn apply_aspect(&mut self, _mode: u8) {}
    fn snapshot(&self) -> VideoSnapshot {
        self.snap.clone()
    }
}
