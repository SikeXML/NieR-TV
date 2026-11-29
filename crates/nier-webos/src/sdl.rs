//! Minimal audited FFI bindings for webOS SDL2 + SDL_webOS.
#![allow(non_camel_case_types, non_snake_case, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_void};

pub const SDL_INIT_VIDEO: u32 = 0x0000_0020;
pub const SDL_WINDOW_OPENGL: u32 = 0x0000_0002;
pub const SDL_WINDOWPOS_UNDEFINED: c_int = 0x1FFF_0000;

pub const SDL_GL_RED_SIZE: c_int = 0;
pub const SDL_GL_GREEN_SIZE: c_int = 1;
pub const SDL_GL_BLUE_SIZE: c_int = 2;
pub const SDL_GL_ALPHA_SIZE: c_int = 3;
pub const SDL_GL_DOUBLEBUFFER: c_int = 5;
pub const SDL_GL_CONTEXT_MAJOR_VERSION: c_int = 17;
pub const SDL_GL_CONTEXT_MINOR_VERSION: c_int = 18;
pub const SDL_GL_CONTEXT_PROFILE_MASK: c_int = 21;
pub const SDL_GL_CONTEXT_PROFILE_ES: c_int = 0x0004;

pub const SDL_QUIT: u32 = 0x100;
pub const SDL_KEYDOWN: u32 = 0x300;
pub const SDL_KEYUP: u32 = 0x301;
pub const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
pub const SDL_MOUSEBUTTONUP: u32 = 0x402;
pub const SDL_MOUSEWHEEL: u32 = 0x403;

// Standard SDL2 scancodes
pub const SDL_SCANCODE_RETURN: c_int = 40;
pub const SDL_SCANCODE_ESCAPE: c_int = 41;
pub const SDL_SCANCODE_BACKSPACE: c_int = 42;
pub const SDL_SCANCODE_PAUSE: c_int = 72;
pub const SDL_SCANCODE_RIGHT: c_int = 79;
pub const SDL_SCANCODE_LEFT: c_int = 80;
pub const SDL_SCANCODE_DOWN: c_int = 81;
pub const SDL_SCANCODE_UP: c_int = 82;
pub const SDL_SCANCODE_KP_ENTER: c_int = 88;
pub const SDL_SCANCODE_STOP: c_int = 120;
pub const SDL_SCANCODE_SELECT: c_int = 119;
pub const SDL_SCANCODE_AUDIOPLAY: c_int = 261;
pub const SDL_SCANCODE_AUDIOSTOP: c_int = 260;
pub const SDL_SCANCODE_AC_BACK: c_int = 270;
pub const SDL_SCANCODE_AUDIOREWIND: c_int = 285;
pub const SDL_SCANCODE_AUDIOFASTFORWARD: c_int = 286;

// webOS remote scancodes (from webOS SDK SDL_webOS.h)
pub const SDL_WEBOS_SCANCODE_CH_UP: c_int = 480;
pub const SDL_WEBOS_SCANCODE_CH_DOWN: c_int = 481;
pub const SDL_WEBOS_SCANCODE_BACK: c_int = 482;
pub const SDL_WEBOS_SCANCODE_RED: c_int = 486;
pub const SDL_WEBOS_SCANCODE_GREEN: c_int = 487;
pub const SDL_WEBOS_SCANCODE_YELLOW: c_int = 488;
pub const SDL_WEBOS_SCANCODE_BLUE: c_int = 489;
pub const SDL_WEBOS_SCANCODE_EXIT: c_int = 505;

// Standard SDL2 keycodes (SDL_Keycode)
pub const SDLK_RETURN: i32 = 13;
pub const SDLK_ESCAPE: i32 = 27;
pub const SDLK_BACKSPACE: i32 = 8;
pub const SDLK_SCANCODE_MASK: i32 = 1 << 30;
pub const SDLK_RIGHT: i32 = SDL_SCANCODE_RIGHT | SDLK_SCANCODE_MASK;
pub const SDLK_LEFT: i32 = SDL_SCANCODE_LEFT | SDLK_SCANCODE_MASK;
pub const SDLK_DOWN: i32 = SDL_SCANCODE_DOWN | SDLK_SCANCODE_MASK;
pub const SDLK_UP: i32 = SDL_SCANCODE_UP | SDLK_SCANCODE_MASK;
pub const SDLK_KP_ENTER: i32 = SDL_SCANCODE_KP_ENTER | SDLK_SCANCODE_MASK;
pub const SDLK_SELECT: i32 = SDL_SCANCODE_SELECT | SDLK_SCANCODE_MASK;
pub const SDLK_AC_BACK: i32 = SDL_SCANCODE_AC_BACK | SDLK_SCANCODE_MASK;
pub const SDLK_PAUSE: i32 = SDL_SCANCODE_PAUSE | SDLK_SCANCODE_MASK;
pub const SDLK_AUDIOPLAY: i32 = SDL_SCANCODE_AUDIOPLAY | SDLK_SCANCODE_MASK;
pub const SDLK_AUDIOSTOP: i32 = SDL_SCANCODE_AUDIOSTOP | SDLK_SCANCODE_MASK;
pub const SDLK_AUDIOREWIND: i32 = SDL_SCANCODE_AUDIOREWIND | SDLK_SCANCODE_MASK;
pub const SDLK_AUDIOFASTFORWARD: i32 = SDL_SCANCODE_AUDIOFASTFORWARD | SDLK_SCANCODE_MASK;

