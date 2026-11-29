//! Dynamic `libmpv-2.dll` OpenGL hardware video backend for Windows.
//! - Loads `libmpv-2.dll` / `mpv-2.dll` at runtime (zero import .lib needed at compile time).
//! - Uses `mpv_render_context` OpenGL callback (`vo=libmpv`, `hwdec=auto-safe`, `tone-mapping=auto`)
//!   for D3D11/DXVA2 4K HDR / Dolby Vision / HEVC / AV1 playback directly inside the OpenGL backbuffer.
//! - Graceful degradation if DLL is missing (shows clean error instead of crashing).
#![allow(non_camel_case_types, clippy::missing_safety_doc)]

use crate::win32::{gl_get_proc_address, GetProcAddress, HMODULE, LoadLibraryA, LoadLibraryW};
use nier_core::log;
use nier_platform::video::{MediaTrack, VideoBackend, VideoSnapshot, VideoState};
use serde_json::Value;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::time::Instant;

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_EVENT_NONE: c_int = 0;
const MPV_EVENT_START_FILE: c_int = 6;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_EVENT_PLAYBACK_RESTART: c_int = 21;

const MPV_END_FILE_REASON_EOF: c_int = 0;
const MPV_END_FILE_REASON_ERROR: c_int = 4;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;

type MpvHandle = c_void;
type MpvRenderContext = c_void;

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}

#[repr(C)]
struct MpvRenderParam {
    type_: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenGlInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
    extra_exts: *const c_char,
}

#[repr(C)]
struct MpvOpenGlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

type FnMpvCreate = unsafe extern "C" fn() -> *mut MpvHandle;
type FnMpvInitialize = unsafe extern "C" fn(*mut MpvHandle) -> c_int;
type FnMpvTerminateDestroy = unsafe extern "C" fn(*mut MpvHandle);
type FnMpvSetOptionString = unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnMpvCommand = unsafe extern "C" fn(*mut MpvHandle, *const *const c_char) -> c_int;
type FnMpvSetProperty = unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvSetPropertyString = unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnMpvGetProperty = unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvGetPropertyString = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char;
type FnMpvFree = unsafe extern "C" fn(*mut c_void);
type FnMpvWaitEvent = unsafe extern "C" fn(*mut MpvHandle, f64) -> *mut MpvEvent;
type FnMpvRenderContextCreate =
    unsafe extern "C" fn(*mut *mut MpvRenderContext, *mut MpvHandle, *const MpvRenderParam) -> c_int;
type FnMpvRenderContextRender =
    unsafe extern "C" fn(*mut MpvRenderContext, *const MpvRenderParam) -> c_int;
type FnMpvRenderContextFree = unsafe extern "C" fn(*mut MpvRenderContext);

struct MpvFns {
    create: FnMpvCreate,
    initialize: FnMpvInitialize,
    terminate_destroy: FnMpvTerminateDestroy,
    set_option_string: FnMpvSetOptionString,
    command: FnMpvCommand,
    set_property: FnMpvSetProperty,
    set_property_string: FnMpvSetPropertyString,
    get_property: FnMpvGetProperty,
    get_property_string: FnMpvGetPropertyString,
    free: FnMpvFree,
    wait_event: FnMpvWaitEvent,
    render_create: FnMpvRenderContextCreate,
    render: FnMpvRenderContextRender,
    render_free: FnMpvRenderContextFree,
}

unsafe extern "C" fn mpv_gl_loader(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    gl_get_proc_address(CStr::from_ptr(name)) as *mut c_void
}

unsafe fn load_sym<T: Copy>(h: HMODULE, name: &CStr) -> Option<T> {
    let p = GetProcAddress(h, name.as_ptr());
    if p.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&p))
    }
}

