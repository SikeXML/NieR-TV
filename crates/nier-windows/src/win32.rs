//! Audited zero-dependency Win32 + WGL OpenGL 3.3 Core windowing & input backend.
//! Features:
//! - Per-Monitor DPI v2 awareness & dark matte titlebar (`DWMWA_USE_IMMERSIVE_DARK_MODE`)
//! - Borderless fullscreen toggle (`F11` / `Alt+Enter` / `F`) preserving window placement
//! - Resizable 16:9 viewport with pixel-accurate mouse hover/click/drag/wheel mapping
//! - Full keyboard navigation + direct Unicode `WM_CHAR` text typing + media keys
#![allow(non_camel_case_types, non_snake_case, clippy::missing_safety_doc)]

use nier_platform::gl::{self, GlProfile};
use nier_platform::input::{InputEvent, OkHoldTracker, PointerButton, RemoteKey, ViewportRect};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::OnceLock;

pub type HWND = *mut c_void;
pub type HDC = *mut c_void;
pub type HGLRC = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HMODULE = *mut c_void;
pub type HICON = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HMONITOR = *mut c_void;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

const CS_OWNDC: u32 = 0x0020;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_POPUP: u32 = 0x8000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const CW_USEDEFAULT: c_int = -2147483648;
const SW_SHOW: c_int = 5;
const GWL_STYLE: c_int = -16;
const SWP_NOOWNERZORDER: u32 = 0x0200;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOZORDER: u32 = 0x0004;
const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const IDC_ARROW: usize = 32512;
const PM_REMOVE: u32 = 0x0001;

const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_CLOSE: u32 = 0x0010;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_CHAR: u32 = 0x0102;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_MOUSEHWHEEL: u32 = 0x020E;

const VK_BACK: usize = 0x08;
const VK_RETURN: usize = 0x0D;
const VK_ESCAPE: usize = 0x1B;
const VK_SPACE: usize = 0x20;
const VK_LEFT: usize = 0x25;
const VK_UP: usize = 0x26;
const VK_RIGHT: usize = 0x27;
const VK_DOWN: usize = 0x28;
const VK_F11: usize = 0x7A;
const VK_BROWSER_BACK: usize = 0xA6;
const VK_MEDIA_NEXT_TRACK: usize = 0xB0;
const VK_MEDIA_PREV_TRACK: usize = 0xB1;
const VK_MEDIA_STOP: usize = 0xB2;
const VK_MEDIA_PLAY_PAUSE: usize = 0xB3;

const PFD_DRAW_TO_WINDOW: u32 = 0x0000_0004;
const PFD_SUPPORT_OPENGL: u32 = 0x0000_0020;
const PFD_DOUBLEBUFFER: u32 = 0x0000_0001;
const PFD_TYPE_RGBA: u8 = 0;
const PFD_MAIN_PLANE: u8 = 0;

const WGL_CONTEXT_MAJOR_VERSION_ARB: c_int = 0x2091;
const WGL_CONTEXT_MINOR_VERSION_ARB: c_int = 0x2092;
const WGL_CONTEXT_PROFILE_MASK_ARB: c_int = 0x9126;
const WGL_CONTEXT_CORE_PROFILE_BIT_ARB: c_int = 0x0000_0001;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: WndProc,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: HICON,
    hCursor: HCURSOR,
    hbrBackground: HBRUSH,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HICON,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wParam: WPARAM,
    lParam: LPARAM,
    time: u32,
    pt: POINT,
}