pub enum SDL_Window {}
pub type SDL_GLContext = *mut c_void;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SDL_Keysym {
    pub scancode: c_int,
    pub sym: i32,
    pub mod_: u16,
    pub unused: u32,
}

/// Exact LG webOS SDL2 layout (note the webOS-specific `input_source: u32` field!).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SDL_KeyboardEvent {
    pub type_: u32,
    pub timestamp: u32,
    pub window_id: u32,
    #[cfg(target_arch = "arm")]
    pub input_source: u32,
    pub state: u8,
    pub repeat: u8,
    pub padding2: u8,
    pub padding3: u8,
    pub keysym: SDL_Keysym,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SDL_MouseButtonEvent {
    pub type_: u32,
    pub timestamp: u32,
    pub window_id: u32,
    pub which: u32,
    pub button: u8,
    pub state: u8,
    pub clicks: u8,
    pub padding1: u8,
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SDL_MouseWheelEvent {
    pub type_: u32,
    pub timestamp: u32,
    pub window_id: u32,
    pub which: u32,
    pub x: i32,
    pub y: i32,
    pub direction: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union SDL_Event {
    pub type_: u32,
    pub key: SDL_KeyboardEvent,
    pub button: SDL_MouseButtonEvent,
    pub wheel: SDL_MouseWheelEvent,
    pub padding: [u8; 56],
}

#[cfg(target_arch = "arm")]
extern "C" {
    pub fn SDL_Init(flags: u32) -> c_int;
    pub fn SDL_Quit();
    pub fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    pub fn SDL_GL_SetAttribute(attr: c_int, value: c_int) -> c_int;
    pub fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> *mut SDL_Window;
    pub fn SDL_DestroyWindow(window: *mut SDL_Window);
    pub fn SDL_GL_CreateContext(window: *mut SDL_Window) -> SDL_GLContext;
    pub fn SDL_GL_DeleteContext(context: SDL_GLContext);
    pub fn SDL_GL_SetSwapInterval(interval: c_int) -> c_int;
    pub fn SDL_GL_SwapWindow(window: *mut SDL_Window);
    pub fn SDL_GL_GetDrawableSize(window: *mut SDL_Window, w: *mut c_int, h: *mut c_int);
    pub fn SDL_PollEvent(event: *mut SDL_Event) -> c_int;
    pub fn SDL_GetBasePath() -> *mut c_char;
    pub fn SDL_free(mem: *mut c_void);
    pub fn SDL_GetTicks() -> u32;
    pub fn SDL_Delay(ms: u32);
    pub fn SDL_GetError() -> *const c_char;
}

// Stubs so `cargo check` / `cargo test` runs cleanly on x86_64 host
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_Init(_flags: u32) -> c_int { -1 }
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_Quit() {}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_SetHint(_name: *const c_char, _value: *const c_char) -> c_int { 1 }
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GL_SetAttribute(_attr: c_int, _value: c_int) -> c_int { 0 }
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_CreateWindow(
    _title: *const c_char,
    _x: c_int,
    _y: c_int,
    _w: c_int,
    _h: c_int,
    _flags: u32,
) -> *mut SDL_Window {
    std::ptr::null_mut()
}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_DestroyWindow(_window: *mut SDL_Window) {}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GL_CreateContext(_window: *mut SDL_Window) -> SDL_GLContext {
    std::ptr::null_mut()
}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GL_DeleteContext(_context: SDL_GLContext) {}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GL_SetSwapInterval(_interval: c_int) -> c_int { 0 }
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GL_SwapWindow(_window: *mut SDL_Window) {}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GL_GetDrawableSize(_window: *mut SDL_Window, w: *mut c_int, h: *mut c_int) {
    if !w.is_null() { *w = 1920; }
    if !h.is_null() { *h = 1080; }
}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_PollEvent(_event: *mut SDL_Event) -> c_int { 0 }
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GetBasePath() -> *mut c_char { std::ptr::null_mut() }
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_free(_mem: *mut c_void) {}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GetTicks() -> u32 { 0 }
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_Delay(_ms: u32) {}
#[cfg(not(target_arch = "arm"))]
pub unsafe fn SDL_GetError() -> *const c_char { c"host stub".as_ptr() }