fn load_mpv_dll() -> Option<MpvFns> {
    unsafe {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));

        let mut h: HMODULE = std::ptr::null_mut();
        for name in ["libmpv-2.dll", "mpv-2.dll"] {
            let full = exe_dir.join(name);
            if full.is_file() {
                let wide: Vec<u16> = full
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                h = LoadLibraryW(wide.as_ptr());
                if !h.is_null() {
                    break;
                }
            }
        }
        if h.is_null() {
            h = LoadLibraryA(c"libmpv-2.dll".as_ptr());
        }
        if h.is_null() {
            h = LoadLibraryA(c"mpv-2.dll".as_ptr());
        }
        if h.is_null() {
            return None;
        }

        Some(MpvFns {
            create: load_sym(h, c"mpv_create")?,
            initialize: load_sym(h, c"mpv_initialize")?,
            terminate_destroy: load_sym(h, c"mpv_terminate_destroy")?,
            set_option_string: load_sym(h, c"mpv_set_option_string")?,
            command: load_sym(h, c"mpv_command")?,
            set_property: load_sym(h, c"mpv_set_property")?,
            set_property_string: load_sym(h, c"mpv_set_property_string")?,
            get_property: load_sym(h, c"mpv_get_property")?,
            get_property_string: load_sym(h, c"mpv_get_property_string")?,
            free: load_sym(h, c"mpv_free")?,
            wait_event: load_sym(h, c"mpv_wait_event")?,
            render_create: load_sym(h, c"mpv_render_context_create")?,
            render: load_sym(h, c"mpv_render_context_render")?,
            render_free: load_sym(h, c"mpv_render_context_free")?,
        })
    }
}

pub struct MpvVideo {
    fns: Option<MpvFns>,
    ctx: *mut MpvHandle,
    gl_ctx: *mut MpvRenderContext,
    snap: VideoSnapshot,
    audio_mpv_ids: Vec<i64>,
    text_mpv_ids: Vec<i64>,
    pending_seek: Option<(f64, Instant)>,
    last_poll: Instant,
    muted: bool,
    last_volume: u8,
}

impl MpvVideo {
    pub fn new() -> Self {
        Self {
            fns: None,
            ctx: std::ptr::null_mut(),
            gl_ctx: std::ptr::null_mut(),
            snap: VideoSnapshot::default(),
            audio_mpv_ids: Vec::new(),
            text_mpv_ids: Vec::new(),
            pending_seek: None,
            last_poll: Instant::now(),
            muted: false,
            last_volume: 100,
        }
    }

    fn set_opt(&self, name: &CStr, val: &CStr) {
        if let Some(ref fns) = self.fns {
            if !self.ctx.is_null() {
                unsafe {
                    (fns.set_option_string)(self.ctx, name.as_ptr(), val.as_ptr());
                }
            }
        }
    }

    fn set_prop_str(&self, name: &CStr, val: &str) {
        if let Some(ref fns) = self.fns {
            if !self.ctx.is_null() {
                if let Ok(cv) = CString::new(val) {
                    unsafe {
                        (fns.set_property_string)(self.ctx, name.as_ptr(), cv.as_ptr());
                    }
                }
            }
        }
    }

