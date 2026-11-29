//! Unified OpenGL ES 2.0 / Desktop OpenGL 3.3 Core dispatch table.
//! - Zero external crate dependencies.
//! - Lock-free `OnceLock` lookup after one-time platform initialization.
//! - Falls back cleanly to no-op stubs when uninitialized (e.g. headless `cargo test`).
#![allow(non_camel_case_types, non_snake_case, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::sync::OnceLock;

pub type GLenum = c_uint;
pub type GLboolean = u8;
pub type GLbitfield = c_uint;
pub type GLint = c_int;
pub type GLsizei = c_int;
pub type GLsizeiptr = isize;
pub type GLuint = c_uint;
pub type GLfloat = f32;

pub const GL_FALSE: GLboolean = 0;
pub const GL_TRIANGLES: GLenum = 0x0004;
pub const GL_SRC_ALPHA: GLenum = 0x0302;
pub const GL_ONE_MINUS_SRC_ALPHA: GLenum = 0x0303;
pub const GL_CULL_FACE: GLenum = 0x0B44;
pub const GL_DEPTH_TEST: GLenum = 0x0B71;
pub const GL_BLEND: GLenum = 0x0BE2;
pub const GL_SCISSOR_TEST: GLenum = 0x0C11;
pub const GL_UNPACK_ALIGNMENT: GLenum = 0x0CF5;
pub const GL_TEXTURE_2D: GLenum = 0x0DE1;
pub const GL_UNSIGNED_BYTE: GLenum = 0x1401;
pub const GL_FLOAT: GLenum = 0x1406;
pub const GL_RED: GLenum = 0x1903;
pub const GL_ALPHA: GLenum = 0x1906;
pub const GL_RGBA: GLenum = 0x1908;
pub const GL_R8: GLenum = 0x8229;
pub const GL_LINEAR: GLint = 0x2601;
pub const GL_TEXTURE_MAG_FILTER: GLenum = 0x2800;
pub const GL_TEXTURE_MIN_FILTER: GLenum = 0x2801;
pub const GL_TEXTURE_WRAP_S: GLenum = 0x2802;
pub const GL_TEXTURE_WRAP_T: GLenum = 0x2803;
pub const GL_CLAMP_TO_EDGE: GLint = 0x812F;
pub const GL_TEXTURE0: GLenum = 0x84C0;
pub const GL_ARRAY_BUFFER: GLenum = 0x8892;
pub const GL_STREAM_DRAW: GLenum = 0x88E0;
pub const GL_FRAGMENT_SHADER: GLenum = 0x8B30;
pub const GL_VERTEX_SHADER: GLenum = 0x8B31;
pub const GL_COMPILE_STATUS: GLenum = 0x8B81;
pub const GL_LINK_STATUS: GLenum = 0x8B82;
pub const GL_FRAMEBUFFER: GLenum = 0x8D40;
pub const GL_COLOR_BUFFER_BIT: GLbitfield = 0x0000_4000;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum GlProfile {
    Stub,
    Gles2,
    DesktopCore33,
}

