#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![deny(dead_code, unused_imports, unused_variables)]

#[cfg(windows)]
fn run_windows() {
    use nier_app::pointer::{pointer_cursor_kind, PointerCursor};
    use nier_app::state::{App, PlayerMenu, Screen};
    use nier_app::{APP_ID, LOGICAL_H, LOGICAL_W};
    use nier_core::log;
    use nier_gfx::renderer::Renderer;
    use nier_gfx::text::TextEngine;
    use nier_gfx::textures::TextureCache;
    use nier_platform::input::{OkHoldTracker, RemoteKey};
    use nier_platform::video::VideoBackend;
    use nier_windows::env;
    use nier_windows::gamepad::GamepadPoller;
    use nier_windows::mpv::MpvVideo;
    use nier_windows::win32::{GetTickCount, Win32Window, WindowAction};

    let mut win = match Win32Window::create("Nier TV", 1280, 720) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("Window init failed: {e}");
            return;
        }
    };

    let plat_env = env::build_env(win.width, win.height, 1.0);
    log::init(APP_ID, &plat_env.data_dir);
    log::write_line(
        "boot",
        &format!(
            "Nier TV v{} ({}, data={})",
            env!("CARGO_PKG_VERSION"),
            plat_env.platform_label,
            plat_env.data_dir.display()
        ),
    );

    let mut mpv = MpvVideo::new();
    let vid_ok = mpv.init(APP_ID, win.width, win.height);
    log::write_line("video", &format!("mpv init={vid_ok} ({}x{})", win.width, win.height));

    let mut renderer = match Renderer::new(LOGICAL_W, LOGICAL_H) {
        Ok(r) => r,
        Err(e) => {
            log::write_line("gfx", &format!("Renderer init failed: {e}"));
            return;
        }
    };

    let mut text = TextEngine::new(&plat_env.asset_dir.join("fonts"));
    let mut textures = TextureCache::new(
        plat_env.data_dir.clone(),
        plat_env.caps.card_gpu_bytes,
        plat_env.caps.hero_gpu_bytes,
    );
    let mut app = App::new(plat_env, Box::new(mpv));
    let mut hold = OkHoldTracker::new();
    let mut gamepad = GamepadPoller::new();
    let mut muted = false;

    while app.running {
        for raw in win.drain_raw_events() {
            let text_mode = app.wants_direct_text_input();
            let player_space_pauses =
                app.screen == Screen::Player && app.player_menu == PlayerMenu::None;
            for act in win.translate_event(
                raw,
                text_mode,
                player_space_pauses,
                &mut hold,
                LOGICAL_W,
                LOGICAL_H,
            ) {
                match act {
                    WindowAction::ToggleFullscreen => win.toggle_fullscreen(),
                    WindowAction::ToggleMute => {
                        muted = !muted;
                        app.video.set_volume(if muted { 0 } else { 100 });
                    }
                    WindowAction::Input(ev) => nier_app::handle_event(&mut app, ev, &mut textures),
                }
            }
        }

        let cur = pointer_cursor_kind(&app);
        win.set_cursor_kind(cur == PointerCursor::IBeam, cur == PointerCursor::Hand);

        let now_ms = unsafe { GetTickCount() };
        if hold.poll_hold(now_ms) {
            nier_app::dispatch_key(&mut app, RemoteKey::OkHold, &mut textures);
        }

        if win.is_focused() {
            for gk in gamepad.poll() {
                nier_app::dispatch_key(&mut app, gk, &mut textures);
            }
        }

        nier_app::tick(&mut app, &mut textures);
        if let Some(pid) = app.pending_pfp_browse.take() {
            if let Some(path) = win.pick_image_file() {
                app.apply_profile_avatar_file(&pid, &path);
            }
        }
        nier_app::render(&mut app, &mut renderer, &mut text, &mut textures, win.width, win.height);
        win.swap_buffers();
    }

    nier_app::shutdown(&mut app);
}

#[cfg(not(windows))]
fn run_windows() {
    eprintln!("nier-windows binary must be built for a Windows target (e.g. x86_64-pc-windows-gnu).");
}

fn main() {
    run_windows();
}
