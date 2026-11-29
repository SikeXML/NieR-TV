use crate::sdl;
use nier_platform::env::{PlatformCaps, PlatformEnv, PlatformKind};
use std::ffi::{CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};

fn dir_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".w{}", std::process::id()));
    if fs::write(&probe, b"ok").is_ok() {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

fn detect_webos_name() -> String {
    if let Ok(raw) = fs::read_to_string("/var/run/nyx/os_info.json") {
        if let Some(pos) = raw.find("\"webos_release\"") {
            if let Some(after) = raw[pos + 15..].split('"').nth(1) {
                return format!("LG webOS {after}");
            }
        }
    }
    "LG webOS".to_string()
}

pub fn pre_init(app_id: &str) -> PlatformEnv {
    let set_if_missing = |k: &str, v: &str| {
        if std::env::var_os(k).is_none() {
            std::env::set_var(k, v);
        }
    };
    set_if_missing("APPID", app_id);
    set_if_missing("LS2_APPID", app_id);
    set_if_missing("SDL_VIDEODRIVER", "wayland");
    set_if_missing("XDG_RUNTIME_DIR", "/tmp/xdg");

    unsafe {
        if let Ok(k) = CString::new("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK") {
            let _ = sdl::SDL_SetHint(k.as_ptr(), c"true".as_ptr());
        }
        if let Ok(k) = CString::new("SDL_WEBOS_ACCESS_POLICY_KEYS_EXIT") {
            let _ = sdl::SDL_SetHint(k.as_ptr(), c"true".as_ptr());
        }
    }

    let base_dir = unsafe {
        let ptr = sdl::SDL_GetBasePath();
        if !ptr.is_null() {
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            sdl::SDL_free(ptr.cast());
            PathBuf::from(s)
        } else {
            PathBuf::from(".")
        }
    };

    let asset_dir = base_dir.join("assets");
    let candidates = [
        PathBuf::from(format!("/media/developer/apps/usr/palm/data/{app_id}")),
        PathBuf::from(format!("/media/developer/.{app_id}")),
        PathBuf::from(format!("/media/internal/.{app_id}")),
        base_dir.join("data"),
        PathBuf::from(format!("/tmp/{app_id}")),
    ];

    let data_dir = candidates
        .into_iter()
        .find(|p| dir_writable(p))
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/{app_id}")));
    let cache_dir = data_dir.join("cache");

    #[cfg(feature = "universal")]
    let (platform_label, caps) = ("webOS universal".to_string(), PlatformCaps::webos_universal());
    #[cfg(not(feature = "universal"))]
    let (platform_label, caps) = ("webOS modern".to_string(), PlatformCaps::webos_modern());

    PlatformEnv {
        kind: PlatformKind::WebOs,
        asset_dir,
        data_dir,
        cache_dir,
        device_name: detect_webos_name(),
        platform_label,
        drawable_w: 1920,
        drawable_h: 1080,
        dpi_scale: 1.0,
        caps,
    }
}
