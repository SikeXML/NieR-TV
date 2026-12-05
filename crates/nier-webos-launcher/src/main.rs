#![deny(dead_code, unused_imports, unused_variables)]
//! Starts Nier TV on webOS: the IPK's `nier-tv`, its appinfo "main".
//!
//! The TV issues the app's permissions (its luna role, which video playback needs) to this
//! program, so the app has to run in this process. This program needs nothing but glibc, so
//! the TV can always start it. It then loads the app itself, `libnier_webos.so`, which needs
//! SDL2 and GLESv2. When the TV can't load that (for example an old webOS without SDL2), the
//! app could not write any log of its own: this writes the reason to `startup.log`, uploads it
//! the way Settings → Share Logs does and shows the link on the TV, so it can be reported.

use std::fs;
use std::path::{Path, PathBuf};

const APP_ID: &str = "tv.niertv.app";
const APP_LIB: &str = "libnier_webos.so";
const STARTUP_LOG: &str = "startup.log";

/// Same as in libnier_webos.so (see `nier_webos::__aeabi_read_tp`): glibc on LG TVs does not
/// export it, so any toolchain-generated call must bind inside this binary.
#[cfg(target_arch = "arm")]
#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn __aeabi_read_tp() -> *mut core::ffi::c_void {
    core::arch::naked_asm!("mrc p15, 0, r0, c13, c0, 3", "bx lr")
}

fn main() {
    let app_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    match load_app(&app_dir.join(APP_LIB)) {
        Ok(app_main) => {
            // It starts: a report from an earlier version that couldn't is out of date.
            for dir in data_dirs(&app_dir) {
                let _ = fs::remove_file(dir.join(STARTUP_LOG));
            }
            std::process::exit(app_main());
        }
        Err(err) => {
            report_failure(&app_dir, &err);
            std::process::exit(1);
        }
    }
}

type AppMain = extern "C" fn() -> std::ffi::c_int;

/// Loads the app library with every symbol resolved now (as the TV's loader does for a
/// program), so a missing library or function shows up here with the loader's own message.
#[cfg(unix)]
fn load_app(lib: &Path) -> Result<AppMain, String> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;

    fn dl_error() -> String {
        let e = unsafe { libc::dlerror() };
        if e.is_null() {
            "unknown loader error".to_string()
        } else {
            unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned()
        }
    }

    let path = CString::new(lib.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    unsafe {
        let handle = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if handle.is_null() {
            return Err(dl_error());
        }
        let sym = libc::dlsym(handle, c"nier_tv_main".as_ptr());
        if sym.is_null() {
            return Err(dl_error());
        }
        Ok(std::mem::transmute::<*mut libc::c_void, AppMain>(sym))
    }
}

#[cfg(not(unix))]
fn load_app(_lib: &Path) -> Result<AppMain, String> {
    Err("the webOS launcher only runs on webOS".to_string())
}

/// Where the app keeps its data, in the app's order (nier-webos/src/platform.rs).
fn data_dirs(app_dir: &Path) -> Vec<PathBuf> {
    vec![
        PathBuf::from(format!("/media/developer/apps/usr/palm/data/{APP_ID}")),
        PathBuf::from(format!("/media/developer/.{APP_ID}")),
        PathBuf::from(format!("/media/internal/.{APP_ID}")),
        app_dir.join("data"),
        PathBuf::from(format!("/tmp/{APP_ID}")),
    ]
}

fn write_startup_log(app_dir: &Path, text: &str) -> Option<PathBuf> {
    data_dirs(app_dir).into_iter().find_map(|dir| {
        let _ = fs::create_dir_all(&dir);
        let path = dir.join(STARTUP_LOG);
        fs::write(&path, text).ok().map(|_| path)
    })
}