#[derive(Copy, Clone)]
pub struct GlTable {
    pub profile: GlProfile,
    pub viewport: unsafe extern "system" fn(GLint, GLint, GLsizei, GLsizei),
    pub clear_color: unsafe extern "system" fn(GLfloat, GLfloat, GLfloat, GLfloat),
    pub clear: unsafe extern "system" fn(GLbitfield),
    pub enable: unsafe extern "system" fn(GLenum),
    pub disable: unsafe extern "system" fn(GLenum),
    pub blend_func: unsafe extern "system" fn(GLenum, GLenum),
    pub scissor: unsafe extern "system" fn(GLint, GLint, GLsizei, GLsizei),
    pub create_shader: unsafe extern "system" fn(GLenum) -> GLuint,
    pub shader_source: unsafe extern "system" fn(GLuint, GLsizei, *const *const c_char, *const GLint),
    pub compile_shader: unsafe extern "system" fn(GLuint),
    pub get_shaderiv: unsafe extern "system" fn(GLuint, GLenum, *mut GLint),
    pub get_shader_info_log: unsafe extern "system" fn(GLuint, GLsizei, *mut GLsizei, *mut c_char),
    pub create_program: unsafe extern "system" fn() -> GLuint,
    pub attach_shader: unsafe extern "system" fn(GLuint, GLuint),
    pub bind_attrib_location: unsafe extern "system" fn(GLuint, GLuint, *const c_char),
    pub link_program: unsafe extern "system" fn(GLuint),
    pub get_programiv: unsafe extern "system" fn(GLuint, GLenum, *mut GLint),
    pub get_program_info_log: Option<unsafe extern "system" fn(GLuint, GLsizei, *mut GLsizei, *mut c_char)>,
    pub use_program: unsafe extern "system" fn(GLuint),
    pub delete_shader: unsafe extern "system" fn(GLuint),
    pub delete_program: unsafe extern "system" fn(GLuint),
    pub get_uniform_location: unsafe extern "system" fn(GLuint, *const c_char) -> GLint,
    pub uniform1i: unsafe extern "system" fn(GLint, GLint),
    pub uniform2f: unsafe extern "system" fn(GLint, GLfloat, GLfloat),
    pub gen_textures: unsafe extern "system" fn(GLsizei, *mut GLuint),
    pub delete_textures: unsafe extern "system" fn(GLsizei, *const GLuint),
    pub bind_texture: unsafe extern "system" fn(GLenum, GLuint),
    pub tex_parameteri: unsafe extern "system" fn(GLenum, GLenum, GLint),
    pub tex_image_2d: unsafe extern "system" fn(
        GLenum,
        GLint,
        GLint,
        GLsizei,
        GLsizei,
        GLint,
        GLenum,
        GLenum,
        *const c_void,
    ),
    pub tex_sub_image_2d: unsafe extern "system" fn(
        GLenum,
        GLint,
        GLint,
        GLint,
        GLsizei,
        GLsizei,
        GLenum,
        GLenum,
        *const c_void,
    ),
    pub pixel_storei: unsafe extern "system" fn(GLenum, GLint),
    pub active_texture: unsafe extern "system" fn(GLenum),
    pub enable_vertex_attrib_array: unsafe extern "system" fn(GLuint),
    pub vertex_attrib_pointer:
        unsafe extern "system" fn(GLuint, GLint, GLenum, GLboolean, GLsizei, *const c_void),
    pub draw_arrays: unsafe extern "system" fn(GLenum, GLint, GLsizei),
    pub gen_vertex_arrays: Option<unsafe extern "system" fn(GLsizei, *mut GLuint)>,
    pub delete_vertex_arrays: Option<unsafe extern "system" fn(GLsizei, *const GLuint)>,
    pub bind_vertex_array: Option<unsafe extern "system" fn(GLuint)>,
    pub gen_buffers: Option<unsafe extern "system" fn(GLsizei, *mut GLuint)>,
    pub delete_buffers: Option<unsafe extern "system" fn(GLsizei, *const GLuint)>,
    pub bind_buffer: Option<unsafe extern "system" fn(GLenum, GLuint)>,
    pub buffer_data: Option<unsafe extern "system" fn(GLenum, GLsizeiptr, *const c_void, GLenum)>,
    pub bind_framebuffer: Option<unsafe extern "system" fn(GLenum, GLuint)>,
}

unsafe impl Send for GlTable {}
unsafe impl Sync for GlTable {}

