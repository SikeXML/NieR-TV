//! Android JNI runtime hosting `nier-app` + `nier-gfx` (GLES2 transparent overlay) +
//! Media3/ExoPlayer bridge + on-demand in-process `nier-p2p` for Android TV & Mobile/Tablet.
#![deny(dead_code, unused_imports, unused_variables)]
#![allow(non_snake_case, clippy::missing_safety_doc)]

pub mod gl;
pub mod video;

use jni_sys::{jboolean, jclass, jdouble, jfloat, jint, jlong, jstring, JNIEnv, JNI_TRUE};
use nier_app::state::{App, Screen};
use nier_app::{APP_ID, LOGICAL_H, LOGICAL_W};
use nier_core::log;
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::TextureCache;
use nier_platform::env::{PlatformCaps, PlatformEnv, PlatformKind};
use nier_platform::input::{InputEvent, OkHoldTracker, RemoteKey, ViewportRect};
use serde_json::{json, Value};
use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use video::{AndroidVideo, AndroidVideoBridge};

struct AndroidRuntime {
    app: App,
    bridge: Arc<Mutex<AndroidVideoBridge>>,
    renderer: Option<Renderer>,
    text: Option<TextEngine>,
    textures: Option<TextureCache>,
    hold: OkHoldTracker,
    pending_events: Vec<InputEvent>,
    drawable_w: i32,
    drawable_h: i32,
    last_kb_shown: bool,
    last_keep_screen_on: bool,
}

// SAFETY: All access to `AndroidRuntime` is strictly serialized behind `RUNTIME`'s `Mutex`,
// and GL calls (`renderer`, `text`, `textures`) run exclusively on Android's GL render thread.
unsafe impl Send for AndroidRuntime {}

static RUNTIME: OnceLock<Mutex<Option<AndroidRuntime>>> = OnceLock::new();

fn rt_lock() -> &'static Mutex<Option<AndroidRuntime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

unsafe fn jstring_to_string(env: *mut JNIEnv, s: jstring) -> Option<String> {
    if env.is_null() || s.is_null() {
        return None;
    }
    let get_fn = (**env).GetStringUTFChars?;
    let rel_fn = (**env).ReleaseStringUTFChars?;
    let ptr = get_fn(env, s, std::ptr::null_mut());
    if ptr.is_null() {
        return None;
    }
    let out = CStr::from_ptr(ptr).to_string_lossy().into_owned();
    rel_fn(env, s, ptr);
    Some(out)
}

unsafe fn string_to_jstring(env: *mut JNIEnv, s: &str) -> jstring {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    let Some(new_fn) = (**env).NewStringUTF else {
        return std::ptr::null_mut();
    };
    let Ok(cs) = CString::new(s) else {
        return std::ptr::null_mut();
    };
    new_fn(env, cs.as_ptr())
}

