//! Registers statically-linked Android OpenGL ES 2.0 (`libGLESv2.so`) symbols into `nier_platform::gl`.
#![allow(non_camel_case_types, non_snake_case, clippy::missing_safety_doc)]

#[cfg(target_os = "android")]
mod ffi {
    use nier_platform::gl::{
        GLbitfield, GLboolean, GLenum, GLfloat, GLint, GLsizei, GLuint, GlProfile, GlTable,
    };
    use std::ffi::{c_char, c_void};

    extern "system" {
        fn glViewport(x: GLint, y: GLint, width: GLsizei, height: GLsizei);
        fn glClearColor(r: GLfloat, g: GLfloat, b: GLfloat, a: GLfloat);
        fn glClear(mask: GLbitfield);
        fn glEnable(cap: GLenum);
        fn glDisable(cap: GLenum);
        fn glBlendFunc(sfactor: GLenum, dfactor: GLenum);
        fn glScissor(x: GLint, y: GLint, width: GLsizei, height: GLsizei);
        fn glCreateShader(shader_type: GLenum) -> GLuint;
        fn glShaderSource(
            shader: GLuint,
            count: GLsizei,
            string: *const *const c_char,
            length: *const GLint,
        );
        fn glCompileShader(shader: GLuint);
        fn glGetShaderiv(shader: GLuint, pname: GLenum, params: *mut GLint);
        fn glGetShaderInfoLog(
            shader: GLuint,
            max_length: GLsizei,
            length: *mut GLsizei,
            info_log: *mut c_char,
        );
        fn glCreateProgram() -> GLuint;
        fn glAttachShader(program: GLuint, shader: GLuint);
        fn glBindAttribLocation(program: GLuint, index: GLuint, name: *const c_char);
        fn glLinkProgram(program: GLuint);
        fn glGetProgramiv(program: GLuint, pname: GLenum, params: *mut GLint);
        fn glGetProgramInfoLog(
            program: GLuint,
            max_length: GLsizei,
            length: *mut GLsizei,
            info_log: *mut c_char,
        );
        fn glUseProgram(program: GLuint);
        fn glDeleteShader(shader: GLuint);
        fn glDeleteProgram(program: GLuint);
        fn glGetUniformLocation(program: GLuint, name: *const c_char) -> GLint;
        fn glUniform1i(location: GLint, v0: GLint);
        fn glUniform2f(location: GLint, v0: GLfloat, v1: GLfloat);
        fn glGenTextures(n: GLsizei, textures: *mut GLuint);
        fn glDeleteTextures(n: GLsizei, textures: *const GLuint);
        fn glBindTexture(target: GLenum, texture: GLuint);
        fn glTexParameteri(target: GLenum, pname: GLenum, param: GLint);
        fn glTexImage2D(
            target: GLenum,
            level: GLint,
            internalformat: GLint,
            width: GLsizei,
            height: GLsizei,
            border: GLint,
            format: GLenum,
            type_: GLenum,
            data: *const c_void,
        );
        fn glTexSubImage2D(
            target: GLenum,
            level: GLint,
            xoffset: GLint,
            yoffset: GLint,
            width: GLsizei,
            height: GLsizei,
            format: GLenum,
            type_: GLenum,
            data: *const c_void,
        );
        fn glPixelStorei(pname: GLenum, param: GLint);
        fn glActiveTexture(texture: GLenum);
        fn glEnableVertexAttribArray(index: GLuint);
        fn glVertexAttribPointer(
            index: GLuint,
            size: GLint,
            type_: GLenum,
            normalized: GLboolean,
            stride: GLsizei,
            pointer: *const c_void,
        );
        fn glDrawArrays(mode: GLenum, first: GLint, count: GLsizei);
        fn glBindFramebuffer(target: GLenum, framebuffer: GLuint);
    }

    pub fn register() {
        nier_platform::gl::init_table(GlTable {
            profile: GlProfile::Gles2,
            viewport: glViewport,
            clear_color: glClearColor,
            clear: glClear,
            enable: glEnable,
            disable: glDisable,
            blend_func: glBlendFunc,
            scissor: glScissor,
            create_shader: glCreateShader,
            shader_source: glShaderSource,
            compile_shader: glCompileShader,
            get_shaderiv: glGetShaderiv,
            get_shader_info_log: glGetShaderInfoLog,
            create_program: glCreateProgram,
            attach_shader: glAttachShader,
            bind_attrib_location: glBindAttribLocation,
            link_program: glLinkProgram,
            get_programiv: glGetProgramiv,
            get_program_info_log: Some(glGetProgramInfoLog),
            use_program: glUseProgram,
            delete_shader: glDeleteShader,
            delete_program: glDeleteProgram,
            get_uniform_location: glGetUniformLocation,
            uniform1i: glUniform1i,
            uniform2f: glUniform2f,
            gen_textures: glGenTextures,
            delete_textures: glDeleteTextures,
            bind_texture: glBindTexture,
            tex_parameteri: glTexParameteri,
            tex_image_2d: glTexImage2D,
            tex_sub_image_2d: glTexSubImage2D,
            pixel_storei: glPixelStorei,
            active_texture: glActiveTexture,
            enable_vertex_attrib_array: glEnableVertexAttribArray,
            vertex_attrib_pointer: glVertexAttribPointer,
            draw_arrays: glDrawArrays,
            gen_vertex_arrays: None,
            delete_vertex_arrays: None,
            bind_vertex_array: None,
            gen_buffers: None,
            delete_buffers: None,
            bind_buffer: None,
            buffer_data: None,
            bind_framebuffer: Some(glBindFramebuffer),
        });
    }
}

pub fn init_gl() {
    #[cfg(target_os = "android")]
    ffi::register();
}
