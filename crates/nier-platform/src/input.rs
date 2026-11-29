//! Cross-platform input model supporting TV remotes, keyboard, mouse, gamepad, and touch.

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Ok,
    OkHold,
    Back,
    Exit,
    Red,
    Green,
    Yellow,
    Blue,
    Play,
    Pause,
    Stop,
    Rewind,
    FastForward,
    ChannelUp,
    ChannelDown,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    /// Discrete D-pad / TV remote / keyboard navigation key.
    Key(RemoteKey),
    /// Direct text character entry (physical keyboard or mobile IME).
    TextChar(char),
    /// Direct backspace in active text input field.
    TextBackspace,
    /// Direct Enter / submit in active text input field.
    TextSubmit,
    /// Tab / Shift+Tab focus cycle inside forms (desktop keyboards).
    TextTab { reverse: bool },
    /// Pointer hover position in logical 1920x1080 coordinates.
    PointerMove { x: f32, y: f32 },
    /// Pointer button press in logical 1920x1080 coordinates.
    PointerDown { x: f32, y: f32, button: PointerButton },
    /// Pointer button release in logical 1920x1080 coordinates.
    PointerUp { x: f32, y: f32, button: PointerButton },
    /// Mouse scroll wheel delta (dy > 0 up, dy < 0 down).
    Scroll { dx: f32, dy: f32 },
    /// Touch tap at logical coordinates.
    TouchTap { x: f32, y: f32 },
    /// Touch long press at logical coordinates (maps to Hold OK).
    TouchLongPress { x: f32, y: f32 },
    /// Touch drag delta in logical coordinates.
    TouchDrag { x: f32, y: f32, dx: f32, dy: f32, finished: bool },
    /// Touch swipe gesture in logical coordinates.
    TouchSwipe { dx: f32, dy: f32 },
    /// Physical framebuffer / window resize.
    Resize { width: i32, height: i32 },
    /// Host window close / quit request.
    Quit,
}

/// Letterboxed viewport rectangle inside a physical drawable surface.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct ViewportRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl ViewportRect {
    /// Fits `logical_w x logical_h` inside `drawable_w x drawable_h` while preserving aspect ratio.
    pub fn fit_aspect(drawable_w: i32, drawable_h: i32, logical_w: f32, logical_h: f32) -> Self {
        let dw = drawable_w.max(1);
        let dh = drawable_h.max(1);
        let target_aspect = logical_w / logical_h.max(1.0);
        let phys_aspect = dw as f32 / dh as f32;
        if (phys_aspect - target_aspect).abs() < 0.01 {
            return Self { x: 0, y: 0, w: dw, h: dh };
        }
        if phys_aspect > target_aspect {
            let vw = ((dh as f32) * target_aspect).round() as i32;
            let vx = (dw - vw) / 2;
            Self { x: vx, y: 0, w: vw.max(1), h: dh }
        } else {
            let vh = ((dw as f32) / target_aspect).round() as i32;
            let vy = (dh - vh) / 2;
            Self { x: 0, y: vy, w: dw, h: vh.max(1) }
        }
    }

    /// Returns true if `(px, py)` lies inside the active aspect-fitted viewport (outside letterbox bars).
    pub fn contains_physical(self, px: f32, py: f32) -> bool {
        px >= self.x as f32
            && px <= (self.x + self.w) as f32
            && py >= self.y as f32
            && py <= (self.y + self.h) as f32
    }

    /// Maps top-left physical pixel coordinates into logical coordinates, clamped to the viewport.
    pub fn map_physical_to_logical(
        self,
        px: f32,
        py: f32,
        logical_w: f32,
        logical_h: f32,
    ) -> (f32, f32) {
        let lx = ((px - self.x as f32) / self.w.max(1) as f32) * logical_w;
        let ly = ((py - self.y as f32) / self.h.max(1) as f32) * logical_h;
        (lx.clamp(0.0, logical_w), ly.clamp(0.0, logical_h))
    }
}

/// Distinguishes tap OK vs Hold OK (>= 450 ms) with zero lag on other keys.
pub struct OkHoldTracker {
    down_at_ms: Option<u32>,
    fired_hold: bool,
}

impl OkHoldTracker {
    pub const HOLD_MS: u32 = 450;

    pub fn new() -> Self {
        Self {
            down_at_ms: None,
            fired_hold: false,
        }
    }

    pub fn on_ok_down(&mut self, now_ms: u32, is_repeat: bool) {
        if !is_repeat && self.down_at_ms.is_none() {
            self.down_at_ms = Some(now_ms);
            self.fired_hold = false;
        }
    }

    pub fn poll_hold(&mut self, now_ms: u32) -> bool {
        if let Some(t0) = self.down_at_ms {
            if !self.fired_hold && now_ms.wrapping_sub(t0) >= Self::HOLD_MS {
                self.fired_hold = true;
                return true;
            }
        }
        false
    }

    /// Returns true if releasing OK should fire a normal tap OK.
    pub fn on_ok_up(&mut self) -> bool {
        let was_down = self.down_at_ms.take().is_some();
        let was_hold = self.fired_hold;
        self.fired_hold = false;
        was_down && !was_hold
    }

    /// Clears any in-flight key hold (e.g. on focus loss or entering text input mode).
    pub fn reset(&mut self) {
        self.down_at_ms = None;
        self.fired_hold = false;
    }
}

impl Default for OkHoldTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_tracker_distinguishes_tap_and_hold() {
        let mut t = OkHoldTracker::new();
        t.on_ok_down(1000, false);
        assert!(!t.poll_hold(1200));
        assert!(t.on_ok_up());

        t.on_ok_down(2000, false);
        assert!(!t.poll_hold(2449));
        assert!(t.poll_hold(2450));
        assert!(!t.poll_hold(2600));
        assert!(!t.on_ok_up());
    }

    #[test]
    fn viewport_preserves_16_9_and_maps_pointer() {
        let vp = ViewportRect::fit_aspect(2560, 1080, 1920.0, 1080.0);
        assert_eq!(vp, ViewportRect { x: 320, y: 0, w: 1920, h: 1080 });
        let (lx, ly) = vp.map_physical_to_logical(320.0 + 960.0, 540.0, 1920.0, 1080.0);
        assert!((lx - 960.0).abs() < 0.01);
        assert!((ly - 540.0).abs() < 0.01);
    }
}
