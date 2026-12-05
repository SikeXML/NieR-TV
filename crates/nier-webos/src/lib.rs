#![deny(dead_code, unused_imports, unused_variables)]
//! Nier TV for LG webOS, built as `libnier_webos.so`. The TV starts the launcher
//! (crates/nier-webos-launcher, the IPK's `nier-tv`), which loads this library into its
//! own process and calls [`nier_tv_main`].

pub mod gl;
pub mod keys;
pub mod platform;
mod run;
pub mod sdl;
pub mod video;

/// Entry point the launcher looks up with `dlsym`. Returns the process exit code.
#[unsafe(no_mangle)]
pub extern "C" fn nier_tv_main() -> std::ffi::c_int {
    run::run()
}

/// ARM EABI "read thread pointer" helper, defined in the library itself.
///
/// Some toolchains (Zig 0.14) leave calls to `__aeabi_read_tp` for glibc to supply, but the
/// glibc on LG TVs does not export it: the TV's loader then refused to start the app before
/// `main` (releases 0.2.0–0.2.2, GitHub issues #1 and #2). Defining it here makes every such
/// call bind inside the library, whatever toolchain built it. Same instruction glibc uses.
#[cfg(target_arch = "arm")]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn __aeabi_read_tp() -> *mut core::ffi::c_void {
    core::arch::naked_asm!("mrc p15, 0, r0, c13, c0, 3", "bx lr")
}