#[repr(C)]
struct PIXELFORMATDESCRIPTOR {
    nSize: u16,
    nVersion: u16,
    dwFlags: u32,
    iPixelType: u8,
    cColorBits: u8,
    cRedBits: u8,
    cRedShift: u8,
    cGreenBits: u8,
    cGreenShift: u8,
    cBlueBits: u8,
    cBlueShift: u8,
    cAlphaBits: u8,
    cAlphaShift: u8,
    cAccumBits: u8,
    cAccumRedBits: u8,
    cAccumGreenBits: u8,
    cAccumBlueBits: u8,
    cAccumAlphaBits: u8,
    cDepthBits: u8,
    cStencilBits: u8,
    cAuxBuffers: u8,
    iLayerType: u8,
    bReserved: u8,
    dwLayerMask: u32,
    dwVisibleMask: u32,
    dwDamageMask: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct WINDOWPLACEMENT {
    length: u32,
    flags: u32,
    showCmd: u32,
    ptMinPosition: POINT,
    ptMaxPosition: POINT,
    rcNormalPosition: RECT,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct MONITORINFO {
    cbSize: u32,
    rcMonitor: RECT,
    rcWork: RECT,
    dwFlags: u32,
}

type FnWglCreateContextAttribsArb =
    unsafe extern "system" fn(HDC, HGLRC, *const c_int) -> HGLRC;
type FnWglSwapIntervalExt = unsafe extern "system" fn(c_int) -> c_int;
type FnSetDpiAwareCtx = unsafe extern "system" fn(isize) -> c_int;
type FnDwmSetWindowAttr = unsafe extern "system" fn(HWND, u32, *const c_void, u32) -> i32;

extern "system" {
    fn GetModuleHandleW(lpModuleName: *const u16) -> HMODULE;
    pub fn LoadLibraryA(lpLibFileName: *const c_char) -> HMODULE;
    pub fn LoadLibraryW(lpLibFileName: *const u16) -> HMODULE;
    pub fn GetProcAddress(hModule: HMODULE, lpProcName: *const c_char) -> *const c_void;
    pub fn GetTickCount() -> u32;
    fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        dwExStyle: u32,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: u32,
        x: c_int,
        y: c_int,
        nWidth: c_int,
        nHeight: c_int,
        hWndParent: HWND,
        hMenu: *mut c_void,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(hWnd: HWND) -> c_int;
    fn ShowWindow(hWnd: HWND, nCmdShow: c_int) -> c_int;
    fn UpdateWindow(hWnd: HWND) -> c_int;
    fn DefWindowProcW(hWnd: HWND, msg: u32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn PeekMessageW(lpMsg: *mut MSG, hWnd: HWND, min: u32, max: u32, remove: u32) -> c_int;
    fn TranslateMessage(lpMsg: *const MSG) -> c_int;
    fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    fn PostQuitMessage(nExitCode: c_int);
    fn GetDC(hWnd: HWND) -> HDC;
    fn ReleaseDC(hWnd: HWND, hDC: HDC) -> c_int;
    fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> c_int;
    fn AdjustWindowRect(lpRect: *mut RECT, dwStyle: u32, bMenu: c_int) -> c_int;
    fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    fn CreateIconFromResourceEx(
        presbits: *const u8,
        dwResSize: u32,
        fIcon: c_int,
        dwVer: u32,
        cxDesired: c_int,
        cyDesired: c_int,
        Flags: u32,
    ) -> HICON;
    fn CreateSolidBrush(color: u32) -> HBRUSH;
    fn SetCapture(hWnd: HWND) -> HWND;
    fn ReleaseCapture() -> c_int;
    fn GetWindowLongW(hWnd: HWND, nIndex: c_int) -> i32;
    fn SetWindowLongW(hWnd: HWND, nIndex: c_int, dwNewLong: i32) -> i32;
    fn GetWindowPlacement(hWnd: HWND, lpwndpl: *mut WINDOWPLACEMENT) -> c_int;
    fn SetWindowPlacement(hWnd: HWND, lpwndpl: *const WINDOWPLACEMENT) -> c_int;
    fn SetWindowPos(
        hWnd: HWND,
        hWndInsertAfter: HWND,
        x: c_int,
        y: c_int,
        cx: c_int,
        cy: c_int,
        uFlags: u32,
    ) -> c_int;
    fn MonitorFromWindow(hwnd: HWND, dwFlags: u32) -> HMONITOR;
    fn GetMonitorInfoW(hMonitor: HMONITOR, lpmi: *mut MONITORINFO) -> c_int;
    fn ChoosePixelFormat(hdc: HDC, ppfd: *const PIXELFORMATDESCRIPTOR) -> c_int;
    fn SetPixelFormat(hdc: HDC, format: c_int, ppfd: *const PIXELFORMATDESCRIPTOR) -> c_int;
    fn SwapBuffers(hdc: HDC) -> c_int;
    fn wglCreateContext(hdc: HDC) -> HGLRC;
    fn wglMakeCurrent(hdc: HDC, hglrc: HGLRC) -> c_int;
    fn wglDeleteContext(hglrc: HGLRC) -> c_int;
    fn wglGetProcAddress(name: *const c_char) -> *const c_void;
}

static OPENGL32: OnceLock<usize> = OnceLock::new();

pub unsafe fn gl_get_proc_address(name: &CStr) -> *const c_void {
    let p = wglGetProcAddress(name.as_ptr());
    let addr = p as usize;
    if addr == 0 || addr == 1 || addr == 2 || addr == 3 || addr == usize::MAX {
        let hmod = *OPENGL32.get_or_init(|| LoadLibraryA(c"opengl32.dll".as_ptr()) as usize);
        if hmod != 0 {
            GetProcAddress(hmod as HMODULE, name.as_ptr())
        } else {
            std::ptr::null()
        }
    } else {
        p
    }
}

pub enum RawWinEvent {
    Quit,
    Resize(i32, i32),
    KeyDown { vk: usize, repeat: bool, alt: bool },
    KeyUp { vk: usize },
    Char(char),
    MouseMove(i32, i32),
    MouseDown(i32, i32, PointerButton),
    MouseUp(i32, i32, PointerButton),
    MouseWheel { dx: f32, dy: f32 },
}

thread_local! {
    static PENDING_EVENTS: RefCell<Vec<RawWinEvent>> = RefCell::new(Vec::with_capacity(32));
}

fn push_raw(ev: RawWinEvent) {
    PENDING_EVENTS.with(|q| q.borrow_mut().push(ev));
}

fn loword_i16(lp: LPARAM) -> i32 {
    (lp as u16) as i16 as i32
}

fn hiword_i16(lp: LPARAM) -> i32 {
    ((lp >> 16) as u16) as i16 as i32
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            push_raw(RawWinEvent::Quit);
            return 0;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        WM_SIZE => {
            let w = (lparam & 0xFFFF) as i32;
            let h = ((lparam >> 16) & 0xFFFF) as i32;
            if w > 0 && h > 0 {
                push_raw(RawWinEvent::Resize(w, h));
            }
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let repeat = (lparam & (1 << 30)) != 0;
            let alt = (lparam & (1 << 29)) != 0;
            push_raw(RawWinEvent::KeyDown { vk: wparam, repeat, alt });
            if msg == WM_SYSKEYDOWN && wparam == VK_RETURN {
                return 0;
            }
        }
        WM_KEYUP => {
            push_raw(RawWinEvent::KeyUp { vk: wparam });
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam as u32) {
                if !ch.is_control() {
                    push_raw(RawWinEvent::Char(ch));
                }
            }
        }
        WM_MOUSEMOVE => {
            push_raw(RawWinEvent::MouseMove(loword_i16(lparam), hiword_i16(lparam)));
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            push_raw(RawWinEvent::MouseDown(
                loword_i16(lparam),
                hiword_i16(lparam),
                PointerButton::Primary,
            ));
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            push_raw(RawWinEvent::MouseUp(
                loword_i16(lparam),
                hiword_i16(lparam),
                PointerButton::Primary,
            ));
        }
        WM_RBUTTONDOWN => {
            push_raw(RawWinEvent::MouseDown(
                loword_i16(lparam),
                hiword_i16(lparam),
                PointerButton::Secondary,
            ));
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16 as f32 / 120.0;
            push_raw(RawWinEvent::MouseWheel { dx: 0.0, dy: delta });
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16 as f32 / 120.0;
            push_raw(RawWinEvent::MouseWheel { dx: delta, dy: 0.0 });
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub enum WindowAction {
    Input(InputEvent),
    ToggleFullscreen,
    ToggleMute,
}

pub struct Win32Window {
    hwnd: HWND,
    hdc: HDC,
    hglrc: HGLRC,
    pub width: i32,
    pub height: i32,
    fullscreen: bool,
    saved_placement: WINDOWPLACEMENT,
}

impl Win32Window {
    pub fn create(title: &str, init_w: i32, init_h: i32) -> Result<Self, String> {
        unsafe {
            // Enable Per-Monitor DPI v2 so 4K/1440p Windows displays render razor sharp.
            let user32 = LoadLibraryA(c"user32.dll".as_ptr());
            if !user32.is_null() {
                let p = GetProcAddress(user32, c"SetProcessDpiAwarenessContext".as_ptr());
                if !p.is_null() {
                    let f: FnSetDpiAwareCtx = std::mem::transmute(p);
                    f(-4isize); // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
                }
            }

            let hinst = GetModuleHandleW(std::ptr::null());
            let class_name = to_wide("NierTvWindowClass");
            let win_title = to_wide(title);

            // Matte #16181B background brush (COLORREF = 0x00BBGGRR -> 0x001B1816)
            let bg_brush = CreateSolidBrush(0x001B_1816);
            const ICON_PNG: &[u8] = include_bytes!("../../../packaging/windows/icon64.png");
            let app_icon = CreateIconFromResourceEx(
                ICON_PNG.as_ptr(),
                ICON_PNG.len() as u32,
                1,
                0x0003_0000,
                64,
                64,
                0,
            );
            let app_icon_sm = CreateIconFromResourceEx(
                ICON_PNG.as_ptr(),
                ICON_PNG.len() as u32,
                1,
                0x0003_0000,
                32,
                32,
                0,
            );
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_OWNDC,
                lpfnWndProc: wnd_proc,
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: app_icon,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW as *const u16),
                hbrBackground: bg_brush,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: app_icon_sm,
            };
            if RegisterClassExW(&wc) == 0 {
                return Err("RegisterClassExW failed".into());
            }

            let mut rc = RECT { left: 0, top: 0, right: init_w, bottom: init_h };
            AdjustWindowRect(&mut rc, WS_OVERLAPPEDWINDOW, 0);

            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                win_title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rc.right - rc.left,
                rc.bottom - rc.top,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                return Err("CreateWindowExW failed".into());
            }

            // Enable dark matte Win10/11 title bar via DwmSetWindowAttribute.
            let dwm = LoadLibraryA(c"dwmapi.dll".as_ptr());
            if !dwm.is_null() {
                let p = GetProcAddress(dwm, c"DwmSetWindowAttribute".as_ptr());
                if !p.is_null() {
                    let f: FnDwmSetWindowAttr = std::mem::transmute(p);
                    let dark: i32 = 1;
                    let _ = f(hwnd, 20, (&dark as *const i32).cast(), 4);
                }
            }

            let hdc = GetDC(hwnd);
            if hdc.is_null() {
                DestroyWindow(hwnd);
                return Err("GetDC failed".into());
            }

            let pfd = PIXELFORMATDESCRIPTOR {
                nSize: std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
                iPixelType: PFD_TYPE_RGBA,
                cColorBits: 32,
                cRedBits: 0,
                cRedShift: 0,
                cGreenBits: 0,
                cGreenShift: 0,
                cBlueBits: 0,
                cBlueShift: 0,
                cAlphaBits: 8,
                cAlphaShift: 0,
                cAccumBits: 0,
                cAccumRedBits: 0,
                cAccumGreenBits: 0,
                cAccumBlueBits: 0,
                cAccumAlphaBits: 0,
                cDepthBits: 0,
                cStencilBits: 0,
                cAuxBuffers: 0,
                iLayerType: PFD_MAIN_PLANE,
                bReserved: 0,
                dwLayerMask: 0,
                dwVisibleMask: 0,
                dwDamageMask: 0,
            };
            let pf = ChoosePixelFormat(hdc, &pfd);
            if pf == 0 || SetPixelFormat(hdc, pf, &pfd) == 0 {
                ReleaseDC(hwnd, hdc);
                DestroyWindow(hwnd);
                return Err("SetPixelFormat failed".into());
            }

            let tmp_ctx = wglCreateContext(hdc);
            if tmp_ctx.is_null() || wglMakeCurrent(hdc, tmp_ctx) == 0 {
                ReleaseDC(hwnd, hdc);
                DestroyWindow(hwnd);
                return Err("wglCreateContext failed".into());
            }

            // Upgrade to OpenGL 3.3 Core Profile if wglCreateContextAttribsARB is available.
            let create_attribs_ptr = wglGetProcAddress(c"wglCreateContextAttribsARB".as_ptr());
            let hglrc = if !create_attribs_ptr.is_null() {
                let create_attribs: FnWglCreateContextAttribsArb =
                    std::mem::transmute(create_attribs_ptr);
                let attribs = [
                    WGL_CONTEXT_MAJOR_VERSION_ARB,
                    3,
                    WGL_CONTEXT_MINOR_VERSION_ARB,
                    3,
                    WGL_CONTEXT_PROFILE_MASK_ARB,
                    WGL_CONTEXT_CORE_PROFILE_BIT_ARB,
                    0,
                ];
                let core = create_attribs(hdc, std::ptr::null_mut(), attribs.as_ptr());
                if !core.is_null() && wglMakeCurrent(hdc, core) != 0 {
                    wglDeleteContext(tmp_ctx);
                    core
                } else {
                    tmp_ctx
                }
            } else {
                tmp_ctx
            };

            // Enable VSync (60/120Hz smooth frame pacing).
            let swap_ptr = wglGetProcAddress(c"wglSwapIntervalEXT".as_ptr());
            if !swap_ptr.is_null() {
                let swap_ext: FnWglSwapIntervalExt = std::mem::transmute(swap_ptr);
                let _ = swap_ext(1);
            }

            gl::load_with(GlProfile::DesktopCore33, |name| gl_get_proc_address(name))?;

            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);

            let mut client = RECT::default();
            GetClientRect(hwnd, &mut client);
            let width = (client.right - client.left).max(1);
            let height = (client.bottom - client.top).max(1);

            Ok(Self {
                hwnd,
                hdc,
                hglrc,
                width,
                height,
                fullscreen: false,
                saved_placement: WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                },
            })
        }
    }

    pub fn toggle_fullscreen(&mut self) {
        unsafe {
            let style = GetWindowLongW(self.hwnd, GWL_STYLE) as u32;
            if !self.fullscreen {
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.hwnd, &mut self.saved_placement) != 0
                    && GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut mi) != 0
                {
                    SetWindowLongW(
                        self.hwnd,
                        GWL_STYLE,
                        ((style & !WS_OVERLAPPEDWINDOW) | WS_POPUP) as i32,
                    );
                    let r = mi.rcMonitor;
                    SetWindowPos(
                        self.hwnd,
                        std::ptr::null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                    );
                    self.fullscreen = true;
                }
            } else {
                SetWindowLongW(
                    self.hwnd,
                    GWL_STYLE,
                    ((style & !WS_POPUP) | WS_OVERLAPPEDWINDOW) as i32,
                );
                SetWindowPlacement(self.hwnd, &self.saved_placement);
                SetWindowPos(
                    self.hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
                self.fullscreen = false;
            }
            let mut client = RECT::default();
            GetClientRect(self.hwnd, &mut client);
            self.width = (client.right - client.left).max(1);
            self.height = (client.bottom - client.top).max(1);
        }
    }

    pub fn poll_actions(
        &mut self,
        text_input_mode: bool,
        hold: &mut OkHoldTracker,
        logical_w: f32,
        logical_h: f32,
    ) -> Vec<WindowAction> {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let raw: Vec<RawWinEvent> = PENDING_EVENTS.with(|q| q.borrow_mut().drain(..).collect());
        let now_ms = unsafe { GetTickCount() };
        let mut out = Vec::with_capacity(raw.len());
        let vp = ViewportRect::fit_aspect(self.width, self.height, logical_w, logical_h);

        for ev in raw {
            match ev {
                RawWinEvent::Quit => out.push(WindowAction::Input(InputEvent::Quit)),
                RawWinEvent::Resize(w, h) => {
                    self.width = w.max(1);
                    self.height = h.max(1);
                    out.push(WindowAction::Input(InputEvent::Resize {
                        width: self.width,
                        height: self.height,
                    }));
                }
                RawWinEvent::KeyDown { vk, repeat, alt } => {
                    if vk == VK_F11 || (alt && vk == VK_RETURN) {
                        if !repeat {
                            out.push(WindowAction::ToggleFullscreen);
                        }
                        continue;
                    }
                    if text_input_mode {
                        match vk {
                            VK_BACK => out.push(WindowAction::Input(InputEvent::TextBackspace)),
                            VK_RETURN => out.push(WindowAction::Input(InputEvent::TextSubmit)),
                            VK_ESCAPE => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Back))),
                            VK_LEFT => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Left))),
                            VK_RIGHT => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Right))),
                            VK_UP => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Up))),
                            VK_DOWN => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Down))),
                            _ => {}
                        }
                        continue;
                    }
                    match vk {
                        0x46 => {
                            // 'F' toggles fullscreen
                            if !repeat {
                                out.push(WindowAction::ToggleFullscreen);
                            }
                        }
                        0x4D => {
                            // 'M' toggles mute
                            if !repeat {
                                out.push(WindowAction::ToggleMute);
                            }
                        }
                        VK_RETURN | VK_SPACE => {
                            hold.on_ok_down(now_ms, repeat);
                        }
                        VK_UP | 0x57 => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Up))),
                        VK_DOWN | 0x53 => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Down))),
                        VK_LEFT | 0x41 => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Left))),
                        VK_RIGHT | 0x44 => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Right))),
                        VK_ESCAPE | VK_BACK | VK_BROWSER_BACK => {
                            out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Back)));
                        }
                        VK_MEDIA_PLAY_PAUSE => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Play))),
                        VK_MEDIA_STOP => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Stop))),
                        VK_MEDIA_PREV_TRACK => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Rewind))),
                        VK_MEDIA_NEXT_TRACK => {
                            out.push(WindowAction::Input(InputEvent::Key(RemoteKey::FastForward)));
                        }
                        _ => {}
                    }
                }
                RawWinEvent::KeyUp { vk } => {
                    if !text_input_mode && (vk == VK_RETURN || vk == VK_SPACE) && hold.on_ok_up() {
                        out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Ok)));
                    }
                }
                RawWinEvent::Char(ch) => {
                    if text_input_mode {
                        out.push(WindowAction::Input(InputEvent::TextChar(ch)));
                    }
                }
                RawWinEvent::MouseMove(px, py) => {
                    let (x, y) = vp.map_physical_to_logical(px as f32, py as f32, logical_w, logical_h);
                    out.push(WindowAction::Input(InputEvent::PointerMove { x, y }));
                }
                RawWinEvent::MouseDown(px, py, button) => {
                    let (x, y) = vp.map_physical_to_logical(px as f32, py as f32, logical_w, logical_h);
                    out.push(WindowAction::Input(InputEvent::PointerDown { x, y, button }));
                }
                RawWinEvent::MouseUp(px, py, button) => {
                    let (x, y) = vp.map_physical_to_logical(px as f32, py as f32, logical_w, logical_h);
                    out.push(WindowAction::Input(InputEvent::PointerUp { x, y, button }));
                }
                RawWinEvent::MouseWheel { dx, dy } => {
                    out.push(WindowAction::Input(InputEvent::Scroll { dx, dy }));
                }
            }
        }
        out
    }

    pub fn swap_buffers(&self) {
        unsafe {
            SwapBuffers(self.hdc);
        }
    }
}

impl Drop for Win32Window {
    fn drop(&mut self) {
        unsafe {
            wglMakeCurrent(std::ptr::null_mut(), std::ptr::null_mut());
            wglDeleteContext(self.hglrc);
            ReleaseDC(self.hwnd, self.hdc);
            DestroyWindow(self.hwnd);
        }
    }
}
