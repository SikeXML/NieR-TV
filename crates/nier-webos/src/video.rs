//! Native LG webOS Luna hardware media pipeline (com.webos.media).
//! - Modern build (webOS 24-26): SDL_webOSCreateExportedWindow + libluna-service2 (native DTS, zero AcbAPI bloat).
//! - Universal build (webOS 3+): adds libAcbAPI video plane fallback for webOS 3/4.
//! - Debounces seeks (350ms) to avoid killing LG's media pipeline, recovers automatically from
//!   "is not running" pipeline deaths, and reports errorCode 600 cleanly without crashing.

use crate::sdl;
pub use nier_platform::video::{MediaTrack, VideoBackend, VideoSnapshot, VideoState};
use serde_json::{json, Value};
#[cfg(feature = "universal")]
use std::ffi::c_long;
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
use std::sync::{Mutex, OnceLock};

#[repr(C)]
struct SdlRect {
    x: c_int,
    y: c_int,
    w: c_int,
    h: c_int,
}

type LsHandle = c_void;
type LsMessage = c_void;
type LsFilterFunc = extern "C" fn(*mut LsHandle, *mut LsMessage, *mut c_void) -> bool;

type FnLsRegister = unsafe extern "C" fn(*const c_char, *mut *mut LsHandle, *mut c_void) -> bool;
type FnLsAttach = unsafe extern "C" fn(*mut LsHandle, *mut c_void, *mut c_void) -> bool;
type FnLsCall = unsafe extern "C" fn(
    *mut LsHandle,
    *const c_char,
    *const c_char,
    Option<LsFilterFunc>,
    *mut c_void,
    *mut c_ulong,
    *mut c_void,
) -> bool;
type FnLsErrInit = unsafe extern "C" fn(*mut c_void) -> bool;
type FnLsErrFree = unsafe extern "C" fn(*mut c_void);
type FnLsPayload = unsafe extern "C" fn(*mut LsMessage) -> *const c_char;
type FnGLoopNew = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
type FnGLoopRun = unsafe extern "C" fn(*mut c_void);
type FnSdlExpCreate = unsafe extern "C" fn(c_int) -> *const c_char;
type FnSdlExpSet = unsafe extern "C" fn(*const c_char, *mut SdlRect, *mut SdlRect) -> c_int;
type FnSdlExpCrop =
    unsafe extern "C" fn(*const c_char, *mut SdlRect, *mut SdlRect, *mut SdlRect) -> c_int;

#[cfg(feature = "universal")]
type FnAcbCreate = unsafe extern "C" fn() -> c_long;
#[cfg(feature = "universal")]
type FnAcbInit = unsafe extern "C" fn(c_long, c_int, *const c_char, *mut c_void) -> bool;
#[cfg(feature = "universal")]
type FnAcbMedia = unsafe extern "C" fn(c_long, *const c_char) -> bool;

struct LunaFns {
    ls_register: FnLsRegister,
    ls_attach: FnLsAttach,
    ls_call: FnLsCall,
    ls_err_init: Option<FnLsErrInit>,
    ls_err_free: Option<FnLsErrFree>,
    ls_payload: FnLsPayload,
    g_loop_new: FnGLoopNew,
    g_loop_run: FnGLoopRun,
    sdl_exp_create: Option<FnSdlExpCreate>,
    sdl_exp_set: Option<FnSdlExpSet>,
    sdl_exp_crop: Option<FnSdlExpCrop>,
    #[cfg(feature = "universal")]
    acb_create: Option<FnAcbCreate>,
    #[cfg(feature = "universal")]
    acb_init: Option<FnAcbInit>,
    #[cfg(feature = "universal")]
    acb_media: Option<FnAcbMedia>,
}

unsafe impl Send for LunaFns {}
unsafe impl Sync for LunaFns {}

struct InternalState {
    app_id: String,
    bus_ptr: usize,
    exp_win: String,
    #[cfg(feature = "universal")]
    acb_handle: c_long,
    session: u32,
    media_id: String,
    current_url: String,
    surf_w: i32,
    surf_h: i32,
    snap: VideoSnapshot,
    pos_updated_at_ms: u32,
    paused_by_us: bool,
    pending_seek: Option<(f64, u32)>,
    pending_volume: Option<u8>,
}

