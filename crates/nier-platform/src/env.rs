//! Platform environment paths, screen metrics, and runtime capability budgets.

use std::path::PathBuf;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PlatformKind {
    WebOs,
    Windows,
    AndroidTv,
    AndroidMobile,
    Headless,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum VideoPlaneMode {
    /// Hardware video surface sits behind a transparent GL overlay (webOS Luna, Android SurfaceView).
    Underlay,
    /// Video renders directly into the GL framebuffer before UI overlay (Windows libmpv).
    OpenGlRender,
}

#[derive(Debug, Clone)]
pub struct PlatformCaps {
    pub card_gpu_bytes: usize,
    pub hero_gpu_bytes: usize,
    pub disk_cache_max_bytes: u64,
    pub touch_enabled: bool,
    pub pointer_enabled: bool,
    pub direct_text_input: bool,
    pub video_plane_mode: VideoPlaneMode,
    pub p2p_helper_name: &'static str,
}

impl PlatformCaps {
    pub fn webos_modern() -> Self {
        Self {
            card_gpu_bytes: 68 * 1024 * 1024,
            hero_gpu_bytes: 36 * 1024 * 1024,
            disk_cache_max_bytes: 64 * 1024 * 1024,
            touch_enabled: false,
            pointer_enabled: false,
            direct_text_input: false,
            video_plane_mode: VideoPlaneMode::Underlay,
            p2p_helper_name: "nier-p2p",
        }
    }

    pub fn webos_universal() -> Self {
        Self {
            card_gpu_bytes: 48 * 1024 * 1024,
            hero_gpu_bytes: 20 * 1024 * 1024,
            disk_cache_max_bytes: 40 * 1024 * 1024,
            touch_enabled: false,
            pointer_enabled: false,
            direct_text_input: false,
            video_plane_mode: VideoPlaneMode::Underlay,
            p2p_helper_name: "nier-p2p",
        }
    }

    pub fn windows() -> Self {
        Self {
            card_gpu_bytes: 160 * 1024 * 1024,
            hero_gpu_bytes: 80 * 1024 * 1024,
            disk_cache_max_bytes: 200 * 1024 * 1024,
            touch_enabled: false,
            pointer_enabled: true,
            direct_text_input: true,
            video_plane_mode: VideoPlaneMode::OpenGlRender,
            p2p_helper_name: "nier-p2p.exe",
        }
    }

    pub fn android_tv() -> Self {
        Self {
            card_gpu_bytes: 96 * 1024 * 1024,
            hero_gpu_bytes: 48 * 1024 * 1024,
            disk_cache_max_bytes: 128 * 1024 * 1024,
            touch_enabled: false,
            pointer_enabled: false,
            direct_text_input: true,
            video_plane_mode: VideoPlaneMode::Underlay,
            p2p_helper_name: "",
        }
    }

    pub fn android_mobile() -> Self {
        Self {
            card_gpu_bytes: 96 * 1024 * 1024,
            hero_gpu_bytes: 48 * 1024 * 1024,
            disk_cache_max_bytes: 128 * 1024 * 1024,
            touch_enabled: true,
            pointer_enabled: false,
            direct_text_input: true,
            video_plane_mode: VideoPlaneMode::Underlay,
            p2p_helper_name: "",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlatformEnv {
    pub kind: PlatformKind,
    pub asset_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub device_name: String,
    /// Displayed ONLY on Settings screen (e.g. "webOS modern", "Windows x64", "Android TV").
    pub platform_label: String,
    pub drawable_w: i32,
    pub drawable_h: i32,
    pub dpi_scale: f32,
    pub caps: PlatformCaps,
}

impl PlatformEnv {
    pub fn headless(data_dir: PathBuf, asset_dir: PathBuf) -> Self {
        Self {
            kind: PlatformKind::Headless,
            asset_dir,
            cache_dir: data_dir.join("cache"),
            data_dir,
            device_name: "Headless".into(),
            platform_label: "Headless".into(),
            drawable_w: 1920,
            drawable_h: 1080,
            dpi_scale: 1.0,
            caps: PlatformCaps::webos_modern(),
        }
    }
}
