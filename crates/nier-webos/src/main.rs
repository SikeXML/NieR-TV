#![deny(dead_code, unused_imports, unused_variables)]

use nier_app::state::App;
use nier_app::{APP_ID, LOGICAL_H, LOGICAL_W};
use nier_core::log;
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::TextureCache;
use nier_platform::input::{InputEvent, OkHoldTracker, RemoteKey};
use nier_platform::video::VideoBackend;
use nier_webos::keys::map_sdl_key;
use nier_webos::video::WebosVideo;
use nier_webos::{gl, platform, sdl};
use std::ffi::CStr;
use std::time::Instant;

/// ARM EABI "read thread pointer" helper, defined in the binary itself.
///
/// Some toolchains (Zig 0.14) leave calls to `__aeabi_read_tp` for glibc to supply, but the
/// glibc on LG TVs does not export it: the TV's loader then refused to start the app before
/// `main` (releases 0.2.0–0.2.2, GitHub issues #1 and #2). Defining it here makes every such
/// call bind inside the binary, whatever toolchain built it. Same instruction glibc uses.
#[cfg(target_arch = "arm")]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn __aeabi_read_tp() -> *mut core::ffi::c_void {
    core::arch::naked_asm!("mrc p15, 0, r0, c13, c0, 3", "bx lr")
}

