//! QA-audited Nier TV matte charcoal + anodized off-white industrial palette.
//! Zero yellow, zero neon, zero rainbows, zero rounded pills.

#[derive(Copy, Clone, Debug)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgb(hex: u32) -> Self {
        Self::rgba(hex, 1.0)
    }

    pub const fn rgba(hex: u32, a: f32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as f32 / 255.0,
            g: ((hex >> 8) & 0xFF) as f32 / 255.0,
            b: (hex & 0xFF) as f32 / 255.0,
            a,
        }
    }
}

pub const BG: Color = Color::rgb(0x16181B);
pub const PANEL: Color = Color::rgb(0x1D2024);
pub const CARD: Color = Color::rgb(0x24282E);
pub const SURFACE_HI: Color = Color::rgb(0x2C3138);
pub const LINE: Color = Color::rgb(0x2E333B);
pub const LINE_HI: Color = Color::rgb(0x3E454F);
pub const INK: Color = Color::rgb(0xE8EAE6);
pub const INK_DIM: Color = Color::rgb(0xB0B6BF);
pub const MUTED: Color = Color::rgb(0x7A818C);
pub const INK_INV: Color = Color::rgb(0x16181B);
pub const BLACK: Color = Color::rgb(0x000000);
