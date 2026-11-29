#![deny(dead_code, unused_imports, unused_variables)]

pub mod env;
#[cfg(windows)]
pub mod gamepad;
#[cfg(windows)]
pub mod mpv;
#[cfg(windows)]
pub mod win32;