fn report_failure(app_dir: &Path, err: &str) {
    let mut text = failure_report(app_dir, err);
    eprint!("{text}");
    let log_path = write_startup_log(app_dir, &text);
    let where_saved = log_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "nowhere (no writable folder)".to_string());
    eprintln!("saved to: {where_saved}");

    if std::env::var_os("NIERTV_NO_UPLOAD").is_some() {
        show_on_tv(&format!("Nier TV can't start on this TV. Details: {where_saved}"), true);
        return;
    }
    show_on_tv("Nier TV can't start on this TV. Making a report link…", false);
    match nier_core::log::upload_log_text(&text) {
        Ok(link) => {
            text.push_str(&format!("report link: {link}\n"));
            if let Some(p) = &log_path {
                let _ = fs::write(p, &text);
            }
            eprintln!("report link: {link}");
            show_on_tv(&format!(
                "Nier TV can't start on this TV. To report it, send this link: {link}"
            ), true);
        }
        Err(e) => {
            eprintln!("report upload failed: {e}");
            show_on_tv(&format!(
                "Nier TV can't start on this TV, and the report couldn't be uploaded. Details: {where_saved}"
            ), true);
        }
    }
}

/// What the TV refused, and the facts needed to tell why. Nothing personal.
fn failure_report(app_dir: &Path, err: &str) -> String {
    let mut libs: Vec<String> = ["/usr/lib", "/lib"]
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("libSDL2") || n.starts_with("libGLESv2") || n.starts_with("libc-"))
        .collect();
    libs.sort();
    libs.dedup();
    format!(
        "Nier TV {} can't start: the TV could not load the app\n\
         loader: {err}\n\
         webOS: {}\n\
         system: {}\n\
         libraries: {}\n\
         app folder: {}\n",
        env!("CARGO_PKG_VERSION"),
        webos_release(),
        system_name(),
        if libs.is_empty() { "none of SDL2/GLESv2 found".to_string() } else { libs.join(" ") },
        app_dir.display(),
    )
}

fn webos_release() -> String {
    let raw = fs::read_to_string("/var/run/nyx/os_info.json").unwrap_or_default();
    let field = |key: &str| {
        raw.find(&format!("\"{key}\""))
            .and_then(|pos| raw[pos + key.len() + 2..].split('"').nth(1))
            .unwrap_or("?")
            .to_string()
    };
    format!(
        "{} (build {}, {})",
        field("webos_release"),
        field("webos_build_id"),
        field("webos_manufacturing_version")
    )
}

#[cfg(unix)]
fn system_name() -> String {
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut u) } != 0 {
        return "?".to_string();
    }
    let s = |f: &[libc::c_char]| unsafe { std::ffi::CStr::from_ptr(f.as_ptr()) }.to_string_lossy().into_owned();
    format!("{} {} {}", s(&u.sysname), s(&u.release), s(&u.machine))
}

#[cfg(not(unix))]
fn system_name() -> String {
    std::env::consts::OS.to_string()
}

/// A message on the TV screen, through the system's luna-send tool. `stays`: an alert that
/// stays until OK is pressed (time to note a link), else a toast that goes by itself.
/// Best effort: a TV that refuses alerts gets a toast, and nothing is left to try after that.
fn show_on_tv(message: &str, stays: bool) {
    let msg = json_string(message);
    let alert = format!(
        "{{\"sourceId\":\"{APP_ID}\",\"message\":{msg},\"buttons\":[{{\"label\":\"OK\"}}]}}"
    );
    let toast = format!("{{\"sourceId\":\"{APP_ID}\",\"message\":{msg}}}");
    let mut tries = Vec::new();
    if stays {
        tries.push(("luna://com.webos.notification/createAlert", alert.as_str()));
    }
    tries.push(("luna://com.webos.notification/createToast", toast.as_str()));
    for (uri, payload) in tries {
        for tool in ["luna-send-pub", "luna-send"] {
            let ok = std::process::Command::new(tool)
                .args(["-n", "1", uri, payload])
                .stderr(std::process::Stdio::null())
                .output()
                .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("\"returnValue\":true"))
                .unwrap_or(false);
            if ok {
                return;
            }
        }
    }
}

fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_string_escapes_quotes_and_control_chars() {
        assert_eq!(json_string("a \"b\" \\ c\n"), "\"a \\\"b\\\" \\\\ c\\u000a\"");
    }

    #[test]
    fn missing_library_is_reported_with_the_loader_message() {
        let dir = std::env::temp_dir().join(format!("niertv-launcher-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let Err(err) = load_app(&dir.join(APP_LIB)) else {
            panic!("loaded a library that isn't there");
        };
        assert!(!err.is_empty());
        let report = failure_report(&dir, &err);
        assert!(report.contains(&err));
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
        let _ = fs::remove_dir_all(&dir);
    }
}
