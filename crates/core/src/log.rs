use std::fs;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, MoveFileExW, WriteFile, FILE_APPEND_DATA,
    FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, MOVEFILE_REPLACE_EXISTING,
    OPEN_ALWAYS,
};
use windows_sys::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows_sys::Win32::System::Environment::GetEnvironmentVariableW;
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

/// Rotate log once it exceeds 2 MiB (keeps at most `hexloom.log` + `hexloom.1.log` <= 4 MiB total).
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

struct LogPaths {
    current: PathBuf,
    backup: PathBuf,
    current_w: Vec<u16>,
}

static LOG_PATHS: OnceLock<LogPaths> = OnceLock::new();
static WRITE_COUNT: AtomicU64 = AtomicU64::new(0);

fn resolve_log_paths() -> &'static LogPaths {
    LOG_PATHS.get_or_init(|| {
        let mut dir = String::new();
        let mut buf = [0u16; 1024];
        let key: Vec<u16> = "LOCALAPPDATA\0".encode_utf16().collect();
        let len = unsafe { GetEnvironmentVariableW(key.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
            as usize;
        if len > 0 && len < buf.len() {
            dir = String::from_utf16_lossy(&buf[..len]);
            dir.push_str("\\HexLoom");
        } else {
            dir.push_str("C:\\Temp\\HexLoom");
        }

        let dir_w: Vec<u16> = dir.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            CreateDirectoryW(dir_w.as_ptr(), ptr::null());
        }

        let base = PathBuf::from(&dir);
        let current = base.join("hexloom.log");
        let backup = base.join("hexloom.1.log");
        let current_w: Vec<u16> = current
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        LogPaths {
            current,
            backup,
            current_w,
        }
    })
}

/// Rotate `hexloom.log` -> `hexloom.1.log` if size exceeds `MAX_LOG_BYTES`.
pub fn maybe_rotate() {
    let paths = resolve_log_paths();
    if let Ok(meta) = fs::metadata(&paths.current) {
        if meta.len() >= MAX_LOG_BYTES {
            let backup_w: Vec<u16> = paths
                .backup
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            unsafe {
                let _ = MoveFileExW(
                    paths.current_w.as_ptr(),
                    backup_w.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING,
                );
            }
        }
    }
}

fn is_hexloom_owned_dll(bytes: &[u8]) -> bool {
    const MARKER_V1: &[u8] = b"HEXLOOM_VERSION_PROXY_V1";
    const MARKER_LEGACY: &[u8] = b"HEXLOOM_REAL_PROCS";
    bytes.windows(MARKER_V1.len()).any(|w| w == MARKER_V1)
        || bytes.windows(MARKER_LEGACY.len()).any(|w| w == MARKER_LEGACY)
}

/// Best-effort sweep of unlocked HexLoom-owned `version.dll.old*` backups left by hot-swaps.
/// Never removes unrelated user backup files that lack a HexLoom marker.
pub fn cleanup_stale_dll_backups() {
    let mut buf = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 {
        return;
    }
    let exe = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    let Some(dir) = exe.parent() else {
        return;
    };
    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            if entry.file_name().to_string_lossy().starts_with("version.dll.old") {
                if let Ok(bytes) = fs::read(entry.path()) {
                    if is_hexloom_owned_dll(&bytes) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }
    }
}

pub fn write_line(level: &str, msg: &str) {
    // Periodic size check (startup + every 16 lines) to keep log size bounded near 2 MiB
    let n = WRITE_COUNT.fetch_add(1, Ordering::Relaxed);
    if n % 16 == 0 {
        maybe_rotate();
    }

    unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        let pid = GetCurrentProcessId();
        let line = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [pid={:<6}] [{}] {}\r\n",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds,
            pid, level, msg
        );

        let dbg_w: Vec<u16> = format!("[HexLoom] {line}\0").encode_utf16().collect();
        OutputDebugStringW(dbg_w.as_ptr());

        let paths = resolve_log_paths();
        let h = CreateFileW(
            paths.current_w.as_ptr(),
            FILE_APPEND_DATA,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        );
        if h != INVALID_HANDLE_VALUE && !h.is_null() {
            let mut written = 0u32;
            WriteFile(
                h,
                line.as_ptr(),
                line.len() as u32,
                &mut written,
                ptr::null_mut(),
            );
            CloseHandle(h);
        }
    }
}

#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => {
        $crate::log::write_line("INFO", &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => {
        $crate::log::write_line("WARN", &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_error {
    ($($arg:tt)*) => {
        $crate::log::write_line("ERROR", &format!($($arg)*))
    };
}
