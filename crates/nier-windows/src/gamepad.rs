//! Dynamic XInput gamepad support (zero hard DLL dependency; works with Xbox/PlayStation/generic pads).

use crate::win32::{GetProcAddress, GetTickCount, LoadLibraryA};
use nier_platform::input::{OkHoldTracker, RemoteKey};

const XINPUT_GAMEPAD_DPAD_UP: u16 = 0x0001;
const XINPUT_GAMEPAD_DPAD_DOWN: u16 = 0x0002;
const XINPUT_GAMEPAD_DPAD_LEFT: u16 = 0x0004;
const XINPUT_GAMEPAD_DPAD_RIGHT: u16 = 0x0008;
const XINPUT_GAMEPAD_START: u16 = 0x0010;
const XINPUT_GAMEPAD_LEFT_SHOULDER: u16 = 0x0100;
const XINPUT_GAMEPAD_RIGHT_SHOULDER: u16 = 0x0200;
const XINPUT_GAMEPAD_A: u16 = 0x1000;
const XINPUT_GAMEPAD_B: u16 = 0x2000;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct XInputGamepad {
    w_buttons: u16,
    b_left_trigger: u8,
    b_right_trigger: u8,
    s_thumb_lx: i16,
    s_thumb_ly: i16,
    s_thumb_rx: i16,
    s_thumb_ry: i16,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct XInputState {
    dw_packet_number: u32,
    gamepad: XInputGamepad,
}

type FnXInputGetState = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

pub struct GamepadPoller {
    get_state: Option<FnXInputGetState>,
    prev_mask: u16,
    last_repeat_ms: u32,
    ok_hold: OkHoldTracker,
}

impl GamepadPoller {
    pub fn new() -> Self {
        let get_state = unsafe {
            let mut h = LoadLibraryA(c"xinput1_4.dll".as_ptr());
            if h.is_null() {
                h = LoadLibraryA(c"xinput9_1_0.dll".as_ptr());
            }
            if !h.is_null() {
                let p = GetProcAddress(h, c"XInputGetState".as_ptr());
                if !p.is_null() {
                    Some(std::mem::transmute::<*const std::ffi::c_void, FnXInputGetState>(p))
                } else {
                    None
                }
            } else {
                None
            }
        };
        Self {
            get_state,
            prev_mask: 0,
            last_repeat_ms: 0,
            ok_hold: OkHoldTracker::new(),
        }
    }

    pub fn poll(&mut self) -> Vec<RemoteKey> {
        let Some(get_state) = self.get_state else {
            return Vec::new();
        };
        let mut cur_mask = 0u16;
        for idx in 0..4u32 {
            let mut st = XInputState::default();
            if unsafe { get_state(idx, &mut st) } == 0 {
                let g = st.gamepad;
                let mut m = g.w_buttons;
                if g.s_thumb_lx < -16000 {
                    m |= XINPUT_GAMEPAD_DPAD_LEFT;
                } else if g.s_thumb_lx > 16000 {
                    m |= XINPUT_GAMEPAD_DPAD_RIGHT;
                }
                if g.s_thumb_ly > 16000 {
                    m |= XINPUT_GAMEPAD_DPAD_UP;
                } else if g.s_thumb_ly < -16000 {
                    m |= XINPUT_GAMEPAD_DPAD_DOWN;
                }
                cur_mask = m;
                break;
            }
        }

        let now = unsafe { GetTickCount() };
        let pressed = cur_mask & !self.prev_mask;
        let released = self.prev_mask & !cur_mask;
        self.prev_mask = cur_mask;

        let mut keys = Vec::new();
        let dpad_bits = XINPUT_GAMEPAD_DPAD_UP
            | XINPUT_GAMEPAD_DPAD_DOWN
            | XINPUT_GAMEPAD_DPAD_LEFT
            | XINPUT_GAMEPAD_DPAD_RIGHT;
        let allow_repeat = (cur_mask & dpad_bits) != 0 && now.wrapping_sub(self.last_repeat_ms) >= 170;

        for (bit, key) in [
            (XINPUT_GAMEPAD_DPAD_UP, RemoteKey::Up),
            (XINPUT_GAMEPAD_DPAD_DOWN, RemoteKey::Down),
            (XINPUT_GAMEPAD_DPAD_LEFT, RemoteKey::Left),
            (XINPUT_GAMEPAD_DPAD_RIGHT, RemoteKey::Right),
        ] {
            if (pressed & bit) != 0 || (allow_repeat && (cur_mask & bit) != 0) {
                keys.push(key);
                self.last_repeat_ms = now;
            }
        }

        if (pressed & XINPUT_GAMEPAD_A) != 0 {
            self.ok_hold.on_ok_down(now, false);
        }
        if self.ok_hold.poll_hold(now) {
            keys.push(RemoteKey::OkHold);
        }
        if (released & XINPUT_GAMEPAD_A) != 0 && self.ok_hold.on_ok_up() {
            keys.push(RemoteKey::Ok);
        }

        if (pressed & XINPUT_GAMEPAD_B) != 0 {
            keys.push(RemoteKey::Back);
        }
        if (pressed & XINPUT_GAMEPAD_START) != 0 {
            keys.push(RemoteKey::Play);
        }
        if (pressed & XINPUT_GAMEPAD_LEFT_SHOULDER) != 0 {
            keys.push(RemoteKey::Rewind);
        }
        if (pressed & XINPUT_GAMEPAD_RIGHT_SHOULDER) != 0 {
            keys.push(RemoteKey::FastForward);
        }
        keys
    }
}