    fn get_double(&self, name: &CStr) -> Option<f64> {
        let fns = self.fns.as_ref()?;
        if self.ctx.is_null() {
            return None;
        }
        let mut val: f64 = 0.0;
        let r = unsafe {
            (fns.get_property)(
                self.ctx,
                name.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut val as *mut f64).cast(),
            )
        };
        if r >= 0 { Some(val) } else { None }
    }

    fn get_flag(&self, name: &CStr) -> Option<bool> {
        let fns = self.fns.as_ref()?;
        if self.ctx.is_null() {
            return None;
        }
        let mut val: c_int = 0;
        let r = unsafe {
            (fns.get_property)(
                self.ctx,
                name.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut val as *mut c_int).cast(),
            )
        };
        if r >= 0 { Some(val != 0) } else { None }
    }

    fn get_i64(&self, name: &CStr) -> Option<i64> {
        let fns = self.fns.as_ref()?;
        if self.ctx.is_null() {
            return None;
        }
        let mut val: i64 = 0;
        let r = unsafe {
            (fns.get_property)(
                self.ctx,
                name.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut val as *mut i64).cast(),
            )
        };
        if r >= 0 { Some(val) } else { None }
    }

    fn get_string(&self, name: &CStr) -> Option<String> {
        let fns = self.fns.as_ref()?;
        if self.ctx.is_null() {
            return None;
        }
        unsafe {
            let ptr = (fns.get_property_string)(self.ctx, name.as_ptr());
            if ptr.is_null() {
                return None;
            }
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (fns.free)(ptr.cast());
            Some(s)
        }
    }

    fn refresh_tracks(&mut self) {
        let Some(raw) = self.get_string(c"track-list") else {
            return;
        };
        let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) else {
            return;
        };
        self.snap.audio_tracks.clear();
        self.snap.text_tracks.clear();
        self.audio_mpv_ids.clear();
        self.text_mpv_ids.clear();

        for item in arr {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            let id = item.get("id").and_then(Value::as_i64).unwrap_or(0);
            let selected = item.get("selected").and_then(Value::as_bool).unwrap_or(false);
            let lang = item.get("lang").and_then(Value::as_str).unwrap_or("").to_string();
            let title = item
                .get("title")
                .or_else(|| item.get("codec"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            if kind == "audio" {
                let idx = self.snap.audio_tracks.len();
                if selected {
                    self.snap.current_audio = idx;
                }
                self.audio_mpv_ids.push(id);
                self.snap.audio_tracks.push(MediaTrack { index: idx, language: lang, title });
            } else if kind == "sub" {
                let idx = self.snap.text_tracks.len();
                if selected {
                    self.snap.current_text = idx as i32;
                }
                self.text_mpv_ids.push(id);
                self.snap.text_tracks.push(MediaTrack { index: idx, language: lang, title });
            }
        }
    }

    fn issue_seek(&self, sec: f64) {
        if let Some(ref fns) = self.fns {
            if !self.ctx.is_null() {
                if let Ok(pos) = CString::new(format!("{:.2}", sec.max(0.0))) {
                    let args = [
                        c"seek".as_ptr(),
                        pos.as_ptr(),
                        c"absolute".as_ptr(),
                        std::ptr::null(),
                    ];
                    unsafe {
                        (fns.command)(self.ctx, args.as_ptr());
                    }
                }
            }
        }
    }
}

impl VideoBackend for MpvVideo {
    fn init(&mut self, _app_id: &str, _surf_w: i32, _surf_h: i32) -> bool {
        // libmpv requires C numeric locale ('.' decimal separator) before mpv_create/mpv_initialize.
        extern "C" {
            fn setlocale(category: c_int, locale: *const c_char) -> *const c_char;
        }
        unsafe {
            setlocale(4, c"C".as_ptr()); // LC_NUMERIC = 4 on Windows CRT
        }
        let Some(fns) = load_mpv_dll() else {
            log::write_line("video", "libmpv-2.dll not found (UI mode active)");
            return false;
        };

        unsafe {
            let ctx = (fns.create)();
            if ctx.is_null() {
                log::write_line("video", "mpv_create failed");
                return false;
            }
            self.fns = Some(fns);
            self.ctx = ctx;

            self.set_opt(c"vo", c"libmpv");
            self.set_opt(c"hwdec", c"auto-safe");
            self.set_opt(c"gpu-api", c"opengl");
            self.set_opt(c"idle", c"yes");
            self.set_opt(c"keep-open", c"no");
            self.set_opt(c"osc", c"no");
            self.set_opt(c"osd-level", c"0");
            self.set_opt(c"input-default-bindings", c"no");
            self.set_opt(c"input-vo-keyboard", c"no");
            self.set_opt(c"sid", c"no");
            self.set_opt(c"cache", c"yes");
            self.set_opt(c"demuxer-max-bytes", c"128MiB");
            self.set_opt(c"network-timeout", c"30");
            self.set_opt(c"tone-mapping", c"auto");

            let fns_ref = self.fns.as_ref().unwrap();
            if (fns_ref.initialize)(self.ctx) < 0 {
                log::write_line("video", "mpv_initialize failed");
                (fns_ref.terminate_destroy)(self.ctx);
                self.ctx = std::ptr::null_mut();
                return false;
            }

            let mut init_gl = MpvOpenGlInitParams {
                get_proc_address: mpv_gl_loader,
                get_proc_address_ctx: std::ptr::null_mut(),
                extra_exts: std::ptr::null(),
            };
            let params = [
                MpvRenderParam {
                    type_: MPV_RENDER_PARAM_API_TYPE,
                    data: c"opengl".as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                    data: (&mut init_gl as *mut MpvOpenGlInitParams).cast(),
                },
                MpvRenderParam {
                    type_: MPV_RENDER_PARAM_INVALID,
                    data: std::ptr::null_mut(),
                },
            ];
            let r = (fns_ref.render_create)(&mut self.gl_ctx, self.ctx, params.as_ptr());
            if r < 0 || self.gl_ctx.is_null() {
                log::write_line("video", &format!("mpv_render_context_create failed ({r})"));
                (fns_ref.terminate_destroy)(self.ctx);
                self.ctx = std::ptr::null_mut();
                return false;
            }
            log::write_line("video", "libmpv OpenGL hardware backend ready");
            true
        }
    }

