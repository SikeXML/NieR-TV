//! Ultra-lean OpenGL ES 2.0 / Desktop OpenGL 3.3 Core batched 2D renderer:
//! solid quads, seamless chamfered cuts, crisp 1px hairlines, smooth multi-stop scrims,
//! cover-cropped RGBA textures, and alpha glyphs.

use crate::palette::{Color, BG, INK};
use nier_platform::gl::{self, GlProfile};
use nier_platform::input::ViewportRect;
use std::ffi::{c_char, CStr};

const VERT_SRC_ES2: &[u8] = b"\
attribute vec2 a_pos;
attribute vec2 a_uv;
attribute vec4 a_col;
uniform vec2 u_res;
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    vec2 ndc = (a_pos / u_res) * 2.0 - 1.0;
    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
    v_uv = a_uv;
    v_col = a_col;
}
\0";

const FRAG_SRC_ES2: &[u8] = b"\
precision mediump float;
uniform sampler2D u_tex;
uniform int u_mode;
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    if (u_mode == 0) {
        gl_FragColor = v_col;
    } else if (u_mode == 1) {
        gl_FragColor = texture2D(u_tex, v_uv) * v_col;
    } else {
        float a = texture2D(u_tex, v_uv).a;
        gl_FragColor = vec4(v_col.rgb, v_col.a * a);
    }
}
\0";

const VERT_SRC_CORE33: &[u8] = b"\
#version 330 core
layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec4 a_col;
uniform vec2 u_res;
out vec2 v_uv;
out vec4 v_col;
void main() {
    vec2 ndc = (a_pos / u_res) * 2.0 - 1.0;
    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
    v_uv = a_uv;
    v_col = a_col;
}
\0";

const FRAG_SRC_CORE33: &[u8] = b"\
#version 330 core
uniform sampler2D u_tex;
uniform int u_mode;
in vec2 v_uv;
in vec4 v_col;
out vec4 frag_col;
void main() {
    if (u_mode == 0) {
        frag_col = v_col;
    } else if (u_mode == 1) {
        frag_col = texture(u_tex, v_uv) * v_col;
    } else {
        float a = texture(u_tex, v_uv).r;
        frag_col = vec4(v_col.rgb, v_col.a * a);
    }
}
\0";

#[repr(C)]
#[derive(Copy, Clone)]
struct Vertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum BatchMode {
    Solid,
    RgbaTex(gl::GLuint),
    AlphaTex(gl::GLuint),
}

pub struct Renderer {
    prog: gl::GLuint,
    vao: gl::GLuint,
    vbo: gl::GLuint,
    u_res: gl::GLint,
    u_tex: gl::GLint,
    u_mode: gl::GLint,
    width: f32,
    height: f32,
    viewport: ViewportRect,
    mode: BatchMode,
    verts: Vec<Vertex>,
}

fn compile_shader(kind: gl::GLenum, src: &[u8]) -> Result<gl::GLuint, String> {
    unsafe {
        let sh = gl::glCreateShader(kind);
        let ptr = src.as_ptr().cast::<c_char>();
        gl::glShaderSource(sh, 1, &ptr, std::ptr::null());
        gl::glCompileShader(sh);
        let mut ok: gl::GLint = 0;
        gl::glGetShaderiv(sh, gl::GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut buf = [0u8; 512];
            let mut len: gl::GLsizei = 0;
            gl::glGetShaderInfoLog(sh, buf.len() as gl::GLsizei, &mut len, buf.as_mut_ptr().cast());
            let msg = CStr::from_bytes_until_nul(&buf)
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "shader error".into());
            gl::glDeleteShader(sh);
            return Err(msg);
        }
        Ok(sh)
    }
}

