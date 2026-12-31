pub mod assets;
pub mod browser;
pub mod config;
pub mod devtools;
mod files;
pub mod log;
pub mod renderer;
pub mod window;

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

use hexloom_cef_sys::{LibCefApi, CEF_VERSION_MAJOR};
use windows_sys::Win32::System::Environment::GetCommandLineW;
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;

pub const VERSION: &str = env!("HEXLOOM_EFFECTIVE_VERSION");

#[used]
static HEXLOOM_CORE_VERSION_MARKER: &[u8] =
    concat!("HEXLOOM_VER=", env!("HEXLOOM_EFFECTIVE_VERSION"), "\0").as_bytes();

static SAFE_MODE: AtomicBool = AtomicBool::new(false);

pub fn is_safe_mode() -> bool {
    SAFE_MODE.load(Ordering::Acquire)
}

pub fn set_safe_mode(val: bool) {
    SAFE_MODE.store(val, Ordering::Release);
}

fn wide_ends_with_ascii_ignore_case(haystack: &[u16], suffix: &[u8]) -> bool {
    if haystack.len() < suffix.len() {
        return false;
    }
    let start = haystack.len() - suffix.len();
    for (i, &b) in suffix.iter().enumerate() {
        let ch = haystack[start + i];
        if ch > 0x7f || (ch as u8).to_ascii_lowercase() != b {
            return false;
        }
    }
    true
}

unsafe fn cmdline_contains_ascii(needle: &[u8]) -> bool {
    let ptr = GetCommandLineW();
    if ptr.is_null() {
        return false;
    }
    let mut len = 0usize;
    while len < 16384 && *ptr.add(len) != 0 {
        len += 1;
    }
    if len < needle.len() {
        return false;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    for start in 0..=(len - needle.len()) {
        let mut matched = true;
        for (i, &b) in needle.iter().enumerate() {
            let ch = slice[start + i];
            if ch > 0x7f || (ch as u8).to_ascii_lowercase() != b {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

/// Entry point invoked by any shell crate (`entry-version`, future `entry-dwrite`, `entry-ifeo`).
///
/// Strictly adheres to Windows Loader Lock rules:
/// - Zero file I/O, zero dialogs, zero LoadLibrary calls inside DllMain.
/// - Only installs minimal Trampoline hooks on already-mapped `libcef.dll` exports.
pub unsafe fn on_process_attach(_self_module: *mut c_void) {
    let mut buf = [0u16; 1024];
    let len = GetModuleFileNameW(ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) as usize;
    if len == 0 {
        return;
    }
    let exe = &buf[..len];

    let is_browser = wide_ends_with_ascii_ignore_case(exe, b"\\leagueclientux.exe");
    let is_renderer = !is_browser
        && wide_ends_with_ascii_ignore_case(exe, b"\\leagueclientuxrender.exe")
        && cmdline_contains_ascii(b"--type=renderer");

    if !is_browser && !is_renderer {
        return;
    }

    let Some(api) = LibCefApi::get() else {
        return;
    };
    if api.major_version() != CEF_VERSION_MAJOR as i32 {
        return;
    }

    if is_browser {
        let _ = browser::install_hooks(api);
    } else if is_renderer {
        let _ = renderer::install_hooks(api);
    }
}