    fn set_loading(&mut self) {
        self.snap = VideoSnapshot {
            state: VideoState::Loading,
            ..Default::default()
        };
    }

    fn load(&mut self, url: &str, start_sec: f64, volume_pct: Option<u8>) {
        self.pending_seek = None;
        self.audio_mpv_ids.clear();
        self.text_mpv_ids.clear();
        self.snap = VideoSnapshot {
            state: VideoState::Loading,
            position_s: start_sec.max(0.0),
            ..Default::default()
        };

        let Some(cmd_fn) = self.fns.as_ref().map(|f| f.command) else {
            self.snap.state = VideoState::Error;
            self.snap.error_msg = "libmpv-2.dll missing".into();
            return;
        };
        if self.ctx.is_null() {
            self.snap.state = VideoState::Error;
            self.snap.error_msg = "mpv not initialized".into();
            return;
        }

        if let Some(v) = volume_pct {
            // Temporary override (e.g., 70% hover trailer) — do NOT overwrite saved `last_volume`.
            let vol = if self.muted { 0 } else { v.min(100) };
            self.set_prop_str(c"volume", &vol.to_string());
        } else {
            let vol = if self.muted { 0 } else { self.last_volume };
            self.set_prop_str(c"volume", &vol.to_string());
        }

        if start_sec > 2.0 {
            self.set_prop_str(c"start", &format!("{start_sec:.1}"));
        } else {
            self.set_prop_str(c"start", "none");
        }
        self.set_prop_str(c"pause", "no");
        self.set_prop_str(c"sid", "no");

        match CString::new(url) {
            Ok(c_url) => {
                let args = [
                    c"loadfile".as_ptr(),
                    c_url.as_ptr(),
                    c"replace".as_ptr(),
                    std::ptr::null(),
                ];
                let r = unsafe { cmd_fn(self.ctx, args.as_ptr()) };
                if r < 0 {
                    self.snap.state = VideoState::Error;
                    self.snap.error_msg = format!("mpv loadfile failed ({r})");
                }
            }
            Err(_) => {
                self.snap.state = VideoState::Error;
                self.snap.error_msg = "invalid stream URL".into();
            }
        }
    }

    fn unload(&mut self) {
        self.pending_seek = None;
        self.snap = VideoSnapshot::default();
        self.audio_mpv_ids.clear();
        self.text_mpv_ids.clear();
        if let Some(ref fns) = self.fns {
            if !self.ctx.is_null() {
                let args = [c"stop".as_ptr(), std::ptr::null()];
                unsafe {
                    (fns.command)(self.ctx, args.as_ptr());
                }
            }
        }
    }