impl Default for InternalState {
    fn default() -> Self {
        Self {
            app_id: "tv.niertv.app".into(),
            bus_ptr: 0,
            exp_win: String::new(),
            #[cfg(feature = "universal")]
            acb_handle: 0,
            session: 1,
            media_id: String::new(),
            current_url: String::new(),
            surf_w: 1920,
            surf_h: 1080,
            snap: VideoSnapshot::default(),
            pos_updated_at_ms: 0,
            paused_by_us: false,
            pending_seek: None,
            pending_volume: None,
        }
    }
}

static FNS: OnceLock<Option<LunaFns>> = OnceLock::new();
static STATE: OnceLock<Mutex<InternalState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<InternalState> {
    STATE.get_or_init(|| Mutex::new(InternalState::default()))
}

#[cfg(unix)]
unsafe fn dlsym_opt<T>(handle: *mut c_void, name: &CStr) -> Option<T> {
    let p = libc::dlsym(handle, name.as_ptr());
    if p.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&p))
    }
}

#[cfg(unix)]
fn load_luna_fns() -> Option<&'static LunaFns> {
    FNS.get_or_init(|| unsafe {
        let ls = libc::dlopen(c"libluna-service2.so.3".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
        let ls = if ls.is_null() {
            libc::dlopen(c"libluna-service2.so".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL)
        } else {
            ls
        };
        if ls.is_null() {
            return None;
        }
        let glib = libc::dlopen(c"libglib-2.0.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
        if glib.is_null() {
            return None;
        }

        let ls_register = dlsym_opt::<FnLsRegister>(ls, c"LSRegister")?;
        let ls_attach = dlsym_opt::<FnLsAttach>(ls, c"LSGmainAttach")?;
        let ls_call = dlsym_opt::<FnLsCall>(ls, c"LSCall")?;
        let ls_payload = dlsym_opt::<FnLsPayload>(ls, c"LSMessageGetPayload")?;
        let ls_err_init = dlsym_opt::<FnLsErrInit>(ls, c"LSErrorInit");
        let ls_err_free = dlsym_opt::<FnLsErrFree>(ls, c"LSErrorFree");
        let g_loop_new = dlsym_opt::<FnGLoopNew>(glib, c"g_main_loop_new")?;
        let g_loop_run = dlsym_opt::<FnGLoopRun>(glib, c"g_main_loop_run")?;

        let sdl_exp_create = dlsym_opt::<FnSdlExpCreate>(libc::RTLD_DEFAULT, c"SDL_webOSCreateExportedWindow");
        let sdl_exp_set = dlsym_opt::<FnSdlExpSet>(libc::RTLD_DEFAULT, c"SDL_webOSSetExportedWindow");
        let sdl_exp_crop = dlsym_opt::<FnSdlExpCrop>(libc::RTLD_DEFAULT, c"SDL_webOSExportedSetCropRegion");

        #[cfg(feature = "universal")]
        let (acb_create, acb_init, acb_media) = {
            let acb = libc::dlopen(c"libAcbAPI.so".as_ptr(), libc::RTLD_NOW);
            if !acb.is_null() {
                (
                    dlsym_opt::<FnAcbCreate>(acb, c"AcbAPI_create"),
                    dlsym_opt::<FnAcbInit>(acb, c"AcbAPI_initialize"),
                    dlsym_opt::<FnAcbMedia>(acb, c"AcbAPI_setMediaId"),
                )
            } else {
                (None, None, None)
            }
        };

        Some(LunaFns {
            ls_register,
            ls_attach,
            ls_call,
            ls_err_init,
            ls_err_free,
            ls_payload,
            g_loop_new,
            g_loop_run,
            sdl_exp_create,
            sdl_exp_set,
            sdl_exp_crop,
            #[cfg(feature = "universal")]
            acb_create,
            #[cfg(feature = "universal")]
            acb_init,
            #[cfg(feature = "universal")]
            acb_media,
        })
    })
    .as_ref()
}

#[cfg(not(unix))]
fn load_luna_fns() -> Option<&'static LunaFns> {
    FNS.get_or_init(|| None).as_ref()
}