pub fn map_android_keycode(code: i32) -> Option<RemoteKey> {
    match code {
        4 | 97 | 111 => Some(RemoteKey::Back),          // BACK, BUTTON_B, ESCAPE
        19 => Some(RemoteKey::Up),                      // DPAD_UP
        20 => Some(RemoteKey::Down),                    // DPAD_DOWN
        21 => Some(RemoteKey::Left),                    // DPAD_LEFT
        22 => Some(RemoteKey::Right),                   // DPAD_RIGHT
        23 | 66 | 96 | 160 => Some(RemoteKey::Ok),      // DPAD_CENTER, ENTER, BUTTON_A, NUMPAD_ENTER
        85 | 126 => Some(RemoteKey::Play),              // MEDIA_PLAY_PAUSE, MEDIA_PLAY
        127 => Some(RemoteKey::Pause),                  // MEDIA_PAUSE
        86 => Some(RemoteKey::Stop),                    // MEDIA_STOP
        88 | 89 => Some(RemoteKey::Rewind),             // MEDIA_PREVIOUS, MEDIA_REWIND
        87 | 90 => Some(RemoteKey::FastForward),        // MEDIA_NEXT, MEDIA_FAST_FORWARD
        166 => Some(RemoteKey::ChannelUp),              // CHANNEL_UP
        167 => Some(RemoteKey::ChannelDown),            // CHANNEL_DOWN
        183 => Some(RemoteKey::Red),                    // PROG_RED
        184 => Some(RemoteKey::Green),                  // PROG_GREEN
        185 => Some(RemoteKey::Yellow),                 // PROG_YELLOW
        186 => Some(RemoteKey::Blue),                   // PROG_BLUE
        _ => None,
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeInit(
    env: *mut JNIEnv,
    _cls: jclass,
    j_data_dir: jstring,
    j_asset_dir: jstring,
    j_cache_dir: jstring,
    j_device_name: jstring,
    j_is_tv: jboolean,
    width: jint,
    height: jint,
) {
    let data_dir = PathBuf::from(jstring_to_string(env, j_data_dir).unwrap_or_else(|| "/data/local/tmp".into()));
    let asset_dir = PathBuf::from(jstring_to_string(env, j_asset_dir).unwrap_or_else(|| data_dir.join("assets").to_string_lossy().into_owned()));
    let cache_dir = PathBuf::from(jstring_to_string(env, j_cache_dir).unwrap_or_else(|| data_dir.join("cache").to_string_lossy().into_owned()));
    let device_name = jstring_to_string(env, j_device_name).unwrap_or_else(|| "Android".into());
    let is_tv = j_is_tv == JNI_TRUE;

    let Ok(mut guard) = rt_lock().lock() else { return };
    if guard.is_some() {
        return;
    }

    log::init(APP_ID, &data_dir);
    let (kind, platform_label, caps) = if is_tv {
        (PlatformKind::AndroidTv, "Android TV".to_string(), PlatformCaps::android_tv())
    } else {
        (PlatformKind::AndroidMobile, "Android".to_string(), PlatformCaps::android_mobile())
    };
    log::write_line(
        "boot",
        &format!(
            "Nier TV v{} ({}, {}, data={})",
            env!("CARGO_PKG_VERSION"),
            platform_label,
            device_name,
            data_dir.display()
        ),
    );

    let dw = width.max(1);
    let dh = height.max(1);
    let plat_env = PlatformEnv {
        kind,
        asset_dir,
        data_dir,
        cache_dir: cache_dir.clone(),
        device_name,
        platform_label,
        drawable_w: dw,
        drawable_h: dh,
        dpi_scale: 1.0,
        caps,
    };

    let bridge = Arc::new(Mutex::new(AndroidVideoBridge::default()));
    let vid = Box::new(AndroidVideo::new(Arc::clone(&bridge), cache_dir));
    let app = App::new(plat_env, vid);

    *guard = Some(AndroidRuntime {
        app,
        bridge,
        renderer: None,
        text: None,
        textures: None,
        hold: OkHoldTracker::new(),
        pending_events: Vec::with_capacity(32),
        drawable_w: dw,
        drawable_h: dh,
        last_kb_shown: false,
        last_keep_screen_on: false,
    });
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnSurfaceCreated(
    _env: *mut JNIEnv,
    _cls: jclass,
) {
    gl::init_gl();
    let Ok(mut guard) = rt_lock().lock() else { return };
    let Some(rt) = guard.as_mut() else { return };

    // Rebuild GL objects cleanly whenever Android creates/recreates the EGL surface.
    rt.renderer = Renderer::new(LOGICAL_W, LOGICAL_H).ok();
    rt.text = Some(TextEngine::new(&rt.app.env.asset_dir.join("fonts")));
    rt.textures = Some(TextureCache::new(
        rt.app.data_dir.clone(),
        rt.app.env.caps.card_gpu_bytes,
        rt.app.env.caps.hero_gpu_bytes,
    ));
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnSurfaceChanged(
    _env: *mut JNIEnv,
    _cls: jclass,
    width: jint,
    height: jint,
) {
    let Ok(mut guard) = rt_lock().lock() else { return };
    let Some(rt) = guard.as_mut() else { return };
    rt.drawable_w = width.max(1);
    rt.drawable_h = height.max(1);
    rt.pending_events.push(InputEvent::Resize {
        width: rt.drawable_w,
        height: rt.drawable_h,
    });
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnDrawFrame(
    env: *mut JNIEnv,
    _cls: jclass,
    now_ms: jlong,
) -> jstring {
    let cmds: Vec<Value> = {
        let Ok(mut guard) = rt_lock().lock() else {
            return std::ptr::null_mut();
        };
        let Some(rt) = guard.as_mut() else {
            return std::ptr::null_mut();
        };
        let (Some(renderer), Some(text), Some(tex)) =
            (rt.renderer.as_mut(), rt.text.as_mut(), rt.textures.as_mut())
        else {
            return std::ptr::null_mut();
        };

        let events: Vec<InputEvent> = rt.pending_events.drain(..).collect();
        for ev in events {
            nier_app::handle_event(&mut rt.app, ev, tex);
        }
        if rt.hold.poll_hold(now_ms as u32) {
            nier_app::dispatch_key(&mut rt.app, RemoteKey::OkHold, tex);
        }

        nier_app::tick(&mut rt.app, tex);
        nier_app::render(&mut rt.app, renderer, text, tex, rt.drawable_w, rt.drawable_h);

        let mut out = if let Ok(mut b) = rt.bridge.lock() {
            std::mem::take(&mut b.cmds)
        } else {
            Vec::new()
        };

        // Sync soft keyboard visibility on phones/tablets.
        let want_kb = rt.app.env.caps.touch_enabled
            && match rt.app.screen {
                Screen::Search => true,
                Screen::Login => rt.app.login_zone <= 1,
                Screen::Profiles => rt.app.adding_profile,
                _ => false,
            };
        if want_kb != rt.last_kb_shown {
            rt.last_kb_shown = want_kb;
            out.push(json!({ "cmd": "keyboard", "show": want_kb }));
        }

        // Keep display awake during active playback.
        let want_wake = rt.app.screen == Screen::Player || rt.app.hover_trailer_playing();
        if want_wake != rt.last_keep_screen_on {
            rt.last_keep_screen_on = want_wake;
            out.push(json!({ "cmd": "keepScreenOn", "enable": want_wake }));
        }

        if !rt.app.running {
            out.push(json!({ "cmd": "exit" }));
        }
        out
    };

    if cmds.is_empty() {
        std::ptr::null_mut()
    } else {
        let json_str = Value::Array(cmds).to_string();
        string_to_jstring(env, &json_str)
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnKeyDown(
    _env: *mut JNIEnv,
    _cls: jclass,
    key_code: jint,
    is_repeat: jboolean,
    now_ms: jlong,
) -> jboolean {
    let Some(mapped) = map_android_keycode(key_code) else {
        return 0;
    };
    let Ok(mut guard) = rt_lock().lock() else { return 0 };
    let Some(rt) = guard.as_mut() else { return 0 };
    if mapped == RemoteKey::Ok {
        rt.hold.on_ok_down(now_ms as u32, is_repeat == JNI_TRUE);
    } else {
        rt.pending_events.push(InputEvent::Key(mapped));
    }
    JNI_TRUE
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnKeyUp(
    _env: *mut JNIEnv,
    _cls: jclass,
    key_code: jint,
) -> jboolean {
    let Some(mapped) = map_android_keycode(key_code) else {
        return 0;
    };
    let Ok(mut guard) = rt_lock().lock() else { return 0 };
    let Some(rt) = guard.as_mut() else { return 0 };
    if mapped == RemoteKey::Ok && rt.hold.on_ok_up() {
        rt.pending_events.push(InputEvent::Key(RemoteKey::Ok));
    }
    JNI_TRUE
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnTextChar(
    _env: *mut JNIEnv,
    _cls: jclass,
    code_point: jint,
) {
    let Some(ch) = char::from_u32(code_point as u32) else { return };
    if let Ok(mut guard) = rt_lock().lock() {
        if let Some(rt) = guard.as_mut() {
            rt.pending_events.push(InputEvent::TextChar(ch));
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnTextBackspace(
    _env: *mut JNIEnv,
    _cls: jclass,
) {
    if let Ok(mut guard) = rt_lock().lock() {
        if let Some(rt) = guard.as_mut() {
            rt.pending_events.push(InputEvent::TextBackspace);
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnTextSubmit(
    _env: *mut JNIEnv,
    _cls: jclass,
) {
    if let Ok(mut guard) = rt_lock().lock() {
        if let Some(rt) = guard.as_mut() {
            rt.pending_events.push(InputEvent::TextSubmit);
        }
    }
}

fn map_touch(rt: &AndroidRuntime, px: f32, py: f32) -> (f32, f32) {
    let vp = ViewportRect::fit_aspect(rt.drawable_w, rt.drawable_h, LOGICAL_W, LOGICAL_H);
    vp.map_physical_to_logical(px, py, LOGICAL_W, LOGICAL_H)
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnTouchTap(
    _env: *mut JNIEnv,
    _cls: jclass,
    px: jfloat,
    py: jfloat,
) {
    if let Ok(mut guard) = rt_lock().lock() {
        if let Some(rt) = guard.as_mut() {
            let (x, y) = map_touch(rt, px, py);
            rt.pending_events.push(InputEvent::TouchTap { x, y });
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnTouchLongPress(
    _env: *mut JNIEnv,
    _cls: jclass,
    px: jfloat,
    py: jfloat,
) {
    if let Ok(mut guard) = rt_lock().lock() {
        if let Some(rt) = guard.as_mut() {
            let (x, y) = map_touch(rt, px, py);
            rt.pending_events.push(InputEvent::TouchLongPress { x, y });
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeOnTouchDrag(
    _env: *mut JNIEnv,
    _cls: jclass,
    px: jfloat,
    py: jfloat,
    dx: jfloat,
    dy: jfloat,
    finished: jboolean,
) {
    if let Ok(mut guard) = rt_lock().lock() {
        if let Some(rt) = guard.as_mut() {
            let (x, y) = map_touch(rt, px, py);
            let vp = ViewportRect::fit_aspect(rt.drawable_w, rt.drawable_h, LOGICAL_W, LOGICAL_H);
            let ldx = dx * (LOGICAL_W / vp.w.max(1) as f32);
            let ldy = dy * (LOGICAL_H / vp.h.max(1) as f32);
            rt.pending_events.push(InputEvent::TouchDrag {
                x,
                y,
                dx: ldx,
                dy: ldy,
                finished: finished == JNI_TRUE,
            });
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeUpdateVideoState(
    env: *mut JNIEnv,
    _cls: jclass,
    state_code: jint,
    pos_s: jdouble,
    dur_s: jdouble,
    buf_s: jdouble,
    width: jint,
    height: jint,
    current_audio: jint,
    current_text: jint,
    j_tracks_json: jstring,
    j_error_msg: jstring,
) {
    let tracks_json = jstring_to_string(env, j_tracks_json);
    let error_msg = jstring_to_string(env, j_error_msg);
    let bridge = {
        let Ok(guard) = rt_lock().lock() else { return };
        let Some(rt) = guard.as_ref() else { return };
        Arc::clone(&rt.bridge)
    };
    video::apply_exo_state(
        &bridge,
        state_code,
        pos_s,
        dur_s,
        buf_s,
        width,
        height,
        current_audio,
        current_text,
        tracks_json.as_deref(),
        error_msg.as_deref(),
    );
}

#[no_mangle]
pub unsafe extern "system" fn Java_tv_niertv_app_NativeBridge_nativeShutdown(
    _env: *mut JNIEnv,
    _cls: jclass,
) {
    if let Ok(mut guard) = rt_lock().lock() {
        if let Some(mut rt) = guard.take() {
            nier_app::shutdown(&mut rt.app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_android_tv_remote_keycodes() {
        assert_eq!(map_android_keycode(19), Some(RemoteKey::Up));
        assert_eq!(map_android_keycode(23), Some(RemoteKey::Ok));
        assert_eq!(map_android_keycode(4), Some(RemoteKey::Back));
        assert_eq!(map_android_keycode(85), Some(RemoteKey::Play));
        assert_eq!(map_android_keycode(90), Some(RemoteKey::FastForward));
    }
}
