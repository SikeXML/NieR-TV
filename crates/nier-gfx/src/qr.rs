//! Crisp sharp QR matrix renderer for Stremio Link Login (cached matrix, zero per-frame work).

use crate::palette::{Color, BG, INK};
use crate::renderer::Renderer;
use qrcode::QrCode;
use std::sync::{Mutex, OnceLock};

struct CachedQr {
    data: String,
    width: usize,
    dark: Vec<bool>,
}

static QR_CACHE: OnceLock<Mutex<Option<CachedQr>>> = OnceLock::new();

pub fn draw_qr(r: &mut Renderer, data: &str, x: f32, y: f32, size: f32) {
    let lock = QR_CACHE.get_or_init(|| Mutex::new(None));
    let Ok(mut guard) = lock.lock() else {
        return;
    };
    let need_build = guard
        .as_ref()
        .map(|c| c.data != data)
        .unwrap_or(true);
    if need_build {
        if let Ok(code) = QrCode::new(data.as_bytes()) {
            let w = code.width();
            let mut dark = Vec::with_capacity(w * w);
            for row in 0..w {
                for col in 0..w {
                    dark.push(code[(col, row)] == qrcode::Color::Dark);
                }
            }
            *guard = Some(CachedQr {
                data: data.to_string(),
                width: w,
                dark,
            });
        }
    }
    let Some(ref qr) = *guard else {
        r.fill_rect(x, y, size, size, Color::rgb(0x24282E));
        return;
    };

    let n = qr.width;
    let quiet = 2usize;
    let total = n + quiet * 2;
    let cell = (size / total as f32).floor().max(1.0);
    let actual = cell * total as f32;
    let ox = x + (size - actual) * 0.5;
    let oy = y + (size - actual) * 0.5;

    r.fill_rect(ox, oy, actual, actual, INK);
    for row in 0..n {
        for col in 0..n {
            if qr.dark[row * n + col] {
                r.fill_rect(
                    ox + (col + quiet) as f32 * cell,
                    oy + (row + quiet) as f32 * cell,
                    cell,
                    cell,
                    BG,
                );
            }
        }
    }
}