fn luna_call(method: &str, payload: &str, cb: Option<LsFilterFunc>, ctx: usize) -> bool {
    let Some(fns) = load_luna_fns() else {
        return false;
    };
    let bus_ptr = state_lock().lock().map(|g| g.bus_ptr).unwrap_or(0);
    if bus_ptr == 0 {
        return false;
    }
    let Ok(uri) = CString::new(format!("luna://com.webos.media/{method}")) else {
        return false;
    };
    let Ok(body) = CString::new(payload) else {
        return false;
    };
    unsafe {
        let mut err = [0u8; 256];
        if let Some(init) = fns.ls_err_init {
            init(err.as_mut_ptr().cast());
        }
        let mut tok: c_ulong = 0;
        let ok = (fns.ls_call)(
            bus_ptr as *mut LsHandle,
            uri.as_ptr(),
            body.as_ptr(),
            cb,
            ctx as *mut c_void,
            &mut tok,
            err.as_mut_ptr().cast(),
        );
        if let Some(free) = fns.ls_err_free {
            free(err.as_mut_ptr().cast());
        }
        ok
    }
}

extern "C" fn on_load_reply(_h: *mut LsHandle, msg: *mut LsMessage, ctx: *mut c_void) -> bool {
    let Some(fns) = load_luna_fns() else {
        return true;
    };
    let payload_str = unsafe {
        let ptr = (fns.ls_payload)(msg);
        if ptr.is_null() {
            return true;
        }
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    };
    let mine = ctx as usize as u32;
    let mid = serde_json::from_str::<Value>(&payload_str)
        .ok()
        .and_then(|v| v.get("mediaId").and_then(Value::as_str).map(String::from))
        .unwrap_or_default();

    let (active_match, pending_vol) = {
        let Ok(mut st) = state_lock().lock() else {
            return true;
        };
        if st.session != mine {
            (false, None)
        } else if mid.is_empty() {
            st.snap.state = VideoState::Error;
            st.snap.error_msg = "Media load failed".into();
            return true;
        } else {
            st.media_id = mid.clone();
            #[cfg(feature = "universal")]
            if st.acb_handle != 0 {
                if let Some(set_mid) = fns.acb_media {
                    if let Ok(cmid) = CString::new(mid.as_str()) {
                        unsafe { set_mid(st.acb_handle, cmid.as_ptr()) };
                    }
                }
            }
            (true, st.pending_volume.take())
        }
    };

    if !active_match {
        if !mid.is_empty() {
            let _ = luna_call("unload", &json!({ "mediaId": mid }).to_string(), None, 0);
        }
        return true;
    }

    let _ = luna_call(
        "notifyForeground",
        &json!({ "connectionId": mid }).to_string(),
        None,
        0,
    );
    let _ = luna_call(
        "subscribe",
        &json!({ "mediaId": mid }).to_string(),
        Some(on_media_event),
        mine as usize,
    );
    if let Some(vol) = pending_vol {
        let _ = luna_call(
            "setVolume",
            &json!({ "mediaId": mid, "volume": vol, "ease": { "duration": 350, "type": "Linear" } }).to_string(),
            None,
            0,
        );
    }
    let _ = luna_call("play", &json!({ "mediaId": mid }).to_string(), None, 0);
    true
}