    fn toggle_pause(&mut self) {
        let now_paused = self.snap.state != VideoState::Paused;
        self.set_paused(now_paused);
    }

    fn set_paused(&mut self, paused: bool) {
        if self.ctx.is_null()
            || matches!(self.snap.state, VideoState::Idle | VideoState::Loading)
        {
            return;
        }
        let Some(ref fns) = self.fns else { return };
        let mut flag: c_int = if paused { 1 } else { 0 };
        unsafe {
            (fns.set_property)(
                self.ctx,
                c"pause".as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut flag as *mut c_int).cast(),
            );
        }
        self.snap.state = if paused { VideoState::Paused } else { VideoState::Playing };
    }

    fn seek_debounced(&mut self, target_sec: f64) {
        let clamped = if self.snap.duration_s > 0.0 {
            target_sec.clamp(0.0, (self.snap.duration_s - 1.0).max(0.0))
        } else {
            target_sec.max(0.0)
        };
        self.snap.position_s = clamped;
        self.pending_seek = Some((clamped, Instant::now() + std::time::Duration::from_millis(120)));
    }

    fn seek_immediate(&mut self, target_sec: f64) {
        let clamped = if self.snap.duration_s > 0.0 {
            target_sec.clamp(0.0, (self.snap.duration_s - 1.0).max(0.0))
        } else {
            target_sec.max(0.0)
        };
        self.snap.position_s = clamped;
        self.pending_seek = None;
        self.issue_seek(clamped);
    }

    fn pump(&mut self) {
        if let Some((sec, fire_at)) = self.pending_seek {
            if Instant::now() >= fire_at {
                self.pending_seek = None;
                self.issue_seek(sec);
            }
        }

        if self.ctx.is_null() {
            return;
        }
        let Some(wait_ev) = self.fns.as_ref().map(|f| f.wait_event) else {
            return;
        };

        let mut need_tracks = false;
        loop {
            let ev_ptr = unsafe { wait_ev(self.ctx, 0.0) };
            if ev_ptr.is_null() {
                break;
            }
            let ev = unsafe { &*ev_ptr };
            if ev.event_id == MPV_EVENT_NONE {
                break;
            }
            if self.snap.state == VideoState::Idle {
                // Drain stale events from a previously unloaded stream without mutating Idle state.
                continue;
            }
            match ev.event_id {
                MPV_EVENT_START_FILE => {
                    self.snap.state = VideoState::Loading;
                }
                MPV_EVENT_FILE_LOADED | MPV_EVENT_PLAYBACK_RESTART => {
                    self.snap.state = if self.get_flag(c"pause").unwrap_or(false) {
                        VideoState::Paused
                    } else {
                        VideoState::Playing
                    };
                    need_tracks = true;
                }
                MPV_EVENT_END_FILE => {
                    if !ev.data.is_null() {
                        let ef = unsafe { &*(ev.data as *const MpvEventEndFile) };
                        if ef.reason == MPV_END_FILE_REASON_EOF {
                            self.snap.state = VideoState::Ended;
                        } else if ef.reason == MPV_END_FILE_REASON_ERROR {
                            self.snap.state = VideoState::Error;
                            self.snap.error_msg = format!("mpv error {}", ef.error);
                        }
                    }
                }
                _ => {}
            }
        }
        if need_tracks {
            self.refresh_tracks();
        }

        // Poll lightweight playback stats at ~15 Hz while active.
        if self.snap.state != VideoState::Idle && self.last_poll.elapsed().as_millis() >= 66 {
            self.last_poll = Instant::now();
            if self.pending_seek.is_none() {
                if let Some(pos) = self.get_double(c"time-pos") {
                    self.snap.position_s = pos.max(0.0);
                }
            }
            if let Some(dur) = self.get_double(c"duration") {
                if dur > 0.0 {
                    self.snap.duration_s = dur;
                }
            }
            if let Some(buf) = self.get_double(c"demuxer-cache-time") {
                self.snap.buffered_end_s = buf;
            }
            if let Some(w) = self.get_i64(c"video-params/w") {
                self.snap.width = w as i32;
            }
            if let Some(h) = self.get_i64(c"video-params/h") {
                self.snap.height = h as i32;
            }
            let paused_cache = self.get_flag(c"paused-for-cache").unwrap_or(false);
            let paused = self.get_flag(c"pause").unwrap_or(false);
            if paused_cache && matches!(self.snap.state, VideoState::Playing | VideoState::Loading) {
                self.snap.state = VideoState::Buffering;
            } else if !paused_cache && self.snap.state == VideoState::Buffering {
                self.snap.state = if paused { VideoState::Paused } else { VideoState::Playing };
            }
            if self.snap.audio_tracks.is_empty() && self.snap.duration_s > 0.0 {
                self.refresh_tracks();
            }
        }
    }

    fn select_audio(&mut self, index: usize) {
        self.snap.current_audio = index;
        if let Some(&mpv_id) = self.audio_mpv_ids.get(index) {
            self.set_prop_str(c"aid", &mpv_id.to_string());
        }
    }

    fn select_embedded_text(&mut self, index: i32) {
        self.snap.current_text = index;
        if index < 0 {
            self.set_prop_str(c"sid", "no");
        } else if let Some(&mpv_id) = self.text_mpv_ids.get(index as usize) {
            self.set_prop_str(c"sid", &mpv_id.to_string());
        }
    }

    fn apply_aspect(&mut self, mode: u8) {
        match mode {
            1 => {
                // Fill
                self.set_prop_str(c"panscan", "1.0");
                self.set_prop_str(c"video-zoom", "0.0");
            }
            2 => {
                // Zoom
                self.set_prop_str(c"panscan", "0.0");
                self.set_prop_str(c"video-zoom", "0.22");
            }
            _ => {
                // Original
                self.set_prop_str(c"panscan", "0.0");
                self.set_prop_str(c"video-zoom", "0.0");
            }
        }
    }

    fn set_volume(&mut self, volume_pct: u8) {
        let clamped = volume_pct.min(100);
        if clamped == 0 {
            self.muted = true;
        } else {
            self.last_volume = clamped;
            self.muted = false;
        }
        self.set_prop_str(c"volume", &clamped.to_string());
    }

    fn snapshot(&self) -> VideoSnapshot {
        self.snap.clone()
    }

    fn render_frame_if_needed(&mut self, fbo: u32, drawable_w: i32, drawable_h: i32) -> bool {
        if self.gl_ctx.is_null() {
            return false;
        }
        if !matches!(
            self.snap.state,
            VideoState::Playing | VideoState::Paused | VideoState::Buffering
        ) {
            return false;
        }
        let Some(ref fns) = self.fns else {
            return false;
        };
        let mut gl_fbo = MpvOpenGlFbo {
            fbo: fbo as c_int,
            w: drawable_w.max(1),
            h: drawable_h.max(1),
            internal_format: 0,
        };
        let mut flip_y: c_int = 1;
        let mut block_target_time: c_int = 0;
        let params = [
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&mut gl_fbo as *mut MpvOpenGlFbo).cast(),
            },
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip_y as *mut c_int).cast(),
            },
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block_target_time as *mut c_int).cast(),
            },
            MpvRenderParam {
                type_: MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        unsafe { (fns.render)(self.gl_ctx, params.as_ptr()) >= 0 }
    }
}

impl Drop for MpvVideo {
    fn drop(&mut self) {
        if let Some(ref fns) = self.fns {
            unsafe {
                if !self.gl_ctx.is_null() {
                    (fns.render_free)(self.gl_ctx);
                    self.gl_ctx = std::ptr::null_mut();
                }
                if !self.ctx.is_null() {
                    (fns.terminate_destroy)(self.ctx);
                    self.ctx = std::ptr::null_mut();
                }
            }
        }
    }
}