fn main() {
    let mut env = platform::pre_init(APP_ID);
    log::init(APP_ID, &env.data_dir);
    log::write_line(
        "boot",
        &format!(
            "Nier TV v{} ({}, {}, data={})",
            env!("CARGO_PKG_VERSION"),
            env.platform_label,
            env.device_name,
            env.data_dir.display()
        ),
    );

    unsafe {
        if sdl::SDL_Init(sdl::SDL_INIT_VIDEO) != 0 {
            let err = CStr::from_ptr(sdl::SDL_GetError()).to_string_lossy();
            log::write_line("boot", &format!("SDL_Init failed: {err}"));
            return;
        }
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_CONTEXT_PROFILE_MASK, sdl::SDL_GL_CONTEXT_PROFILE_ES);
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_CONTEXT_MAJOR_VERSION, 2);
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_CONTEXT_MINOR_VERSION, 0);
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_RED_SIZE, 8);
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_GREEN_SIZE, 8);
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_BLUE_SIZE, 8);
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_ALPHA_SIZE, 8);
        sdl::SDL_GL_SetAttribute(sdl::SDL_GL_DOUBLEBUFFER, 1);

        let win = sdl::SDL_CreateWindow(
            c"Nier TV".as_ptr(),
            sdl::SDL_WINDOWPOS_UNDEFINED,
            sdl::SDL_WINDOWPOS_UNDEFINED,
            LOGICAL_W as i32,
            LOGICAL_H as i32,
            sdl::SDL_WINDOW_OPENGL,
        );
        if win.is_null() {
            let err = CStr::from_ptr(sdl::SDL_GetError()).to_string_lossy();
            log::write_line("boot", &format!("SDL_CreateWindow failed: {err}"));
            sdl::SDL_Quit();
            return;
        }

        let gl_ctx = sdl::SDL_GL_CreateContext(win);
        if gl_ctx.is_null() {
            let err = CStr::from_ptr(sdl::SDL_GetError()).to_string_lossy();
            log::write_line("boot", &format!("SDL_GL_CreateContext failed: {err}"));
            sdl::SDL_DestroyWindow(win);
            sdl::SDL_Quit();
            return;
        }
        sdl::SDL_GL_SetSwapInterval(1);
        gl::init_gl();

        let mut dw = LOGICAL_W as i32;
        let mut dh = LOGICAL_H as i32;
        sdl::SDL_GL_GetDrawableSize(win, &mut dw, &mut dh);
        env.drawable_w = dw;
        env.drawable_h = dh;

        let mut video = Box::new(WebosVideo);
        let vid_ok = video.init(APP_ID, dw, dh);
        log::write_line("video", &format!("init={} ({dw}x{dh})", vid_ok));

        let mut renderer = match Renderer::new(LOGICAL_W, LOGICAL_H) {
            Ok(r) => r,
            Err(e) => {
                log::write_line("gfx", &format!("Renderer init failed: {e}"));
                sdl::SDL_GL_DeleteContext(gl_ctx);
                sdl::SDL_DestroyWindow(win);
                sdl::SDL_Quit();
                return;
            }
        };

        let mut text = TextEngine::new(&env.asset_dir.join("fonts"));
        let mut textures = TextureCache::new(
            env.data_dir.clone(),
            env.caps.card_gpu_bytes,
            env.caps.hero_gpu_bytes,
        );
        let mut app = App::new(env, video);
        let mut hold = OkHoldTracker::new();
        let mut frames: u64 = 0;
        let mut cpu_sum_us: u128 = 0;
        let mut key_logs: u32 = 0;

        while app.running {
            let t0 = Instant::now();
            let now_ms = sdl::SDL_GetTicks();
            let mut ev = sdl::SDL_Event { padding: [0; 56] };

            while sdl::SDL_PollEvent(&mut ev) != 0 {
                match ev.type_ {
                    sdl::SDL_QUIT => nier_app::handle_event(&mut app, InputEvent::Quit, &mut textures),
                    sdl::SDL_KEYDOWN => {
                        let mapped = map_sdl_key(&ev.key);
                        if key_logs < 15 || mapped.is_none() {
                            key_logs = key_logs.saturating_add(1);
                            log::write_line(
                                "key",
                                &format!(
                                    "DOWN sc={} sym={} rep={} -> {:?}",
                                    ev.key.keysym.scancode, ev.key.keysym.sym, ev.key.repeat, mapped
                                ),
                            );
                        }
                        if let Some(key) = mapped {
                            if key == RemoteKey::Ok {
                                hold.on_ok_down(now_ms, ev.key.repeat != 0);
                            } else {
                                nier_app::dispatch_key(&mut app, key, &mut textures);
                            }
                        }
                    }
                    sdl::SDL_KEYUP => {
                        if let Some(RemoteKey::Ok) = map_sdl_key(&ev.key) {
                            if hold.on_ok_up() {
                                nier_app::dispatch_key(&mut app, RemoteKey::Ok, &mut textures);
                            }
                        }
                    }
                    sdl::SDL_MOUSEBUTTONDOWN => {
                        if ev.button.button == 1 {
                            hold.on_ok_down(now_ms, false);
                        }
                    }
                    sdl::SDL_MOUSEBUTTONUP => {
                        if ev.button.button == 1 && hold.on_ok_up() {
                            nier_app::dispatch_key(&mut app, RemoteKey::Ok, &mut textures);
                        }
                    }
                    sdl::SDL_MOUSEWHEEL => {
                        if ev.wheel.y > 0 {
                            nier_app::dispatch_key(&mut app, RemoteKey::Up, &mut textures);
                        } else if ev.wheel.y < 0 {
                            nier_app::dispatch_key(&mut app, RemoteKey::Down, &mut textures);
                        }
                    }
                    _ => {}
                }
            }

            if hold.poll_hold(now_ms) {
                nier_app::dispatch_key(&mut app, RemoteKey::OkHold, &mut textures);
            }

            nier_app::tick(&mut app, &mut textures);
            sdl::SDL_GL_GetDrawableSize(win, &mut dw, &mut dh);
            nier_app::render(&mut app, &mut renderer, &mut text, &mut textures, dw, dh);

            cpu_sum_us += t0.elapsed().as_micros();
            sdl::SDL_GL_SwapWindow(win);

            frames += 1;
            if frames.is_multiple_of(300) {
                let avg_ms = (cpu_sum_us as f64 / 300.0) / 1000.0;
                log::write_line(
                    "frame",
                    &format!(
                        "{frames} drawn, cpu avg {avg_ms:.2} ms, gpu {} MB",
                        textures.gpu_bytes() / (1024 * 1024)
                    ),
                );
                cpu_sum_us = 0;
            }
        }

        nier_app::shutdown(&mut app);
        sdl::SDL_GL_DeleteContext(gl_ctx);
        sdl::SDL_DestroyWindow(win);
        sdl::SDL_Quit();
    }
}