impl Renderer {
    pub fn new(width: f32, height: f32) -> Result<Self, String> {
        let is_core = gl::profile() == GlProfile::DesktopCore33;
        unsafe {
            let (vs_src, fs_src) = if is_core {
                (VERT_SRC_CORE33, FRAG_SRC_CORE33)
            } else {
                (VERT_SRC_ES2, FRAG_SRC_ES2)
            };
            let vs = compile_shader(gl::GL_VERTEX_SHADER, vs_src)?;
            let fs = compile_shader(gl::GL_FRAGMENT_SHADER, fs_src)?;
            let prog = gl::glCreateProgram();
            gl::glAttachShader(prog, vs);
            gl::glAttachShader(prog, fs);
            if !is_core {
                gl::glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
                gl::glBindAttribLocation(prog, 1, c"a_uv".as_ptr());
                gl::glBindAttribLocation(prog, 2, c"a_col".as_ptr());
            }
            gl::glLinkProgram(prog);
            gl::glDeleteShader(vs);
            gl::glDeleteShader(fs);

            let mut ok: gl::GLint = 0;
            gl::glGetProgramiv(prog, gl::GL_LINK_STATUS, &mut ok);
            if ok == 0 {
                let mut buf = [0u8; 512];
                let mut len: gl::GLsizei = 0;
                gl::glGetProgramInfoLog(prog, buf.len() as gl::GLsizei, &mut len, buf.as_mut_ptr().cast());
                gl::glDeleteProgram(prog);
                let msg = CStr::from_bytes_until_nul(&buf)
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                return Err(if msg.is_empty() {
                    "GL program link failed".into()
                } else {
                    format!("GL program link failed: {msg}")
                });
            }

            let u_res = gl::glGetUniformLocation(prog, c"u_res".as_ptr());
            let u_tex = gl::glGetUniformLocation(prog, c"u_tex".as_ptr());
            let u_mode = gl::glGetUniformLocation(prog, c"u_mode".as_ptr());

            let (mut vao, mut vbo) = (0u32, 0u32);
            if is_core {
                gl::glGenVertexArrays(1, &mut vao);
                gl::glGenBuffers(1, &mut vbo);
                gl::glBindVertexArray(vao);
                gl::glBindBuffer(gl::GL_ARRAY_BUFFER, vbo);
                let stride = std::mem::size_of::<Vertex>() as gl::GLsizei;
                gl::glEnableVertexAttribArray(0);
                gl::glEnableVertexAttribArray(1);
                gl::glEnableVertexAttribArray(2);
                gl::glVertexAttribPointer(0, 2, gl::GL_FLOAT, gl::GL_FALSE, stride, std::ptr::null());
                gl::glVertexAttribPointer(1, 2, gl::GL_FLOAT, gl::GL_FALSE, stride, 8usize as *const _);
                gl::glVertexAttribPointer(2, 4, gl::GL_FLOAT, gl::GL_FALSE, stride, 16usize as *const _);
                gl::glBindBuffer(gl::GL_ARRAY_BUFFER, 0);
                gl::glBindVertexArray(0);
            }

            gl::glEnable(gl::GL_BLEND);
            gl::glBlendFunc(gl::GL_SRC_ALPHA, gl::GL_ONE_MINUS_SRC_ALPHA);

            Ok(Self {
                prog,
                vao,
                vbo,
                u_res,
                u_tex,
                u_mode,
                width,
                height,
                viewport: ViewportRect {
                    x: 0,
                    y: 0,
                    w: width as i32,
                    h: height as i32,
                },
                mode: BatchMode::Solid,
                verts: Vec::with_capacity(8192),
            })
        }
    }

    pub fn viewport(&self) -> ViewportRect {
        self.viewport
    }

    pub fn begin_frame(&mut self, clear: Color, drawable_w: i32, drawable_h: i32) {
        let dw = drawable_w.max(1);
        let dh = drawable_h.max(1);
        self.viewport = ViewportRect::fit_aspect(dw, dh, self.width, self.height);
        unsafe {
            gl::glBindFramebuffer(gl::GL_FRAMEBUFFER, 0);
            gl::glViewport(0, 0, dw, dh);
            gl::glDisable(gl::GL_SCISSOR_TEST);
            gl::glClearColor(clear.r, clear.g, clear.b, clear.a);
            gl::glClear(gl::GL_COLOR_BUFFER_BIT);
            gl::glViewport(self.viewport.x, self.viewport.y, self.viewport.w, self.viewport.h);
            gl::glEnable(gl::GL_BLEND);
            gl::glBlendFunc(gl::GL_SRC_ALPHA, gl::GL_ONE_MINUS_SRC_ALPHA);
        }
        self.verts.clear();
        self.mode = BatchMode::Solid;
    }

