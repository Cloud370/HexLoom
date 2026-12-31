use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

use windows_sys::Win32::System::Environment::GetEnvironmentVariableW;

#[derive(Debug)]
pub struct Config {
    pub data_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub file_dirs: RwLock<HashMap<String, PathBuf>>,
    pub cdp_port: u16,
    pub hotkeys: bool,
    pub auto_update_plugins: bool,
    pub auto_devtools: bool,
    pub optimized_client: bool,
    pub super_potato: bool,
    pub backdrop: String,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

fn default_data_dir() -> PathBuf {
    let mut buf = [0u16; 1024];
    let key: Vec<u16> = "LOCALAPPDATA\0".encode_utf16().collect();
    let len = unsafe { GetEnvironmentVariableW(key.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
        as usize;
    if len > 0 && len < buf.len() {
        PathBuf::from(String::from_utf16_lossy(&buf[..len])).join("HexLoom")
    } else {
        PathBuf::from("C:\\Temp\\HexLoom")
    }
}

const DEFAULT_CONF_TEMPLATE: &str = "\
# HexLoom Configuration (AI-Native CEF Runtime)
# Restart League Client UX after changing these options.

# Chrome DevTools Protocol port (127.0.0.1 only). Set to 0 to disable.
cdp_port = 9222

# Enable F12 / Ctrl+Shift+I (DevTools), Ctrl+Shift+R (Reload) and Alt+H (HexLoom panel).
hotkeys = true

# Automatically open DevTools window on client startup to capture early requests/logs.
auto_devtools = false

# Disable unneeded Chromium background throttling & telemetry for snappier LCU.
optimized_client = true

# Disable smooth scrolling and UI animations for ultra-low resource usage.
super_potato = false

# Windows backdrop material: none | mica | acrylic | tabbed (Windows 11 22H2+ for mica/tabbed).
backdrop = none

# Optional custom plugins folder (defaults to %LOCALAPPDATA%\\HexLoom\\plugins).
# plugins_dir = C:\\path\\to\\plugins
";

fn parse_value(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return &rest[..end];
        }
        return rest;
    }
    let cut = trimmed.find(['#', ';']).unwrap_or(trimmed.len());
    trimmed[..cut].trim()
}

fn parse_bool(val: &str, fallback: bool) -> bool {
    match val.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => fallback,
    }
}

impl Config {
    /// Load or initialize `%LOCALAPPDATA%\HexLoom\hexloom.conf`.
    /// Must ONLY be called outside DllMain (e.g. inside `cef_initialize` / `cef_execute_process`).
    pub fn get() -> &'static Self {
        CONFIG.get_or_init(|| {
            let data_dir = default_data_dir();
            let _ = fs::create_dir_all(&data_dir);

            let conf_path = data_dir.join("hexloom.conf");
            if !conf_path.exists() {
                let _ = fs::write(
                    &conf_path,
                    format!(
                        "{DEFAULT_CONF_TEMPLATE}\n{}",
                        hexloom_host::SUBSCRIPTION_EXAMPLES
                    ),
                );
            }

            let mut cdp_port: u16 = 9222;
            let mut hotkeys = true;
            let mut auto_update_plugins = false;
            let mut auto_devtools = false;
            let mut optimized_client = true;
            let mut super_potato = false;
            let mut backdrop = String::from("none");
            let mut file_dirs = HashMap::new();
            let mut plugins_dir = data_dir.join("plugins");

            if let Ok(content) = fs::read_to_string(&conf_path) {
                for raw_line in content.lines() {
                    let line = raw_line.trim();
                    if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                        continue;
                    }
                    if let Some((k, v)) = line.split_once('=') {
                        let key = k.trim().to_ascii_lowercase();
                        let val = parse_value(v);
                        match key.as_str() {
                            "cdp_port" => {
                                if let Ok(p) = val.parse::<u16>() {
                                    cdp_port = p;
                                }
                            }
                            "hotkeys" => hotkeys = parse_bool(val, hotkeys),
                            "auto_update_plugins" => auto_update_plugins = !val.is_empty(),
                            "auto_devtools" => auto_devtools = parse_bool(val, auto_devtools),
                            "optimized_client" => {
                                optimized_client = parse_bool(val, optimized_client)
                            }
                            "super_potato" => super_potato = parse_bool(val, super_potato),
                            "backdrop" if !val.is_empty() => {
                                backdrop = val.to_ascii_lowercase();
                            }
                            key if key.starts_with("files_dir.") => {
                                let path = PathBuf::from(val);
                                if path.is_absolute() && !val.starts_with(['\\', '/']) {
                                    file_dirs.insert(key["files_dir.".len()..].into(), path);
                                }
                            }
                            "plugins_dir" if !val.is_empty() => {
                                plugins_dir = PathBuf::from(val);
                            }
                            _ => {}
                        }
                    }
                }
            }

            let _ = fs::create_dir_all(&plugins_dir);

            Config {
                data_dir,
                plugins_dir,
                file_dirs: RwLock::new(file_dirs),
                cdp_port,
                hotkeys,
                auto_update_plugins,
                auto_devtools,
                optimized_client,
                super_potato,
                backdrop,
            }
        })
    }
}

/// Redact `https://riot:<token>@127.0.0.1:...` credentials before writing URLs to logs.
pub fn redact_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://riot:") {
        if let Some(at) = rest.find('@') {
            return format!("https://riot:***@{}", &rest[at + 1..]);
        }
    }
    url.to_string()
}