extern "C" fn on_media_event(_h: *mut LsHandle, msg: *mut LsMessage, ctx: *mut c_void) -> bool {
    let Some(fns) = load_luna_fns() else {
        return true;
    };
    let payload_str = unsafe {
        let ptr = (fns.ls_payload)(msg);
        if ptr.is_null() {
            return true;
        }
        CStr::from_ptr(ptr).to_string_lossy().into_owned()
    };
    let mine = ctx as usize as u32;
    let Ok(v) = serde_json::from_str::<Value>(&payload_str) else {
        return true;
    };

    let Ok(mut st) = state_lock().lock() else {
        return true;
    };
    if st.session != mine {
        return true;
    }

    if let Some(si) = v.get("sourceInfo") {
        if let Some(progs) = si.get("programInfo").and_then(Value::as_array) {
            if let Some(p0) = progs.first() {
                if let Some(dur) = p0.get("duration").and_then(Value::as_f64) {
                    if dur > 0.0 {
                        st.snap.duration_s = dur / 1000.0;
                    }
                }
                if let Some(auds) = p0.get("audioTrackInfo").and_then(Value::as_array) {
                    st.snap.audio_tracks = auds
                        .iter()
                        .enumerate()
                        .map(|(i, t)| MediaTrack {
                            index: i,
                            language: t
                                .get("language")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            title: t
                                .get("codec")
                                .or_else(|| t.get("title"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                        })
                        .collect();
                }
                if let Some(subs) = p0.get("subtitleTrackInfo").and_then(Value::as_array) {
                    st.snap.text_tracks = subs
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            let lang = t
                                .get("language")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let clean_lang = if lang.eq_ignore_ascii_case("(null)") { "" } else { lang };
                            let track_num = t
                                .get("trackNum")
                                .and_then(Value::as_u64)
                                .map(|n| n as usize)
                                .unwrap_or(i);
                            MediaTrack {
                                index: track_num,
                                language: clean_lang.to_string(),
                                title: t
                                    .get("title")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            }
                        })
                        .collect();
                }
            }
        }
    }

    if let Some(vi) = v.get("videoInfo") {
        if let Some(w) = vi.get("width").and_then(Value::as_i64) {
            st.snap.width = w as i32;
        }
        if let Some(h) = vi.get("height").and_then(Value::as_i64) {
            st.snap.height = h as i32;
        }
    }
    if let Some(dur) = v.get("duration").and_then(Value::as_f64) {
        if dur > 0.0 {
            st.snap.duration_s = dur / 1000.0;
        }
    }
    if let Some(ct) = v
        .pointer("/currentTime/currentTime")
        .or_else(|| v.get("currentTime"))
        .and_then(Value::as_f64)
    {
        if st.pending_seek.is_none() {
            st.snap.position_s = ct / 1000.0;
            st.pos_updated_at_ms = unsafe { sdl::SDL_GetTicks() };
        }
    }
    if let Some(be) = v.pointer("/bufferRange/endTime").and_then(Value::as_f64) {
        st.snap.buffered_end_s = be;
    }
    if v.get("bufferingStart").is_some() && matches!(st.snap.state, VideoState::Playing | VideoState::Loading) {
        st.snap.state = VideoState::Buffering;
    }
    if v.get("bufferingEnd").is_some() && st.snap.state == VideoState::Buffering {
        st.snap.state = if st.paused_by_us { VideoState::Paused } else { VideoState::Playing };
    }
    if v.get("playing").is_some() {
        st.snap.state = VideoState::Playing;
        st.pos_updated_at_ms = unsafe { sdl::SDL_GetTicks() };
    }
    if v.get("paused").is_some() && st.paused_by_us {
        st.snap.state = VideoState::Paused;
    }
    if v.get("endOfStream").is_some() {
        st.snap.state = VideoState::Ended;
    }
    if let Some(err) = v.get("error") {
        let code = err.get("errorCode").and_then(Value::as_i64).unwrap_or(0);
        let text = err.get("errorText").and_then(Value::as_str).unwrap_or("");
        if code == 200 {
            st.snap.audio_unsupported = true;
        } else if text.contains("is not running") {
            st.snap.pipeline_died = true;
        } else if code != 0 && text != "No Error" {
            st.snap.state = VideoState::Error;
            st.snap.error_msg = format!("webOS {code} {text}").trim().to_string();
        }
    }
    true
}

