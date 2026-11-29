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
const WS_MAXIMIZE: u32 = 0x0100_0000;
const WS_POPUP: u32 = 0x8000_0000;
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
const IDC_IBEAM: usize = 32513;
const IDC_HAND: usize = 32649;
const HTCLIENT: isize = 1;
const PM_REMOVE: u32 = 0x0001;
const CF_UNICODETEXT: u32 = 13;
const SC_KEYMENU: usize = 0xF100;

const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_SETFOCUS: u32 = 0x0007;
const WM_KILLFOCUS: u32 = 0x0008;
const WM_CLOSE: u32 = 0x0010;
const WM_QUIT: u32 = 0x0012;
const WM_SETCURSOR: u32 = 0x0020;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_CHAR: u32 = 0x0102;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSCHAR: u32 = 0x0106;
const WM_SYSCOMMAND: u32 = 0x0112;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_MOUSEHWHEEL: u32 = 0x020E;
const WM_CAPTURECHANGED: u32 = 0x0215;

const VK_BACK: usize = 0x08;
const VK_TAB: usize = 0x09;
const VK_RETURN: usize = 0x0D;
const VK_SHIFT: c_int = 0x10;
const VK_CONTROL: c_int = 0x11;
const VK_ESCAPE: usize = 0x1B;
const VK_SPACE: usize = 0x20;
const VK_LEFT: usize = 0x25;
const VK_UP: usize = 0x26;
const VK_RIGHT: usize = 0x27;
const VK_DOWN: usize = 0x28;
const VK_DELETE: usize = 0x2E;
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
    fn SetCursor(hCursor: HCURSOR) -> HCURSOR;
    fn GetKeyState(nVirtKey: c_int) -> i16;
    fn OpenClipboard(hWndNewOwner: HWND) -> c_int;
    fn GetClipboardData(uFormat: u32) -> *mut c_void;
    fn CloseClipboard() -> c_int;
    fn GlobalLock(hMem: *mut c_void) -> *const c_void;
    fn GlobalUnlock(hMem: *mut c_void) -> c_int;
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
    FocusChanged(bool),
    CaptureLost,
    KeyDown { vk: usize, repeat: bool, alt: bool, ctrl: bool, shift: bool },
    KeyUp { vk: usize },
    Char(char),
    MouseMove(i32, i32),
    MouseDown(i32, i32, PointerButton),
    MouseUp(i32, i32, PointerButton),
    MouseWheel { dx_raw: i32, dy_raw: i32 },
}

thread_local! {
    static PENDING_EVENTS: RefCell<Vec<RawWinEvent>> = RefCell::new(Vec::with_capacity(32));
    static CURRENT_CURSOR: std::cell::Cell<usize> = const { std::cell::Cell::new(IDC_ARROW) };
}

fn push_raw(ev: RawWinEvent) {
    PENDING_EVENTS.with(|q| q.borrow_mut().push(ev));
}

fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut out = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while len < 512 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                out = Some(String::from_utf16_lossy(slice));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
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
        WM_SETFOCUS => {
            push_raw(RawWinEvent::FocusChanged(true));
        }
        WM_KILLFOCUS => {
            push_raw(RawWinEvent::FocusChanged(false));
        }
        WM_CAPTURECHANGED => {
            push_raw(RawWinEvent::CaptureLost);
        }
        WM_SETCURSOR => {
            if (lparam & 0xFFFF) == HTCLIENT {
                let id = CURRENT_CURSOR.with(|c| c.get());
                let cur = LoadCursorW(std::ptr::null_mut(), id as *const u16);
                if !cur.is_null() {
                    SetCursor(cur);
                    return 1;
                }
            }
        }
        WM_SYSCHAR => {
            // Suppress Windows system error beep on Alt+Enter.
            return 0;
        }
        WM_SYSCOMMAND => {
            // Suppress hidden system menu activation on Alt / F10 that pauses rendering.
            if (wparam & 0xFFF0) == SC_KEYMENU {
                return 0;
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let repeat = (lparam & (1 << 30)) != 0;
            let alt = (lparam & (1 << 29)) != 0;
            let ctrl = GetKeyState(VK_CONTROL) < 0;
            let shift = GetKeyState(VK_SHIFT) < 0;
            push_raw(RawWinEvent::KeyDown { vk: wparam, repeat, alt, ctrl, shift });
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
            let delta = ((wparam >> 16) as u16) as i16 as i32;
            push_raw(RawWinEvent::MouseWheel { dx_raw: 0, dy_raw: delta });
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16 as i32;
            push_raw(RawWinEvent::MouseWheel { dx_raw: delta, dy_raw: 0 });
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
    focused: bool,
    wheel_x_acc: i32,
    wheel_y_acc: i32,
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
                WS_OVERLAPPEDWINDOW,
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
                focused: true,
                wheel_x_acc: 0,
                wheel_y_acc: 0,
                saved_placement: WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                },
            })
        }
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn set_cursor_kind(&self, is_ibeam: bool, is_hand: bool) {
        let want = if is_ibeam {
            IDC_IBEAM
        } else if is_hand {
            IDC_HAND
        } else {
            IDC_ARROW
        };
        let prev = CURRENT_CURSOR.with(|c| c.replace(want));
        if prev != want {
            unsafe {
                let cur = LoadCursorW(std::ptr::null_mut(), want as *const u16);
                if !cur.is_null() {
                    SetCursor(cur);
                }
            }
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
                        ((style & !(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE)) | WS_POPUP) as i32,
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

    pub fn drain_raw_events(&mut self) -> Vec<RawWinEvent> {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    push_raw(RawWinEvent::Quit);
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        PENDING_EVENTS.with(|q| q.borrow_mut().drain(..).collect())
    }

    pub fn translate_event(
        &mut self,
        ev: RawWinEvent,
        text_input_mode: bool,
        player_space_pauses: bool,
        hold: &mut OkHoldTracker,
        logical_w: f32,
        logical_h: f32,
    ) -> Vec<WindowAction> {
        let now_ms = unsafe { GetTickCount() };
        let mut out = Vec::new();
        let vp = ViewportRect::fit_aspect(self.width, self.height, logical_w, logical_h);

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
            RawWinEvent::FocusChanged(focused) => {
                self.focused = focused;
                if !focused {
                    hold.reset();
                    out.push(WindowAction::Input(InputEvent::PointerUp {
                        x: 0.0,
                        y: 0.0,
                        button: PointerButton::Primary,
                    }));
                }
            }
            RawWinEvent::CaptureLost => {
                out.push(WindowAction::Input(InputEvent::PointerUp {
                    x: 0.0,
                    y: 0.0,
                    button: PointerButton::Primary,
                }));
            }
            RawWinEvent::KeyDown { vk, repeat, alt, ctrl, shift } => {
                if vk == VK_F11 || (alt && vk == VK_RETURN) {
                    if !repeat {
                        out.push(WindowAction::ToggleFullscreen);
                    }
                    return out;
                }
                if vk == VK_TAB {
                    if !repeat {
                        out.push(WindowAction::Input(InputEvent::TextTab { reverse: shift }));
                    }
                    return out;
                }
                if text_input_mode {
                    hold.reset();
                    if ctrl && vk == 0x56 {
                        // Ctrl+V paste from Win32 Unicode clipboard
                        if !repeat {
                            if let Some(clip) = read_clipboard_text(self.hwnd) {
                                for ch in clip.chars() {
                                    if !ch.is_control() {
                                        out.push(WindowAction::Input(InputEvent::TextChar(ch)));
                                    }
                                }
                            }
                        }
                        return out;
                    }
                    match vk {
                        VK_BACK | VK_DELETE => {
                            out.push(WindowAction::Input(InputEvent::TextBackspace));
                        }
                        VK_RETURN => {
                            if !repeat {
                                out.push(WindowAction::Input(InputEvent::TextSubmit));
                            }
                        }
                        VK_ESCAPE => {
                            if !repeat {
                                out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Back)));
                            }
                        }
                        VK_LEFT => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Left))),
                        VK_RIGHT => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Right))),
                        VK_UP => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Up))),
                        VK_DOWN => out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Down))),
                        _ => {}
                    }
                    return out;
                }
                if ctrl || alt {
                    return out;
                }
                match vk {
                    0x46 => {
                        if !repeat {
                            out.push(WindowAction::ToggleFullscreen);
                        }
                    }
                    0x4D => {
                        if !repeat {
                            out.push(WindowAction::ToggleMute);
                        }
                    }
                    VK_SPACE if player_space_pauses => {
                        if !repeat {
                            out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Play)));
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
                        if !repeat {
                            out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Back)));
                        }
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
                if vk == VK_RETURN || vk == VK_SPACE {
                    if !text_input_mode && !(vk == VK_SPACE && player_space_pauses) {
                        if hold.on_ok_up() {
                            out.push(WindowAction::Input(InputEvent::Key(RemoteKey::Ok)));
                        }
                    } else {
                        hold.reset();
                    }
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
                if !vp.contains_physical(px as f32, py as f32) {
                    return out;
                }
                let (x, y) = vp.map_physical_to_logical(px as f32, py as f32, logical_w, logical_h);
                out.push(WindowAction::Input(InputEvent::PointerDown { x, y, button }));
            }
            RawWinEvent::MouseUp(px, py, button) => {
                let (x, y) = vp.map_physical_to_logical(px as f32, py as f32, logical_w, logical_h);
                out.push(WindowAction::Input(InputEvent::PointerUp { x, y, button }));
            }
            RawWinEvent::MouseWheel { dx_raw, dy_raw } => {
                self.wheel_x_acc += dx_raw;
                self.wheel_y_acc += dy_raw;
                while self.wheel_y_acc >= 120 {
                    self.wheel_y_acc -= 120;
                    out.push(WindowAction::Input(InputEvent::Scroll { dx: 0.0, dy: 1.0 }));
                }
                while self.wheel_y_acc <= -120 {
                    self.wheel_y_acc += 120;
                    out.push(WindowAction::Input(InputEvent::Scroll { dx: 0.0, dy: -1.0 }));
                }
                while self.wheel_x_acc >= 120 {
                    self.wheel_x_acc -= 120;
                    out.push(WindowAction::Input(InputEvent::Scroll { dx: 1.0, dy: 0.0 }));
                }
                while self.wheel_x_acc <= -120 {
                    self.wheel_x_acc += 120;
                    out.push(WindowAction::Input(InputEvent::Scroll { dx: -1.0, dy: 0.0 }));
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

    /// Opens the native Windows file picker for choosing a custom profile image (PNG/JPG/WebP).
    pub fn pick_image_file(&self) -> Option<std::path::PathBuf> {
        #[repr(C)]
        struct OpenFileNameW {
            l_struct_size: u32,
            hwnd_owner: HWND,
            h_instance: HINSTANCE,
            lpstr_filter: *const u16,
            lpstr_custom_filter: *mut u16,
            n_max_cust_filter: u32,
            n_filter_index: u32,
            lpstr_file: *mut u16,
            n_max_file: u32,
            lpstr_file_title: *mut u16,
            n_max_file_title: u32,
            lpstr_initial_dir: *const u16,
            lpstr_title: *const u16,
            flags: u32,
            n_file_offset: u16,
            n_file_extension: u16,
            lpstr_def_ext: *const u16,
            l_cust_data: isize,
            lpfn_hook: *const c_void,
            lp_template_name: *const u16,
            pv_reserved: *mut c_void,
            dw_reserved: u32,
            flags_ex: u32,
        }
        type FnGetOpenFileNameW = unsafe extern "system" fn(*mut OpenFileNameW) -> c_int;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
        const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

        unsafe {
            let comdlg = LoadLibraryA(c"comdlg32.dll".as_ptr());
            if comdlg.is_null() {
                return None;
            }
            let sym = GetProcAddress(comdlg, c"GetOpenFileNameW".as_ptr());
            if sym.is_null() {
                return None;
            }
            let open_fn: FnGetOpenFileNameW = std::mem::transmute(sym);
            let mut buf = vec![0u16; 4096];
            let filter: Vec<u16> = "Images (*.png;*.jpg;*.jpeg;*.webp)\0*.png;*.jpg;*.jpeg;*.webp\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
            let title = to_wide("Choose Profile Picture");
            let mut ofn = OpenFileNameW {
                l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
                hwnd_owner: self.hwnd,
                h_instance: std::ptr::null_mut(),
                lpstr_filter: filter.as_ptr(),
                lpstr_custom_filter: std::ptr::null_mut(),
                n_max_cust_filter: 0,
                n_filter_index: 1,
                lpstr_file: buf.as_mut_ptr(),
                n_max_file: buf.len() as u32,
                lpstr_file_title: std::ptr::null_mut(),
                n_max_file_title: 0,
                lpstr_initial_dir: std::ptr::null(),
                lpstr_title: title.as_ptr(),
                flags: OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
                n_file_offset: 0,
                n_file_extension: 0,
                lpstr_def_ext: std::ptr::null(),
                l_cust_data: 0,
                lpfn_hook: std::ptr::null(),
                lp_template_name: std::ptr::null(),
                pv_reserved: std::ptr::null_mut(),
                dw_reserved: 0,
                flags_ex: 0,
            };
            if open_fn(&mut ofn) != 0 {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                if len > 0 {
                    return Some(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len])));
                }
            }
            None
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