unsafe extern "system" fn stub_viewport(_x: GLint, _y: GLint, _w: GLsizei, _h: GLsizei) {}
unsafe extern "system" fn stub_clear_color(_r: GLfloat, _g: GLfloat, _b: GLfloat, _a: GLfloat) {}
unsafe extern "system" fn stub_clear(_mask: GLbitfield) {}
unsafe extern "system" fn stub_enable(_cap: GLenum) {}
unsafe extern "system" fn stub_disable(_cap: GLenum) {}
unsafe extern "system" fn stub_blend_func(_s: GLenum, _d: GLenum) {}
unsafe extern "system" fn stub_scissor(_x: GLint, _y: GLint, _w: GLsizei, _h: GLsizei) {}
unsafe extern "system" fn stub_create_shader(_t: GLenum) -> GLuint { 1 }
unsafe extern "system" fn stub_shader_source(
    _s: GLuint,
    _c: GLsizei,
    _str: *const *const c_char,
    _l: *const GLint,
) {
}
unsafe extern "system" fn stub_compile_shader(_s: GLuint) {}
unsafe extern "system" fn stub_get_shaderiv(_s: GLuint, _p: GLenum, out: *mut GLint) {
    if !out.is_null() {
        *out = 1;
    }
}
unsafe extern "system" fn stub_get_shader_info_log(
    _s: GLuint,
    _m: GLsizei,
    _l: *mut GLsizei,
    _b: *mut c_char,
) {
}
unsafe extern "system" fn stub_create_program() -> GLuint { 1 }
unsafe extern "system" fn stub_attach_shader(_p: GLuint, _s: GLuint) {}
unsafe extern "system" fn stub_bind_attrib_location(_p: GLuint, _i: GLuint, _n: *const c_char) {}
unsafe extern "system" fn stub_link_program(_p: GLuint) {}
unsafe extern "system" fn stub_get_programiv(_p: GLuint, _pn: GLenum, out: *mut GLint) {
    if !out.is_null() {
        *out = 1;
    }
}
unsafe extern "system" fn stub_use_program(_p: GLuint) {}
unsafe extern "system" fn stub_delete_shader(_s: GLuint) {}
unsafe extern "system" fn stub_delete_program(_p: GLuint) {}
unsafe extern "system" fn stub_get_uniform_location(_p: GLuint, _n: *const c_char) -> GLint { 0 }
unsafe extern "system" fn stub_uniform1i(_l: GLint, _v: GLint) {}
unsafe extern "system" fn stub_uniform2f(_l: GLint, _v0: GLfloat, _v1: GLfloat) {}
unsafe extern "system" fn stub_gen_textures(_n: GLsizei, t: *mut GLuint) {
    if !t.is_null() {
        *t = 1;
    }
}
unsafe extern "system" fn stub_delete_textures(_n: GLsizei, _t: *const GLuint) {}
unsafe extern "system" fn stub_bind_texture(_t: GLenum, _id: GLuint) {}
unsafe extern "system" fn stub_tex_parameteri(_t: GLenum, _p: GLenum, _v: GLint) {}
unsafe extern "system" fn stub_tex_image_2d(
    _t: GLenum,
    _l: GLint,
    _i: GLint,
    _w: GLsizei,
    _h: GLsizei,
    _b: GLint,
    _f: GLenum,
    _ty: GLenum,
    _d: *const c_void,
) {
}
unsafe extern "system" fn stub_tex_sub_image_2d(
    _t: GLenum,
    _l: GLint,
    _x: GLint,
    _y: GLint,
    _w: GLsizei,
    _h: GLsizei,
    _f: GLenum,
    _ty: GLenum,
    _d: *const c_void,
) {
}
unsafe extern "system" fn stub_pixel_storei(_p: GLenum, _v: GLint) {}
unsafe extern "system" fn stub_active_texture(_t: GLenum) {}
unsafe extern "system" fn stub_enable_vertex_attrib_array(_i: GLuint) {}
unsafe extern "system" fn stub_vertex_attrib_pointer(
    _i: GLuint,
    _s: GLint,
    _t: GLenum,
    _n: GLboolean,
    _st: GLsizei,
    _p: *const c_void,
) {
}
unsafe extern "system" fn stub_draw_arrays(_m: GLenum, _f: GLint, _c: GLsizei) {}

const STUB_TABLE: GlTable = GlTable {
    profile: GlProfile::Stub,
    viewport: stub_viewport,
    clear_color: stub_clear_color,
    clear: stub_clear,
    enable: stub_enable,
    disable: stub_disable,
    blend_func: stub_blend_func,
    scissor: stub_scissor,
    create_shader: stub_create_shader,
    shader_source: stub_shader_source,
    compile_shader: stub_compile_shader,
    get_shaderiv: stub_get_shaderiv,
    get_shader_info_log: stub_get_shader_info_log,
    create_program: stub_create_program,
    attach_shader: stub_attach_shader,
    bind_attrib_location: stub_bind_attrib_location,
    link_program: stub_link_program,
    get_programiv: stub_get_programiv,
    get_program_info_log: None,
    use_program: stub_use_program,
    delete_shader: stub_delete_shader,
    delete_program: stub_delete_program,
    get_uniform_location: stub_get_uniform_location,
    uniform1i: stub_uniform1i,
    uniform2f: stub_uniform2f,
    gen_textures: stub_gen_textures,
    delete_textures: stub_delete_textures,
    bind_texture: stub_bind_texture,
    tex_parameteri: stub_tex_parameteri,
    tex_image_2d: stub_tex_image_2d,
    tex_sub_image_2d: stub_tex_sub_image_2d,
    pixel_storei: stub_pixel_storei,
    active_texture: stub_active_texture,
    enable_vertex_attrib_array: stub_enable_vertex_attrib_array,
    vertex_attrib_pointer: stub_vertex_attrib_pointer,
    draw_arrays: stub_draw_arrays,
    gen_vertex_arrays: None,
    delete_vertex_arrays: None,
    bind_vertex_array: None,
    gen_buffers: None,
    delete_buffers: None,
    bind_buffer: None,
    buffer_data: None,
    bind_framebuffer: None,
};