pub fn init(app_id: &str, surf_w: i32, surf_h: i32) -> bool {
    let Some(fns) = load_luna_fns() else {
        return false;
    };
    let Ok(mut st) = state_lock().lock() else {
        return false;
    };
    st.app_id = app_id.to_string();
    st.surf_w = surf_w.max(1);
    st.surf_h = surf_h.max(1);
    if st.bus_ptr != 0 {
        return true;
    }

    // Exported video plane (webOS 5+ / webOS 24-26)
    if let Some(create_win) = fns.sdl_exp_create {
        unsafe {
            let p = create_win(0); // SDL_WEBOS_EXPORED_WINDOW_TYPE_VIDEO
            if !p.is_null() {
                st.exp_win = CStr::from_ptr(p).to_string_lossy().into_owned();
            }
        }
    }

    // Legacy webOS 3/4 ACB plane fallback (Universal build only)
    #[cfg(feature = "universal")]
    if st.exp_win.is_empty() {
        if let (Some(create), Some(init_fn)) = (fns.acb_create, fns.acb_init) {
            unsafe {
                let h = create();
                if h != 0 {
                    if let Ok(cid) = CString::new(app_id) {
                        let _ = init_fn(h, 0, cid.as_ptr(), std::ptr::null_mut());
                        st.acb_handle = h;
                    }
                }
            }
        }
    }

    let pid = std::process::id();
    let plain_name = format!("com.webos.media.client.{app_id}");
    let pid_name = format!("com.webos.media.client.{app_id}.{pid}");
    let mut handle: *mut LsHandle = std::ptr::null_mut();
    let mut registered_name = plain_name.as_str();

    let mut try_reg = |name: &str| -> bool {
        let Ok(cname) = CString::new(name) else {
            return false;
        };
        unsafe {
            let mut err = [0u8; 256];
            if let Some(init_e) = fns.ls_err_init {
                init_e(err.as_mut_ptr().cast());
            }
            let r = (fns.ls_register)(cname.as_ptr(), &mut handle, err.as_mut_ptr().cast());
            if let Some(free_e) = fns.ls_err_free {
                free_e(err.as_mut_ptr().cast());
            }
            r && !handle.is_null()
        }
    };

    if !try_reg(&plain_name) {
        registered_name = pid_name.as_str();
        if !try_reg(&pid_name) {
            eprintln!("[video] LSRegister refused for {plain_name} and {pid_name}");
            return false;
        }
    }

    let loop_ptr = unsafe { (fns.g_loop_new)(std::ptr::null_mut(), 0) };
    if loop_ptr.is_null() {
        return false;
    }
    let attached = unsafe {
        let mut err = [0u8; 256];
        if let Some(init_e) = fns.ls_err_init {
            init_e(err.as_mut_ptr().cast());
        }
        let r = (fns.ls_attach)(handle, loop_ptr, err.as_mut_ptr().cast());
        if let Some(free_e) = fns.ls_err_free {
            free_e(err.as_mut_ptr().cast());
        }
        r
    };
    if !attached {
        eprintln!("[video] LSGmainAttach failed");
        return false;
    }

    st.bus_ptr = handle as usize;
    let lp = loop_ptr as usize;
    let run_fn = fns.g_loop_run;
    let _ = std::thread::Builder::new()
        .name("luna-media".into())
        .spawn(move || unsafe {
            run_fn(lp as *mut c_void);
        });
    eprintln!(
        "[video] ready as {registered_name} (win={})",
        if st.exp_win.is_empty() { "fallback" } else { st.exp_win.as_str() }
    );
    true
}

/// Resets player snapshot cleanly into Loading state (e.g. while isolated nier-p2p starts up).
pub fn set_loading() {
    if let Ok(mut st) = state_lock().lock() {
        st.snap = VideoSnapshot {
            state: VideoState::Loading,
            ..Default::default()
        };
    }
}

pub fn load(url: &str, start_sec: f64, volume_pct: Option<u8>) {
    // Self-heal if initial LSRegister failed right after an update/restart.
    let need_init = state_lock()
        .lock()
        .map(|st| (st.bus_ptr == 0, st.app_id.clone(), st.surf_w, st.surf_h))
        .unwrap_or((false, "tv.niertv.app".into(), 1920, 1080));
    if need_init.0 {
        let _ = init(&need_init.1, need_init.2, need_init.3);
    }

    let (app_id, win, mine, old_mid) = {
        let Ok(mut st) = state_lock().lock() else {
            return;
        };
        let old = std::mem::take(&mut st.media_id);
        st.session = st.session.wrapping_add(1);
        st.current_url = url.to_string();
        st.paused_by_us = false;
        st.pending_seek = None;
        st.pending_volume = volume_pct;
        st.snap = VideoSnapshot {
            state: VideoState::Loading,
            position_s: start_sec.max(0.0),
            ..Default::default()
        };
        let w = if st.exp_win.is_empty() {
            "window_id_dummy".to_string()
        } else {
            st.exp_win.clone()
        };
        (st.app_id.clone(), w, st.session, old)
    };

    if !old_mid.is_empty() {
        let _ = luna_call("unload", &json!({ "mediaId": old_mid }).to_string(), None, 0);
    }

    apply_fullscreen_plane();

    let mut option = json!({
        "useSeekableRanges": true,
        "appId": app_id,
        "bufferControl": { "userBufferCtrl": false },
        "windowId": win
    });
    if start_sec > 2.0 {
        option["transmission"] = json!({ "playTime": { "start": (start_sec * 1000.0) as i64 } });
    }
    let payload = json!({
        "payload": { "option": option },
        "uri": url,
        "type": "media"
    })
    .to_string();

    if !luna_call("load", &payload, Some(on_load_reply), mine as usize) {
        if let Ok(mut st) = state_lock().lock() {
            st.snap.state = VideoState::Error;
            st.snap.error_msg = "Media service unavailable".into();
        }
    }
}

