//! Windows environment paths (`%APPDATA%\NierTV`, portable mode, exe-relative `assets`).

use nier_platform::env::{PlatformCaps, PlatformEnv, PlatformKind};
use std::fs;
use std::path::PathBuf;

pub fn build_env(drawable_w: i32, drawable_h: i32, dpi_scale: f32) -> PlatformEnv {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));

    // Prefer <exe_dir>/assets, falling back to CWD ./assets for dev runs.
    let asset_dir = if exe_dir.join("assets").is_dir() {
        exe_dir.join("assets")
    } else if PathBuf::from("assets").is_dir() {
        PathBuf::from("assets")
    } else {
        exe_dir.join("assets")
    };

    // Portable mode when `portable.txt` sits beside nier-tv.exe, else standard %APPDATA%\NierTV.
    let data_dir = if exe_dir.join("portable.txt").is_file() {
        exe_dir.join("data")
    } else if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("NierTV")
    } else {
        exe_dir.join("data")
    };

    let cache_dir = if exe_dir.join("portable.txt").is_file() {
        data_dir.join("cache")
    } else if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("NierTV").join("cache")
    } else {
        data_dir.join("cache")
    };

    let _ = fs::create_dir_all(&data_dir);
    let _ = fs::create_dir_all(&cache_dir);

    PlatformEnv {
        kind: PlatformKind::Windows,
        asset_dir,
        data_dir,
        cache_dir,
        device_name: "Windows Desktop".into(),
        platform_label: "Windows x64".into(),
        drawable_w: drawable_w.max(1),
        drawable_h: drawable_h.max(1),
        dpi_scale: dpi_scale.max(1.0),
        caps: PlatformCaps::windows(),
    }
}