static GL_TABLE: OnceLock<GlTable> = OnceLock::new();

#[inline]
fn table() -> &'static GlTable {
    GL_TABLE.get().unwrap_or(&STUB_TABLE)
}

/// Initializes the global GL dispatch table from statically linked symbols (webOS / Android GLES2).
pub fn init_table(gl_table: GlTable) {
    let _ = GL_TABLE.set(gl_table);
}

unsafe fn load_req<T: Copy, F: FnMut(&'static CStr) -> *const c_void>(
    loader: &mut F,
    name: &'static CStr,
) -> Result<T, String> {
    let ptr = loader(name);
    if ptr.is_null() {
        return Err(format!("missing GL symbol {}", name.to_string_lossy()));
    }
    Ok(std::mem::transmute_copy(&ptr))
}

unsafe fn load_opt<T: Copy, F: FnMut(&'static CStr) -> *const c_void>(
    loader: &mut F,
    name: &'static CStr,
) -> Option<T> {
    let ptr = loader(name);
    if ptr.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&ptr))
    }
}

/// Dynamically loads the GL function table via `wglGetProcAddress` / `eglGetProcAddress`.
pub unsafe fn load_with<F>(profile: GlProfile, mut loader: F) -> Result<(), String>
where
    F: FnMut(&'static CStr) -> *const c_void,
{
    let tbl = GlTable {
        profile,
        viewport: load_req(&mut loader, c"glViewport")?,
        clear_color: load_req(&mut loader, c"glClearColor")?,
        clear: load_req(&mut loader, c"glClear")?,
        enable: load_req(&mut loader, c"glEnable")?,
        disable: load_req(&mut loader, c"glDisable")?,
        blend_func: load_req(&mut loader, c"glBlendFunc")?,
        scissor: load_req(&mut loader, c"glScissor")?,
        create_shader: load_req(&mut loader, c"glCreateShader")?,
        shader_source: load_req(&mut loader, c"glShaderSource")?,
        compile_shader: load_req(&mut loader, c"glCompileShader")?,
        get_shaderiv: load_req(&mut loader, c"glGetShaderiv")?,
        get_shader_info_log: load_req(&mut loader, c"glGetShaderInfoLog")?,
        create_program: load_req(&mut loader, c"glCreateProgram")?,
        attach_shader: load_req(&mut loader, c"glAttachShader")?,
        bind_attrib_location: load_req(&mut loader, c"glBindAttribLocation")?,
        link_program: load_req(&mut loader, c"glLinkProgram")?,
        get_programiv: load_req(&mut loader, c"glGetProgramiv")?,
        get_program_info_log: load_opt(&mut loader, c"glGetProgramInfoLog"),
        use_program: load_req(&mut loader, c"glUseProgram")?,
        delete_shader: load_req(&mut loader, c"glDeleteShader")?,
        delete_program: load_req(&mut loader, c"glDeleteProgram")?,
        get_uniform_location: load_req(&mut loader, c"glGetUniformLocation")?,
        uniform1i: load_req(&mut loader, c"glUniform1i")?,
        uniform2f: load_req(&mut loader, c"glUniform2f")?,
        gen_textures: load_req(&mut loader, c"glGenTextures")?,
        delete_textures: load_req(&mut loader, c"glDeleteTextures")?,
        bind_texture: load_req(&mut loader, c"glBindTexture")?,
        tex_parameteri: load_req(&mut loader, c"glTexParameteri")?,
        tex_image_2d: load_req(&mut loader, c"glTexImage2D")?,
        tex_sub_image_2d: load_req(&mut loader, c"glTexSubImage2D")?,
        pixel_storei: load_req(&mut loader, c"glPixelStorei")?,
        active_texture: load_req(&mut loader, c"glActiveTexture")?,
        enable_vertex_attrib_array: load_req(&mut loader, c"glEnableVertexAttribArray")?,
        vertex_attrib_pointer: load_req(&mut loader, c"glVertexAttribPointer")?,
        draw_arrays: load_req(&mut loader, c"glDrawArrays")?,
        gen_vertex_arrays: load_opt(&mut loader, c"glGenVertexArrays"),
        delete_vertex_arrays: load_opt(&mut loader, c"glDeleteVertexArrays"),
        bind_vertex_array: load_opt(&mut loader, c"glBindVertexArray"),
        gen_buffers: load_opt(&mut loader, c"glGenBuffers"),
        delete_buffers: load_opt(&mut loader, c"glDeleteBuffers"),
        bind_buffer: load_opt(&mut loader, c"glBindBuffer"),
        buffer_data: load_opt(&mut loader, c"glBufferData"),
        bind_framebuffer: load_opt(&mut loader, c"glBindFramebuffer"),
    };
    if profile == GlProfile::DesktopCore33
        && (tbl.gen_vertex_arrays.is_none()
            || tbl.bind_vertex_array.is_none()
            || tbl.gen_buffers.is_none()
            || tbl.bind_buffer.is_none()
            || tbl.buffer_data.is_none())
    {
        return Err("Desktop Core 3.3 requires VAO/VBO functions".into());
    }
    let _ = GL_TABLE.set(tbl);
    Ok(())
}

pub fn profile() -> GlProfile {
    table().profile
}

pub unsafe fn glViewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei) {
    (table().viewport)(x, y, width, height);
}
pub unsafe fn glClearColor(r: GLfloat, g: GLfloat, b: GLfloat, a: GLfloat) {
    (table().clear_color)(r, g, b, a);
}
pub unsafe fn glClear(mask: GLbitfield) {
    (table().clear)(mask);
}
pub unsafe fn glEnable(cap: GLenum) {
    (table().enable)(cap);
}
pub unsafe fn glDisable(cap: GLenum) {
    (table().disable)(cap);
}
pub unsafe fn glBlendFunc(sfactor: GLenum, dfactor: GLenum) {
    (table().blend_func)(sfactor, dfactor);
}
pub unsafe fn glScissor(x: GLint, y: GLint, width: GLsizei, height: GLsizei) {
    (table().scissor)(x, y, width, height);
}
pub unsafe fn glCreateShader(shader_type: GLenum) -> GLuint {
    (table().create_shader)(shader_type)
}
pub unsafe fn glShaderSource(
    shader: GLuint,
    count: GLsizei,
    string: *const *const c_char,
    length: *const GLint,
) {
    (table().shader_source)(shader, count, string, length);
}
pub unsafe fn glCompileShader(shader: GLuint) {
    (table().compile_shader)(shader);
}
pub unsafe fn glGetShaderiv(shader: GLuint, pname: GLenum, params: *mut GLint) {
    (table().get_shaderiv)(shader, pname, params);
}
pub unsafe fn glGetShaderInfoLog(
    shader: GLuint,
    max_length: GLsizei,
    length: *mut GLsizei,
    info_log: *mut c_char,
) {
    (table().get_shader_info_log)(shader, max_length, length, info_log);
}
pub unsafe fn glCreateProgram() -> GLuint {
    (table().create_program)()
}
pub unsafe fn glAttachShader(program: GLuint, shader: GLuint) {
    (table().attach_shader)(program, shader);
}
pub unsafe fn glBindAttribLocation(program: GLuint, index: GLuint, name: *const c_char) {
    (table().bind_attrib_location)(program, index, name);
}
pub unsafe fn glLinkProgram(program: GLuint) {
    (table().link_program)(program);
}
pub unsafe fn glGetProgramiv(program: GLuint, pname: GLenum, params: *mut GLint) {
    (table().get_programiv)(program, pname, params);
}
pub unsafe fn glGetProgramInfoLog(
    program: GLuint,
    max_length: GLsizei,
    length: *mut GLsizei,
    info_log: *mut c_char,
) {
    if let Some(f) = table().get_program_info_log {
        f(program, max_length, length, info_log);
    }
}
pub unsafe fn glUseProgram(program: GLuint) {
    (table().use_program)(program);
}
pub unsafe fn glDeleteShader(shader: GLuint) {
    (table().delete_shader)(shader);
}
pub unsafe fn glDeleteProgram(program: GLuint) {
    (table().delete_program)(program);
}
pub unsafe fn glGetUniformLocation(program: GLuint, name: *const c_char) -> GLint {
    (table().get_uniform_location)(program, name)
}
pub unsafe fn glUniform1i(location: GLint, v0: GLint) {
    (table().uniform1i)(location, v0);
}
pub unsafe fn glUniform2f(location: GLint, v0: GLfloat, v1: GLfloat) {
    (table().uniform2f)(location, v0, v1);
}
pub unsafe fn glGenTextures(n: GLsizei, textures: *mut GLuint) {
    (table().gen_textures)(n, textures);
}
pub unsafe fn glDeleteTextures(n: GLsizei, textures: *const GLuint) {
    (table().delete_textures)(n, textures);
}
pub unsafe fn glBindTexture(target: GLenum, texture: GLuint) {
    (table().bind_texture)(target, texture);
}
pub unsafe fn glTexParameteri(target: GLenum, pname: GLenum, param: GLint) {
    (table().tex_parameteri)(target, pname, param);
}
#[allow(clippy::too_many_arguments)]
pub unsafe fn glTexImage2D(
    target: GLenum,
    level: GLint,
    internalformat: GLint,
    width: GLsizei,
    height: GLsizei,
    border: GLint,
    format: GLenum,
    type_: GLenum,
    data: *const c_void,
) {
    (table().tex_image_2d)(
        target,
        level,
        internalformat,
        width,
        height,
        border,
        format,
        type_,
        data,
    );
}
#[allow(clippy::too_many_arguments)]
pub unsafe fn glTexSubImage2D(
    target: GLenum,
    level: GLint,
    xoffset: GLint,
    yoffset: GLint,
    width: GLsizei,
    height: GLsizei,
    format: GLenum,
    type_: GLenum,
    data: *const c_void,
) {
    (table().tex_sub_image_2d)(
        target, level, xoffset, yoffset, width, height, format, type_, data,
    );
}
pub unsafe fn glPixelStorei(pname: GLenum, param: GLint) {
    (table().pixel_storei)(pname, param);
}
pub unsafe fn glActiveTexture(texture: GLenum) {
    (table().active_texture)(texture);
}
pub unsafe fn glEnableVertexAttribArray(index: GLuint) {
    (table().enable_vertex_attrib_array)(index);
}
pub unsafe fn glVertexAttribPointer(
    index: GLuint,
    size: GLint,
    type_: GLenum,
    normalized: GLboolean,
    stride: GLsizei,
    pointer: *const c_void,
) {
    (table().vertex_attrib_pointer)(index, size, type_, normalized, stride, pointer);
}
pub unsafe fn glDrawArrays(mode: GLenum, first: GLint, count: GLsizei) {
    (table().draw_arrays)(mode, first, count);
}
pub unsafe fn glGenVertexArrays(n: GLsizei, arrays: *mut GLuint) {
    if let Some(f) = table().gen_vertex_arrays {
        f(n, arrays);
    }
}
pub unsafe fn glDeleteVertexArrays(n: GLsizei, arrays: *const GLuint) {
    if let Some(f) = table().delete_vertex_arrays {
        f(n, arrays);
    }
}
pub unsafe fn glBindVertexArray(array: GLuint) {
    if let Some(f) = table().bind_vertex_array {
        f(array);
    }
}
pub unsafe fn glGenBuffers(n: GLsizei, buffers: *mut GLuint) {
    if let Some(f) = table().gen_buffers {
        f(n, buffers);
    }
}
pub unsafe fn glDeleteBuffers(n: GLsizei, buffers: *const GLuint) {
    if let Some(f) = table().delete_buffers {
        f(n, buffers);
    }
}
pub unsafe fn glBindBuffer(target: GLenum, buffer: GLuint) {
    if let Some(f) = table().bind_buffer {
        f(target, buffer);
    }
}
pub unsafe fn glBufferData(
    target: GLenum,
    size: GLsizeiptr,
    data: *const c_void,
    usage: GLenum,
) {
    if let Some(f) = table().buffer_data {
        f(target, size, data, usage);
    }
}
pub unsafe fn glBindFramebuffer(target: GLenum, framebuffer: GLuint) {
    if let Some(f) = table().bind_framebuffer {
        f(target, framebuffer);
    }
}
