//! Pure-Rust English + Arabic RTL text engine with shaped-run LRU cache (<0.15ms/frame).

use crate::palette::{Color, BLACK};
use crate::renderer::Renderer;
use cosmic_text::{
    Align, Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap,
};
use nier_platform::gl::{self, GlProfile};
use std::collections::HashMap;
use std::path::Path;

const ATLAS_SIZE: u32 = 1024;
const MAX_LAYOUT_CACHE: usize = 384;

#[derive(Copy, Clone)]
struct GlyphEntry {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    w: f32,
    h: f32,
    left: f32,
    top: f32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct LayoutKey {
    text: String,
    size_tenths: u16,
    max_w_px: u16,
    max_lines: u8,
    bold: bool,
    align: u8, // 0 left, 1 center, 2 right
}

struct CachedRun {
    glyphs: Vec<(GlyphEntry, f32, f32)>,
    width: f32,
    last_used: u64,
}

pub struct TextEngine {
    font_sys: FontSystem,
    swash: SwashCache,
    atlas_tex: gl::GLuint,
    atlas_x: u32,
    atlas_y: u32,
    row_h: u32,
    glyphs: HashMap<CacheKey, Option<GlyphEntry>>,
    layouts: HashMap<LayoutKey, CachedRun>,
    tick: u64,
}

impl TextEngine {
    pub fn new(fonts_dir: &Path) -> Self {
        let mut db = cosmic_text::fontdb::Database::new();
        for fname in ["InterVariable.ttf", "NotoSansArabic.ttf"] {
            let p = fonts_dir.join(fname);
            if let Ok(bytes) = std::fs::read(&p) {
                db.load_font_data(bytes);
            }
        }
        let font_sys = FontSystem::new_with_locale_and_db("en-US".into(), db);
        let atlas_tex = Self::create_atlas_tex();

        Self {
            font_sys,
            swash: SwashCache::new(),
            atlas_tex,
            atlas_x: 1,
            atlas_y: 1,
            row_h: 0,
            glyphs: HashMap::with_capacity(512),
            layouts: HashMap::with_capacity(256),
            tick: 0,
        }
    }

    fn atlas_formats() -> (gl::GLint, gl::GLenum) {
        if gl::profile() == GlProfile::DesktopCore33 {
            (gl::GL_R8 as gl::GLint, gl::GL_RED)
        } else {
            (gl::GL_ALPHA as gl::GLint, gl::GL_ALPHA)
        }
    }