    /// Begins an alpha-blended UI/subtitle overlay frame WITHOUT clearing the framebuffer
    /// (used when an OpenGL video backend such as libmpv already rendered the frame underneath).
    pub fn begin_frame_overlay(&mut self, drawable_w: i32, drawable_h: i32) {
        let dw = drawable_w.max(1);
        let dh = drawable_h.max(1);
        self.viewport = ViewportRect::fit_aspect(dw, dh, self.width, self.height);
        unsafe {
            gl::glBindFramebuffer(gl::GL_FRAMEBUFFER, 0);
            gl::glDisable(gl::GL_SCISSOR_TEST);
            gl::glDisable(gl::GL_DEPTH_TEST);
            gl::glDisable(gl::GL_CULL_FACE);
            gl::glViewport(self.viewport.x, self.viewport.y, self.viewport.w, self.viewport.h);
            gl::glEnable(gl::GL_BLEND);
            gl::glBlendFunc(gl::GL_SRC_ALPHA, gl::GL_ONE_MINUS_SRC_ALPHA);
        }
        self.verts.clear();
        self.mode = BatchMode::Solid;
    }

    pub fn set_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.flush();
        let sx = self.viewport.w as f32 / self.width;
        let sy = self.viewport.h as f32 / self.height;
        let px = self.viewport.x + (x * sx).round() as gl::GLint;
        let pw = (w * sx).round().max(0.0) as gl::GLsizei;
        let ph = (h * sy).round().max(0.0) as gl::GLsizei;
        let py = self.viewport.y + self.viewport.h - ((y + h) * sy).round() as gl::GLint;
        unsafe {
            gl::glEnable(gl::GL_SCISSOR_TEST);
            gl::glScissor(px, py, pw, ph);
        }
    }

    pub fn clear_clip(&mut self) {
        self.flush();
        unsafe {
            gl::glDisable(gl::GL_SCISSOR_TEST);
        }
    }

    fn set_mode(&mut self, next: BatchMode) {
        if self.mode != next {
            self.flush();
            self.mode = next;
        }
    }

    pub fn flush(&mut self) {
        if self.verts.is_empty() {
            return;
        }
        unsafe {
            gl::glUseProgram(self.prog);
            gl::glUniform2f(self.u_res, self.width, self.height);
            match self.mode {
                BatchMode::Solid => {
                    gl::glUniform1i(self.u_mode, 0);
                }
                BatchMode::RgbaTex(tex) => {
                    gl::glActiveTexture(gl::GL_TEXTURE0);
                    gl::glBindTexture(gl::GL_TEXTURE_2D, tex);
                    gl::glUniform1i(self.u_tex, 0);
                    gl::glUniform1i(self.u_mode, 1);
                }
                BatchMode::AlphaTex(tex) => {
                    gl::glActiveTexture(gl::GL_TEXTURE0);
                    gl::glBindTexture(gl::GL_TEXTURE_2D, tex);
                    gl::glUniform1i(self.u_tex, 0);
                    gl::glUniform1i(self.u_mode, 2);
                }
            }

            if self.vao != 0 && self.vbo != 0 {
                let byte_len = (self.verts.len() * std::mem::size_of::<Vertex>()) as gl::GLsizeiptr;
                gl::glBindVertexArray(self.vao);
                gl::glBindBuffer(gl::GL_ARRAY_BUFFER, self.vbo);
                gl::glBufferData(
                    gl::GL_ARRAY_BUFFER,
                    byte_len,
                    self.verts.as_ptr().cast(),
                    gl::GL_STREAM_DRAW,
                );
                gl::glDrawArrays(gl::GL_TRIANGLES, 0, self.verts.len() as gl::GLsizei);
                gl::glBindBuffer(gl::GL_ARRAY_BUFFER, 0);
                gl::glBindVertexArray(0);
            } else {
                let stride = std::mem::size_of::<Vertex>() as gl::GLsizei;
                let base = self.verts.as_ptr().cast::<u8>();
                gl::glEnableVertexAttribArray(0);
                gl::glEnableVertexAttribArray(1);
                gl::glEnableVertexAttribArray(2);
                gl::glVertexAttribPointer(0, 2, gl::GL_FLOAT, gl::GL_FALSE, stride, base.cast());
                gl::glVertexAttribPointer(1, 2, gl::GL_FLOAT, gl::GL_FALSE, stride, base.add(8).cast());
                gl::glVertexAttribPointer(2, 4, gl::GL_FLOAT, gl::GL_FALSE, stride, base.add(16).cast());
                gl::glDrawArrays(gl::GL_TRIANGLES, 0, self.verts.len() as gl::GLsizei);
            }
        }
        self.verts.clear();
    }

    fn push_tri(&mut self, a: Vertex, b: Vertex, c: Vertex) {
        self.verts.push(a);
        self.verts.push(b);
        self.verts.push(c);
    }

    fn v(x: f32, y: f32, u: f32, v: f32, c: Color) -> Vertex {
        Vertex { x, y, u, v, r: c.r, g: c.g, b: c.b, a: c.a }
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        self.set_mode(BatchMode::Solid);
        let v0 = Self::v(x, y, 0.0, 0.0, c);
        let v1 = Self::v(x + w, y, 0.0, 0.0, c);
        let v2 = Self::v(x + w, y + h, 0.0, 0.0, c);
        let v3 = Self::v(x, y + h, 0.0, 0.0, c);
        self.push_tri(v0, v1, v2);
        self.push_tri(v0, v2, v3);
    }

    pub fn fill_scrim_v(&mut self, x: f32, y: f32, w: f32, h: f32, top: Color, bottom: Color) {
        self.set_mode(BatchMode::Solid);
        let v0 = Self::v(x, y, 0.0, 0.0, top);
        let v1 = Self::v(x + w, y, 0.0, 0.0, top);
        let v2 = Self::v(x + w, y + h, 0.0, 0.0, bottom);
        let v3 = Self::v(x, y + h, 0.0, 0.0, bottom);
        self.push_tri(v0, v1, v2);
        self.push_tri(v0, v2, v3);
    }

    pub fn fill_scrim_h(&mut self, x: f32, y: f32, w: f32, h: f32, left: Color, right: Color) {
        self.set_mode(BatchMode::Solid);
        let v0 = Self::v(x, y, 0.0, 0.0, left);
        let v1 = Self::v(x + w, y, 0.0, 0.0, right);
        let v2 = Self::v(x + w, y + h, 0.0, 0.0, right);
        let v3 = Self::v(x, y + h, 0.0, 0.0, left);
        self.push_tri(v0, v1, v2);
        self.push_tri(v0, v2, v3);
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, c: Color) {
        self.fill_rect(x, y, w, t, c);
        self.fill_rect(x, y + h - t, w, t, c);
        self.fill_rect(x, y + t, t, (h - 2.0 * t).max(0.0), c);
        self.fill_rect(x + w - t, y + t, t, (h - 2.0 * t).max(0.0), c);
    }

    /// QA-audited card focus ring: 3px dark matte gap + 3px crisp off-white outer ring (pops on white posters).
    pub fn draw_card_focus(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.stroke_rect(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 3.0, BG);
        self.stroke_rect(x - 6.0, y - 6.0, w + 12.0, h + 12.0, 3.0, INK);
    }

    /// Filled 6-vertex rectangle with tiny 45-degree chamfer cuts on top-left and bottom-right.
    pub fn fill_chamfer(&mut self, x: f32, y: f32, w: f32, h: f32, cut: f32, c: Color) {
        self.set_mode(BatchMode::Solid);
        let k = cut.min(w * 0.4).min(h * 0.4);
        let pts = [
            Self::v(x + k, y, 0.0, 0.0, c),
            Self::v(x + w, y, 0.0, 0.0, c),
            Self::v(x + w, y + h - k, 0.0, 0.0, c),
            Self::v(x + w - k, y + h, 0.0, 0.0, c),
            Self::v(x, y + h, 0.0, 0.0, c),
            Self::v(x, y + k, 0.0, 0.0, c),
        ];
        for i in 1..(pts.len() - 1) {
            self.push_tri(pts[0], pts[i], pts[i + 1]);
        }
    }

    /// Seamless unbroken chamfered card/button: outer bevel border + inner fill.
    #[allow(clippy::too_many_arguments)]
    pub fn fill_chamfer_bordered(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cut: f32,
        border_t: f32,
        border_c: Color,
        fill_c: Color,
    ) {
        self.fill_chamfer(x, y, w, h, cut, border_c);
        self.fill_chamfer(
            x + border_t,
            y + border_t,
            (w - 2.0 * border_t).max(0.0),
            (h - 2.0 * border_t).max(0.0),
            (cut - border_t * 0.6).max(0.0),
            fill_c,
        );
    }

    /// Crisp vector downward triangle/chevron (zero missing-font-glyph risk on any TV).
    pub fn draw_chevron_down(&mut self, cx: f32, cy: f32, size: f32, c: Color) {
        self.set_mode(BatchMode::Solid);
        let hw = size * 0.55;
        let hh = size * 0.38;
        self.push_tri(
            Self::v(cx - hw, cy - hh, 0.0, 0.0, c),
            Self::v(cx + hw, cy - hh, 0.0, 0.0, c),
            Self::v(cx, cy + hh, 0.0, 0.0, c),
        );
    }

    /// Crisp vector play triangle centered at (cx, cy).
    pub fn draw_play_icon(&mut self, cx: f32, cy: f32, size: f32, c: Color) {
        self.set_mode(BatchMode::Solid);
        let hw = size * 0.45;
        let hh = size * 0.52;
        self.push_tri(
            Self::v(cx - hw * 0.8, cy - hh, 0.0, 0.0, c),
            Self::v(cx + hw * 1.1, cy, 0.0, 0.0, c),
            Self::v(cx - hw * 0.8, cy + hh, 0.0, 0.0, c),
        );
    }

    /// Crisp vector pause twin bars centered at (cx, cy).
    pub fn draw_pause_icon(&mut self, cx: f32, cy: f32, size: f32, c: Color) {
        let bw = (size * 0.24).max(3.0);
        let bh = size * 0.92;
        let gap = size * 0.22;
        self.fill_rect(cx - gap * 0.5 - bw, cy - bh * 0.5, bw, bh, c);
        self.fill_rect(cx + gap * 0.5, cy - bh * 0.5, bw, bh, c);
    }

    /// Crisp vector skip-next icon (triangle + bar) centered at (cx, cy).
    pub fn draw_next_icon(&mut self, cx: f32, cy: f32, size: f32, c: Color) {
        self.draw_play_icon(cx - size * 0.16, cy, size * 0.88, c);
        let bw = (size * 0.16).max(2.5);
        let bh = size * 0.88;
        self.fill_rect(cx + size * 0.30, cy - bh * 0.5, bw, bh, c);
    }

    /// Draws an RGBA texture using aspect-fill ("cover") UVs so posters/backdrops never stretch.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_texture_cover(
        &mut self,
        tex: gl::GLuint,
        tex_w: u32,
        tex_h: u32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        alpha: f32,
    ) {
        if tex == 0 || tex_w == 0 || tex_h == 0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        let dst_aspect = w / h;
        let src_aspect = tex_w as f32 / tex_h as f32;
        let (u0, v0, u1, v1) = if src_aspect > dst_aspect {
            let keep = dst_aspect / src_aspect;
            let pad = (1.0 - keep) * 0.5;
            (pad, 0.0, 1.0 - pad, 1.0)
        } else {
            let keep = src_aspect / dst_aspect;
            let pad = (1.0 - keep) * 0.5;
            (0.0, pad, 1.0, 1.0 - pad)
        };

        self.set_mode(BatchMode::RgbaTex(tex));
        let c = Color { r: 1.0, g: 1.0, b: 1.0, a: alpha };
        let p0 = Self::v(x, y, u0, v0, c);
        let p1 = Self::v(x + w, y, u1, v0, c);
        let p2 = Self::v(x + w, y + h, u1, v1, c);
        let p3 = Self::v(x, y + h, u0, v1, c);
        self.push_tri(p0, p1, p2);
        self.push_tri(p0, p2, p3);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_alpha_quad(
        &mut self,
        tex: gl::GLuint,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        c: Color,
    ) {
        self.set_mode(BatchMode::AlphaTex(tex));
        let p0 = Self::v(x, y, u0, v0, c);
        let p1 = Self::v(x + w, y, u1, v0, c);
        let p2 = Self::v(x + w, y + h, u1, v1, c);
        let p3 = Self::v(x, y + h, u0, v1, c);
        self.push_tri(p0, p1, p2);
        self.push_tri(p0, p2, p3);
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if self.vbo != 0 {
                gl::glDeleteBuffers(1, &self.vbo);
            }
            if self.vao != 0 {
                gl::glDeleteVertexArrays(1, &self.vao);
            }
            gl::glDeleteProgram(self.prog);
        }
    }
}