pub fn unload() {
    let old_mid = {
        let Ok(mut st) = state_lock().lock() else {
            return;
        };
        st.session = st.session.wrapping_add(1);
        st.current_url.clear();
        st.pending_seek = None;
        st.snap = VideoSnapshot::default();
        std::mem::take(&mut st.media_id)
    };
    if !old_mid.is_empty() {
        let _ = luna_call("unload", &json!({ "mediaId": old_mid }).to_string(), None, 0);
    }
}

pub fn toggle_pause() {
    let (mid, now_paused) = {
        let Ok(mut st) = state_lock().lock() else {
            return;
        };
        if st.media_id.is_empty() {
            return;
        }
        st.paused_by_us = !st.paused_by_us;
        st.snap.state = if st.paused_by_us {
            VideoState::Paused
        } else {
            VideoState::Playing
        };
        (st.media_id.clone(), st.paused_by_us)
    };
    let method = if now_paused { "pause" } else { "play" };
    let _ = luna_call(method, &json!({ "mediaId": mid }).to_string(), None, 0);
}

/// Debounces rapid D-pad seeks by 350ms so webOS media pipeline never crashes.
pub fn seek_debounced(target_sec: f64) {
    let now = unsafe { sdl::SDL_GetTicks() };
    if let Ok(mut st) = state_lock().lock() {
        let clamped = if st.snap.duration_s > 0.0 {
            target_sec.clamp(0.0, (st.snap.duration_s - 1.0).max(0.0))
        } else {
            target_sec.max(0.0)
        };
        st.snap.position_s = clamped;
        st.pos_updated_at_ms = now;
        st.pending_seek = Some((clamped, now.wrapping_add(350)));
    }
}

pub fn pump() {
    let now = unsafe { sdl::SDL_GetTicks() };
    let mut do_seek: Option<(String, f64)> = None;
    let mut recover: Option<(String, f64)> = None;

    if let Ok(mut st) = state_lock().lock() {
        if st.snap.pipeline_died && !st.current_url.is_empty() {
            st.snap.pipeline_died = false;
            recover = Some((st.current_url.clone(), st.snap.position_s));
        } else if let Some((target, fire_at)) = st.pending_seek {
            if now.wrapping_sub(fire_at) < 0x8000_0000 {
                st.pending_seek = None;
                if !st.media_id.is_empty() {
                    do_seek = Some((st.media_id.clone(), target));
                }
            }
        }
    }

    if let Some((url, pos)) = recover {
        load(&url, pos, None);
    } else if let Some((mid, sec)) = do_seek {
        let _ = luna_call(
            "seek",
            &json!({ "mediaId": mid, "position": (sec * 1000.0) as i64 }).to_string(),
            None,
            0,
        );
    }
}

pub fn select_audio(index: usize) {
    let mid = {
        let Ok(mut st) = state_lock().lock() else {
            return;
        };
        st.snap.current_audio = index;
        st.snap.audio_unsupported = false;
        st.media_id.clone()
    };
    if !mid.is_empty() {
        let _ = luna_call(
            "selectTrack",
            &json!({ "mediaId": mid, "type": "audio", "index": index }).to_string(),
            None,
            0,
        );
    }
}

pub fn select_embedded_text(index: i32) {
    let mid = {
        let Ok(mut st) = state_lock().lock() else {
            return;
        };
        st.snap.current_text = index;
        st.media_id.clone()
    };
    if mid.is_empty() {
        return;
    }
    if index < 0 {
        let _ = luna_call(
            "setSubtitleEnable",
            &json!({ "mediaId": mid, "enable": false }).to_string(),
            None,
            0,
        );
    } else {
        let _ = luna_call(
            "setSubtitleEnable",
            &json!({ "mediaId": mid, "enable": true }).to_string(),
            None,
            0,
        );
        let _ = luna_call(
            "selectTrack",
            &json!({ "mediaId": mid, "type": "text", "index": index }).to_string(),
            None,
            0,
        );
    }
}