    fn create_atlas_tex() -> gl::GLuint {
        let (internal_fmt, fmt) = Self::atlas_formats();
        unsafe {
            let mut tex: gl::GLuint = 0;
            gl::glGenTextures(1, &mut tex);
            gl::glBindTexture(gl::GL_TEXTURE_2D, tex);
            gl::glPixelStorei(gl::GL_UNPACK_ALIGNMENT, 1);
            gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MIN_FILTER, gl::GL_LINEAR);
            gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MAG_FILTER, gl::GL_LINEAR);
            gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_WRAP_S, gl::GL_CLAMP_TO_EDGE);
            gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_WRAP_T, gl::GL_CLAMP_TO_EDGE);
            let zero = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];
            gl::glTexImage2D(
                gl::GL_TEXTURE_2D,
                0,
                internal_fmt,
                ATLAS_SIZE as gl::GLsizei,
                ATLAS_SIZE as gl::GLsizei,
                0,
                fmt,
                gl::GL_UNSIGNED_BYTE,
                zero.as_ptr().cast(),
            );
            tex
        }
    }

    fn reset_atlas(&mut self) {
        self.glyphs.clear();
        self.layouts.clear();
        self.atlas_x = 1;
        self.atlas_y = 1;
        self.row_h = 0;
        let (_, fmt) = Self::atlas_formats();
        unsafe {
            gl::glBindTexture(gl::GL_TEXTURE_2D, self.atlas_tex);
            gl::glPixelStorei(gl::GL_UNPACK_ALIGNMENT, 1);
            let zero = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE) as usize];
            gl::glTexSubImage2D(
                gl::GL_TEXTURE_2D,
                0,
                0,
                0,
                ATLAS_SIZE as gl::GLsizei,
                ATLAS_SIZE as gl::GLsizei,
                fmt,
                gl::GL_UNSIGNED_BYTE,
                zero.as_ptr().cast(),
            );
        }
    }

    fn get_or_upload(&mut self, key: CacheKey) -> Option<GlyphEntry> {
        if let Some(&entry) = self.glyphs.get(&key) {
            return entry;
        }
        let Some(img) = self.swash.get_image_uncached(&mut self.font_sys, key) else {
            self.glyphs.insert(key, None);
            return None;
        };
        let gw = img.placement.width;
        let gh = img.placement.height;
        if gw == 0 || gh == 0 {
            self.glyphs.insert(key, None);
            return None;
        }

        if self.atlas_x + gw + 1 >= ATLAS_SIZE {
            self.atlas_x = 1;
            self.atlas_y += self.row_h + 1;
            self.row_h = 0;
        }
        if self.atlas_y + gh + 1 >= ATLAS_SIZE {
            self.reset_atlas();
        }

        let ax = self.atlas_x;
        let ay = self.atlas_y;
        self.atlas_x += gw + 1;
        self.row_h = self.row_h.max(gh);

        let alpha_bytes: Vec<u8> = match img.content {
            cosmic_text::SwashContent::Mask => img.data,
            cosmic_text::SwashContent::Color => {
                img.data.as_chunks::<4>().0.iter().map(|px| px[3]).collect()
            }
            cosmic_text::SwashContent::SubpixelMask => {
                img.data.as_chunks::<4>().0.iter().map(|px| px[1]).collect()
            }
        };

        let (_, fmt) = Self::atlas_formats();
        unsafe {
            gl::glBindTexture(gl::GL_TEXTURE_2D, self.atlas_tex);
            gl::glPixelStorei(gl::GL_UNPACK_ALIGNMENT, 1);
            gl::glTexSubImage2D(
                gl::GL_TEXTURE_2D,
                0,
                ax as gl::GLint,
                ay as gl::GLint,
                gw as gl::GLsizei,
                gh as gl::GLsizei,
                fmt,
                gl::GL_UNSIGNED_BYTE,
                alpha_bytes.as_ptr().cast(),
            );
        }

        let inv = 1.0 / ATLAS_SIZE as f32;
        let entry = GlyphEntry {
            u0: ax as f32 * inv,
            v0: ay as f32 * inv,
            u1: (ax + gw) as f32 * inv,
            v1: (ay + gh) as f32 * inv,
            w: gw as f32,
            h: gh as f32,
            left: img.placement.left as f32,
            top: img.placement.top as f32,
        };
        self.glyphs.insert(key, Some(entry));
        Some(entry)
    }

    fn ensure_layout(
        &mut self,
        text: &str,
        size: f32,
        max_w: f32,
        max_lines: u8,
        bold: bool,
        align_code: u8,
    ) -> LayoutKey {
        self.tick = self.tick.wrapping_add(1);
        let key = LayoutKey {
            text: text.to_string(),
            size_tenths: (size * 10.0).round() as u16,
            max_w_px: max_w.round().clamp(1.0, 4096.0) as u16,
            max_lines,
            bold,
            align: align_code,
        };
        if let Some(cached) = self.layouts.get_mut(&key) {
            cached.last_used = self.tick;
            return key;
        }

        if self.layouts.len() >= MAX_LAYOUT_CACHE {
            if let Some(oldest) = self
                .layouts
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
            {
                self.layouts.remove(&oldest);
            }
        }

        let metrics = Metrics::new(size, size * 1.3);
        let mut buf = Buffer::new(&mut self.font_sys, metrics);
        buf.set_wrap(&mut self.font_sys, Wrap::WordOrGlyph);
        buf.set_size(&mut self.font_sys, Some(max_w), None);
        let attrs = Attrs::new()
            .family(Family::SansSerif)
            .weight(if bold { Weight::SEMIBOLD } else { Weight::NORMAL });
        let align = match align_code {
            1 => Some(Align::Center),
            2 => Some(Align::Right),
            _ => None,
        };
        buf.set_text(&mut self.font_sys, text, attrs, Shaping::Advanced);
        for line in buf.lines.iter_mut() {
            line.set_align(align);
        }
        buf.shape_until_scroll(&mut self.font_sys, false);

        let mut glyphs = Vec::new();
        let mut max_run_w = 0.0f32;
        for (line_idx, run) in buf.layout_runs().enumerate() {
            if max_lines > 0 && line_idx >= max_lines as usize {
                break;
            }
            max_run_w = max_run_w.max(run.line_w);
            for glyph in run.glyphs {
                let phys = glyph.physical((0.0, run.line_y), 1.0);
                if let Some(entry) = self.get_or_upload(phys.cache_key) {
                    let gx = phys.x as f32 + entry.left;
                    let gy = phys.y as f32 - entry.top;
                    glyphs.push((entry, gx, gy));
                }
            }
        }

        self.layouts.insert(
            key.clone(),
            CachedRun {
                glyphs,
                width: max_run_w,
                last_used: self.tick,
            },
        );
        key
    }

    pub fn measure_width(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        let key = self.ensure_layout(text, size, 1920.0, 1, bold, 0);
        self.layouts.get(&key).map(|c| c.width).unwrap_or(0.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        r: &mut Renderer,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        max_w: f32,
        bold: bool,
        color: Color,
    ) {
        self.draw_lines(r, text, x, y, size, max_w, 1, bold, 0, color, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_multiline(
        &mut self,
        r: &mut Renderer,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        max_w: f32,
        max_lines: u8,
        bold: bool,
        color: Color,
    ) {
        self.draw_lines(r, text, x, y, size, max_w, max_lines, bold, 0, color, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_centered(
        &mut self,
        r: &mut Renderer,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        w: f32,
        bold: bool,
        color: Color,
    ) {
        self.draw_lines(r, text, x, y, size, w, 1, bold, 1, color, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_right(
        &mut self,
        r: &mut Renderer,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        w: f32,
        bold: bool,
        color: Color,
    ) {
        self.draw_lines(r, text, x, y, size, w, 1, bold, 2, color, false);
    }

    /// Plain clean subtitle renderer: white text + dark outline, no background box, EN + Arabic RTL.
    pub fn draw_subtitle(&mut self, r: &mut Renderer, text: &str, x: f32, y: f32, size: f32, max_w: f32) {
        self.draw_lines(
            r,
            text,
            x,
            y,
            size,
            max_w,
            3,
            true,
            1,
            Color::rgb(0xFFFFFF),
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_lines(
        &mut self,
        r: &mut Renderer,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        max_w: f32,
        max_lines: u8,
        bold: bool,
        align: u8,
        color: Color,
        outline: bool,
    ) {
        if text.is_empty() {
            return;
        }
        let key = self.ensure_layout(text, size, max_w, max_lines, bold, align);
        let Some(cached) = self.layouts.get(&key) else {
            return;
        };

        if outline {
            let offsets = [
                (-2.0, -2.0),
                (2.0, -2.0),
                (-2.0, 2.0),
                (2.0, 2.0),
                (0.0, 2.5),
            ];
            for (ox, oy) in offsets {
                for &(e, gx, gy) in &cached.glyphs {
                    r.draw_alpha_quad(
                        self.atlas_tex,
                        x + gx + ox,
                        y + gy + oy,
                        e.w,
                        e.h,
                        e.u0,
                        e.v0,
                        e.u1,
                        e.v1,
                        BLACK,
                    );
                }
            }
        }

        for &(e, gx, gy) in &cached.glyphs {
            r.draw_alpha_quad(
                self.atlas_tex,
                x + gx,
                y + gy,
                e.w,
                e.h,
                e.u0,
                e.v0,
                e.u1,
                e.v1,
                color,
            );
        }
    }
}

impl Drop for TextEngine {
    fn drop(&mut self) {
        unsafe {
            gl::glDeleteTextures(1, &self.atlas_tex);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_arabic_text_with_noto_arabic() {
        let fonts_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
        let mut db = cosmic_text::fontdb::Database::new();
        for fname in ["InterVariable.ttf", "NotoSansArabic.ttf"] {
            let p = fonts_dir.join(fname);
            let bytes = std::fs::read(&p).expect("font file exists");
            db.load_font_data(bytes);
        }
        let families: Vec<String> = db
            .faces()
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .collect();
        eprintln!("LOADED FAMILIES: {:?}", families);

        let mut font_sys = FontSystem::new_with_locale_and_db("en-US".into(), db);
        let mut swash = SwashCache::new();
        let metrics = Metrics::new(42.0, 54.0);
        let mut buf = Buffer::new(&mut font_sys, metrics);
        buf.set_wrap(&mut font_sys, Wrap::WordOrGlyph);
        buf.set_size(&mut font_sys, Some(1680.0), None);
        let attrs = Attrs::new().family(Family::SansSerif).weight(Weight::SEMIBOLD);
        buf.set_text(&mut font_sys, "!أهلًا بكم أيها الأتباع الجدد", attrs, Shaping::Advanced);
        for line in buf.lines.iter_mut() {
            line.set_align(Some(Align::Center));
        }
        buf.shape_until_scroll(&mut font_sys, false);

        let mut non_empty = 0usize;
        let mut total_glyphs = 0usize;
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        for run in buf.layout_runs() {
            for g in run.glyphs {
                total_glyphs += 1;
                let phys = g.physical((0.0, run.line_y), 1.0);
                if let Some(img) = swash.get_image_uncached(&mut font_sys, phys.cache_key) {
                    if img.placement.width > 0 && img.placement.height > 0 {
                        let gx = phys.x as f32 + img.placement.left as f32;
                        min_x = min_x.min(gx);
                        max_x = max_x.max(gx + img.placement.width as f32);
                        non_empty += 1;
                    }
                }
            }
        }
        eprintln!("ARABIC CENTERED: total={total_glyphs}, rasterized={non_empty}, x={min_x:.1}..{max_x:.1}");
        assert!(non_empty >= 10, "Arabic glyphs failed to rasterize: {non_empty}/{total_glyphs}");
        assert!(min_x > 200.0 && max_x < 1480.0, "Arabic centered bbox out of bounds: {min_x}..{max_x}");
    }
}