/// Applies Original (0), Fill (1), or Zoom (2) aspect crop on the exported video plane.
pub fn apply_aspect(mode: u8) {
    let Some(fns) = load_luna_fns() else {
        return;
    };
    let (exp, sw, sh, vw, vh) = {
        let Ok(st) = state_lock().lock() else {
            return;
        };
        (st.exp_win.clone(), st.surf_w, st.surf_h, st.snap.width, st.snap.height)
    };
    if exp.is_empty() {
        return;
    }
    let Ok(cexp) = CString::new(exp) else { return };
    if mode == 2 && vw > 0 && vh > 0 {
        if let Some(crop_fn) = fns.sdl_exp_crop {
            let mut org = SdlRect { x: 0, y: 0, w: vw, h: vh };
            let cw = (vw * 86) / 100;
            let ch = (vh * 86) / 100;
            let mut src = SdlRect { x: (vw - cw) / 2, y: (vh - ch) / 2, w: cw, h: ch };
            let mut dst = SdlRect { x: 0, y: 0, w: sw, h: sh };
            unsafe {
                crop_fn(cexp.as_ptr(), &mut org, &mut src, &mut dst);
            }
            return;
        }
    }
    if let Some(set_fn) = fns.sdl_exp_set {
        let mut src = SdlRect { x: 0, y: 0, w: 0, h: 0 };
        let mut dst = SdlRect { x: 0, y: 0, w: sw, h: sh };
        unsafe {
            set_fn(cexp.as_ptr(), &mut src, &mut dst);
        }
    }
}

fn apply_fullscreen_plane() {
    apply_aspect(0);
}

pub fn snapshot() -> VideoSnapshot {
    let Ok(st) = state_lock().lock() else {
        return VideoSnapshot::default();
    };
    let mut s = st.snap.clone();
    if s.state == VideoState::Playing && st.pending_seek.is_none() && st.pos_updated_at_ms > 0 {
        let now = unsafe { sdl::SDL_GetTicks() };
        let dt = now.wrapping_sub(st.pos_updated_at_ms) as f64 / 1000.0;
        if dt > 0.0 && dt < 10.0 {
            s.position_s += dt;
            if s.duration_s > 0.0 && s.position_s > s.duration_s {
                s.position_s = s.duration_s;
            }
        }
    }
    s
}

pub fn set_paused(paused: bool) {
    let mid = {
        let Ok(mut st) = state_lock().lock() else {
            return;
        };
        if st.media_id.is_empty() || st.paused_by_us == paused {
            return;
        }
        st.paused_by_us = paused;
        st.snap.state = if paused { VideoState::Paused } else { VideoState::Playing };
        st.media_id.clone()
    };
    let method = if paused { "pause" } else { "play" };
    let _ = luna_call(method, &json!({ "mediaId": mid }).to_string(), None, 0);
}

pub fn set_volume(volume_pct: u8) {
    let mid = state_lock().lock().ok().map(|st| st.media_id.clone()).unwrap_or_default();
    if !mid.is_empty() {
        let _ = luna_call(
            "setVolume",
            &json!({ "mediaId": mid, "volume": volume_pct.min(100) }).to_string(),
            None,
            0,
        );
    }
}

pub struct WebosVideo;

impl VideoBackend for WebosVideo {
    fn init(&mut self, app_id: &str, surf_w: i32, surf_h: i32) -> bool {
        init(app_id, surf_w, surf_h)
    }
    fn set_loading(&mut self) {
        set_loading();
    }
    fn load(&mut self, url: &str, start_sec: f64, volume_pct: Option<u8>) {
        load(url, start_sec, volume_pct);
    }
    fn unload(&mut self) {
        unload();
    }
    fn toggle_pause(&mut self) {
        toggle_pause();
    }
    fn set_paused(&mut self, paused: bool) {
        set_paused(paused);
    }
    fn seek_debounced(&mut self, target_sec: f64) {
        seek_debounced(target_sec);
    }
    fn pump(&mut self) {
        pump();
    }
    fn select_audio(&mut self, index: usize) {
        select_audio(index);
    }
    fn select_embedded_text(&mut self, index: i32) {
        select_embedded_text(index);
    }
    fn apply_aspect(&mut self, mode: u8) {
        apply_aspect(mode);
    }
    fn set_volume(&mut self, volume_pct: u8) {
        set_volume(volume_pct);
    }
    fn set_video_rect(&mut self, _x: i32, _y: i32, w: i32, h: i32) {
        if let Ok(mut st) = state_lock().lock() {
            st.surf_w = w.max(1);
            st.surf_h = h.max(1);
        }
    }
    fn snapshot(&self) -> VideoSnapshot {
        snapshot()
    }
}
