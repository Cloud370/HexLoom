//! Pure, dependency-light Windows host library for **HexLoom**.
//!
//! External Rust tools (launchers, companion apps, tray utilities, or custom installers)
//! can depend on `hexloom-host` directly without needing `libclang`, CEF headers, or a
//! prebuilt `dist/version.dll`.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, GlobalFree, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    SECURITY_FLAG_IGNORE_CERT_CN_INVALID, SECURITY_FLAG_IGNORE_UNKNOWN_CA,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_SECURITY_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetLogicalDrives, MoveFileExW, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Environment::GetEnvironmentVariableW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, SW_SHOWNORMAL,
};

#[cfg(feature = "import")]
pub mod import;
pub mod plugins;
#[cfg(feature = "registry")]
pub mod registry;

pub const SUBSCRIPTION_EXAMPLES: &str = "\
# Optional plugin sources and downloads (docs/registry.md)
# source.demo = github:Cloud370/HexLoom-Plugin-Template
# github_proxy = https://proxy.example.org/
# proxy = http://127.0.0.1:7890
# auto_update_plugins = official
";

const DRIVE_FIXED: u32 = 3;

/// Display a folder chooser on a COM STA thread.
///
/// # Safety
/// The caller must provide a valid owner HWND or null, and initialize COM.
pub unsafe fn browse_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
        BROWSEINFOW,
    };
    let title: Vec<_> = title.encode_utf16().chain([0]).collect();
    let mut bi: BROWSEINFOW = std::mem::zeroed();
    bi.hwndOwner = owner;
    bi.lpszTitle = title.as_ptr();
    bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    let pidl = SHBrowseForFolderW(&mut bi);
    if pidl.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr());
    CoTaskMemFree(pidl as *const std::ffi::c_void);
    if ok != 0 {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
    } else {
        None
    }
}

/// Unique marker embedded inside `hexloom-entry-version` (never exported as a PE symbol).
pub const HEXLOOM_DLL_MARKER: &[u8] = b"HEXLOOM_VERSION_PROXY_V1";

/// Upstream GitHub repository URL.
pub const GITHUB_REPO_URL: &str = "https://github.com/Cloud370/HexLoom";

/// Bundled English AI Skill assets (~16 KB total) tracked directly in the repository.
pub const EMBEDDED_SKILL_MD: &str = include_str!("../../../skills/hexloom/SKILL.md");
pub const EMBEDDED_LCU_MAP_MD: &str = include_str!("../../../skills/hexloom/references/LCU_MAP.md");
pub const EMBEDDED_CDP_PY: &str = include_str!("../../../skills/hexloom/scripts/cdp.py");
pub const EMBEDDED_DUMP_HELP_PY: &str =
    include_str!("../../../skills/hexloom/scripts/dump_lcu_help.py");
pub const THIRD_PARTY_NOTICES: &str = include_str!("../../../THIRD_PARTY_NOTICES.md");

fn build_plugins_agents_md(skill_dir: &Path, plugins_dir: &Path) -> String {
    let same_parent = plugins_dir.parent().is_some()
        && skill_dir
            .parent()
            .and_then(|p| p.parent())
            .is_some_and(|root| Some(root) == plugins_dir.parent());
    let (skill_md, lcu_map, cdp_py, dump_py) = if same_parent {
        (
            "../skills/hexloom/SKILL.md".to_string(),
            "../skills/hexloom/references/LCU_MAP.md".to_string(),
            "../skills/hexloom/scripts/cdp.py".to_string(),
            "../skills/hexloom/scripts/dump_lcu_help.py".to_string(),
        )
    } else {
        (
            skill_dir.join("SKILL.md").to_string_lossy().into_owned(),
            skill_dir
                .join("references")
                .join("LCU_MAP.md")
                .to_string_lossy()
                .into_owned(),
            skill_dir
                .join("scripts")
                .join("cdp.py")
                .to_string_lossy()
                .into_owned(),
            skill_dir
                .join("scripts")
                .join("dump_lcu_help.py")
                .to_string_lossy()
                .into_owned(),
        )
    };
    format!(
        "# HexLoom Plugins Workspace\n\n\
         This folder holds live CSS themes and ES Module JavaScript plugins for League of Legends Client.\n\n\
         Before writing or editing plugins here, read the bundled HexLoom Agent Skill at:\n\
         - `{skill_md}`\n\
         - `{lcu_map}`\n\
         - Live CDP & LCU API spec scripts: `{cdp_py}` and `{dump_py}`\n\n\
         Quick rules:\n\
         - You can query live LCU REST routes and request/response schemas directly from the running client via `dump_lcu_help.py --search` / `--describe`.\n\
         - CSS files (`*.css`, `*/theme.css`, `*/style.css`, `*/index.css`) hot-reload automatically (~1s polling while lobby is visible).\n\
         - Use one folder per plugin. Optional `preload.js` runs early. `index.js` waits for its preload and DOM readiness. Use `{{ id, lcu, hook, files }}` from the default initializer. Reload JS with `cdp.py reload` or `Ctrl+Shift+R`.\n\
         - Temporarily disable a plugin by adding a leading dot to its top-level folder or file (e.g. `quick-start/` to `.quick-start/`). Remove the dot to restore it. The `_` prefix also works. For JS, reload the page after either change.\n"
    )
}

/// Return true only if `path` resides on a local fixed disk (`DRIVE_FIXED`),
/// avoiding SMB/NAS network drives that can stall Windows file I/O.
pub fn is_local_fixed_drive_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let root: [u16; 4] = [
            bytes[0].to_ascii_uppercase() as u16,
            b':' as u16,
            b'\\' as u16,
            0,
        ];
        unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED }
    } else {
        false
    }
}

#[derive(Clone, Debug)]
pub struct UserConfig {
    pub cdp_port: u16,
    /// Remember last non-zero CDP port when toggling CDP off/on.
    pub last_cdp_port: u16,
    pub hotkeys: bool,
    pub auto_devtools: bool,
    pub optimized_client: bool,
    pub super_potato: bool,
    pub backdrop: String,
    pub plugins_dir: Option<String>,
    pub last_league_dir: Option<String>,
    pub lang_zh: bool,
}

impl Default for UserConfig {
    fn default() -> Self {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        // Primary language ID 0x04 = Chinese (Simplified / Traditional)
        let is_zh = (lang_id & 0x03ff) == 0x04;
        Self {
            cdp_port: 9222,
            last_cdp_port: 9222,
            hotkeys: true,
            auto_devtools: false,
            optimized_client: true,
            super_potato: false,
            backdrop: "none".into(),
            plugins_dir: None,
            last_league_dir: None,
            lang_zh: is_zh,
        }
    }
}

/// Resolve `%LOCALAPPDATA%\HexLoom`.
pub fn data_dir() -> PathBuf {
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

pub(crate) fn parse_value(raw: &str) -> &str {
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

fn parse_bool(v: &str, def: bool) -> bool {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => def,
    }
}

pub fn load_config() -> UserConfig {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    let conf_path = dir.join("hexloom.conf");
    let mut cfg = UserConfig::default();

    match fs::read_to_string(&conf_path) {
        Ok(text) => {
            for raw in text.lines() {
                let line = raw.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = parse_value(v);
                    match key.as_str() {
                        "cdp_port" => {
                            if let Ok(p) = val.parse::<u16>() {
                                cfg.cdp_port = p;
                                if p > 0 {
                                    cfg.last_cdp_port = p;
                                }
                            }
                        }
                        "last_cdp_port" => {
                            if let Ok(p) = val.parse::<u16>() {
                                if p >= 1024 {
                                    cfg.last_cdp_port = p;
                                }
                            }
                        }
                        "hotkeys" => cfg.hotkeys = parse_bool(val, cfg.hotkeys),
                        "auto_devtools" => {
                            cfg.auto_devtools = parse_bool(val, cfg.auto_devtools)
                        }
                        "optimized_client" => {
                            cfg.optimized_client = parse_bool(val, cfg.optimized_client)
                        }
                        "super_potato" => cfg.super_potato = parse_bool(val, cfg.super_potato),
                        "backdrop" if !val.is_empty() => cfg.backdrop = val.to_ascii_lowercase(),
                        "plugins_dir" if !val.is_empty() => cfg.plugins_dir = Some(val.into()),
                        "league_dir" if !val.is_empty() => cfg.last_league_dir = Some(val.into()),
                        "ui_lang" => cfg.lang_zh = val.eq_ignore_ascii_case("zh"),
                        _ => {}
                    }
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let _ = save_all_config(&cfg);
        }
        Err(_) => {
            // Do NOT overwrite an unreadable existing config file with defaults.
        }
    }

    let plugins = cfg
        .plugins_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("plugins"));
    let _ = fs::create_dir_all(&plugins);

    cfg
}

fn atomic_replace_file(src: &Path, dst: &Path) -> Result<(), String> {
    let src_w: Vec<u16> = src
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = dst
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

fn unique_stamp() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    // Parallel workers can observe the same Windows clock tick.
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{pid}.{nanos}.{sequence}")
}

pub(crate) fn format_config_value(key: &str, val: &str) -> String {
    if matches!(key, "league_dir" | "plugins_dir") || key.starts_with("files_dir.") {
        let sanitized = val.replace('"', "");
        format!("\"{sanitized}\"")
    } else {
        val.to_string()
    }
}

/// Lossless, atomic update of specific keys in `hexloom.conf` — preserves comments, unknown keys,
/// and any manually edited keys outside `updates`.
fn save_config_keys(updates: &[(&str, String)]) -> Result<(), String> {
    let dir = data_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create HexLoom data dir: {e}"))?;
    let conf_path = dir.join("hexloom.conf");

    let existing = match fs::read_to_string(&conf_path) {
        Ok(s) => s,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            format!("# HexLoom Configuration (AI-Native CEF Runtime)\n# Restart League Client UX after changing runtime options.\n\n{SUBSCRIPTION_EXAMPLES}\n")
        }
        Err(e) => return Err(format!("Cannot read existing hexloom.conf: {e}")),
    };

    let mut seen = vec![false; updates.len()];
    let mut out_lines: Vec<String> = Vec::new();

    for raw in existing.lines() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') && !trimmed.starts_with(';') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                if let Some(idx) = updates.iter().position(|(uk, _)| *uk == key) {
                    if !seen[idx] {
                        let formatted = format_config_value(updates[idx].0, &updates[idx].1);
                        out_lines.push(format!("{} = {}", updates[idx].0, formatted));
                        seen[idx] = true;
                    }
                    continue;
                }
            }
        }
        out_lines.push(raw.to_string());
    }

    for (idx, (k, v)) in updates.iter().enumerate() {
        if !seen[idx] {
            let formatted = format_config_value(k, v);
            out_lines.push(format!("{k} = {formatted}"));
        }
    }

    let content = out_lines.join("\r\n") + "\r\n";
    let tmp = dir.join(format!("hexloom.conf.{}.tmp", unique_stamp()));
    fs::write(&tmp, content.as_bytes()).map_err(|e| format!("Failed writing temp config: {e}"))?;
    if let Err(e) = atomic_replace_file(&tmp, &conf_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed committing hexloom.conf: {e}"));
    }
    Ok(())
}

/// Persist a single changed config key atomically without touching any other setting on disk.
pub fn save_config_key(key: &str, val: impl Into<String>) -> Result<(), String> {
    save_config_keys(&[(key, val.into())])
}

/// Write initial full default config.
pub fn save_all_config(cfg: &UserConfig) -> Result<(), String> {
    let mut updates: Vec<(&str, String)> = vec![
        ("cdp_port", cfg.cdp_port.to_string()),
        ("hotkeys", cfg.hotkeys.to_string()),
        ("auto_devtools", cfg.auto_devtools.to_string()),
        ("optimized_client", cfg.optimized_client.to_string()),
        ("super_potato", cfg.super_potato.to_string()),
        ("backdrop", cfg.backdrop.clone()),
        ("ui_lang", if cfg.lang_zh { "zh" } else { "en" }.into()),
    ];
    if let Some(ref p) = cfg.plugins_dir {
        updates.push(("plugins_dir", p.clone()));
    }
    if let Some(ref d) = cfg.last_league_dir {
        updates.push(("league_dir", d.clone()));
    }
    save_config_keys(&updates)
}

/// Resolve `(plugins_dir, conf_path, log_path, skill_dir)` purely read-only without touching disk.
pub fn resolve_data_paths(cfg: &UserConfig) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let dir = data_dir();
    let plugins = cfg
        .plugins_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("plugins"));
    (
        plugins,
        dir.join("hexloom.conf"),
        dir.join("hexloom.log"),
        dir.join("skills").join("hexloom"),
    )
}

/// Ensure `%LOCALAPPDATA%\HexLoom\{plugins,skills\hexloom}` exists and sync bundled Skill files.
/// Returns `(plugins_dir, conf_path, log_path, skill_dir)`.
pub fn ensure_data_layout() -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), String> {
    let cfg = load_config();
    let (plugins, conf, log, skill_dir) = resolve_data_paths(&cfg);
    fs::create_dir_all(&plugins)
        .map_err(|e| format!("Failed creating plugins directory {}: {e}", plugins.display()))?;
    sync_embedded_skill(&skill_dir, &plugins)?;
    Ok((plugins, conf, log, skill_dir))
}

/// Extract bundled Agent Skill & CDP scripts into `skill_dir` (standard `agentskills.io` layout).
pub fn sync_embedded_skill(skill_dir: &Path, plugins_dir: &Path) -> Result<(), String> {
    let scripts_dir = skill_dir.join("scripts");
    let refs_dir = skill_dir.join("references");
    fs::create_dir_all(&scripts_dir)
        .map_err(|e| format!("Failed creating skill scripts dir: {e}"))?;
    fs::create_dir_all(&refs_dir)
        .map_err(|e| format!("Failed creating skill references dir: {e}"))?;
    fs::write(skill_dir.join("SKILL.md"), EMBEDDED_SKILL_MD)
        .map_err(|e| format!("Failed writing SKILL.md: {e}"))?;
    fs::write(refs_dir.join("LCU_MAP.md"), EMBEDDED_LCU_MAP_MD)
        .map_err(|e| format!("Failed writing references/LCU_MAP.md: {e}"))?;
    fs::write(scripts_dir.join("cdp.py"), EMBEDDED_CDP_PY)
        .map_err(|e| format!("Failed writing cdp.py: {e}"))?;
    fs::write(scripts_dir.join("dump_lcu_help.py"), EMBEDDED_DUMP_HELP_PY)
        .map_err(|e| format!("Failed writing dump_lcu_help.py: {e}"))?;

    // Only seed plugins/AGENTS.md if not already present (never overwrite user edits)
    let agents_md = plugins_dir.join("AGENTS.md");
    if !agents_md.exists() {
        let content = build_plugins_agents_md(skill_dir, plugins_dir);
        fs::write(&agents_md, content)
            .map_err(|e| format!("Failed writing AGENTS.md: {e}"))?;
    }
    Ok(())
}

/// Build an onboarding prompt for AI coding agents, reloading the latest `cdp_port` from disk.
pub fn build_ai_prompt(cfg: &UserConfig) -> Result<String, String> {
    let (plugins, _, _, _) = ensure_data_layout()?;
    let port = load_config().cdp_port;
    Ok(format_ai_prompt(&data_dir(), &plugins, port, cfg.lang_zh))
}

fn format_ai_prompt(root: &Path, plugins: &Path, port: u16, zh: bool) -> String {
    let plugins = match plugins.strip_prefix(root) {
        Ok(path) if path.as_os_str().is_empty() => Path::new("."),
        Ok(path) => path,
        Err(_) => plugins,
    };
    let cdp = match port {
        0 if zh => "已关闭".into(),
        0 => "disabled".into(),
        _ => format!("http://127.0.0.1:{port}/json"),
    };
    let (root, plugins) = (root.display(), plugins.display());
    if zh {
        format!(
            "请用 HexLoom 定制英雄联盟客户端。\n\
             根目录：{root}\n\
             先读 skills\\hexloom 下的 SKILL.md 和 references\\LCU_MAP.md。\n\
             插件目录：{plugins}\n\
             CDP：{cdp}\n\n\
             需求："
        )
    } else {
        format!(
            "Customize the League of Legends client with HexLoom.\n\
             Root: {root}\n\
             First read SKILL.md and references\\LCU_MAP.md in skills\\hexloom.\n\
             Plugins: {plugins}\n\
             CDP: {cdp}\n\n\
             Request: "
        )
    }
}

pub fn copy_text_to_clipboard(owner: HWND, text: &str) -> Result<(), String> {
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        // Win32 EmptyClipboard requires a non-null clipboard owner HWND; create a temporary
        // message-only window when invoked from headless CLI.
        let mut temp_hwnd: HWND = ptr::null_mut();
        let effective_owner = if owner.is_null() {
            let cls: Vec<u16> = "STATIC\0".encode_utf16().collect();
            temp_hwnd = CreateWindowExW(
                0,
                cls.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            );
            if temp_hwnd.is_null() {
                return Err("Failed to create clipboard owner window".into());
            }
            temp_hwnd
        } else {
            owner
        };

        let result = (|| -> Result<(), String> {
            if OpenClipboard(effective_owner) == 0 {
                return Err("Failed to open Windows clipboard".into());
            }
            if EmptyClipboard() == 0 {
                CloseClipboard();
                return Err("EmptyClipboard failed".into());
            }
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
            if hmem.is_null() {
                CloseClipboard();
                return Err("GlobalAlloc failed".into());
            }
            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return Err("GlobalLock failed".into());
            }
            ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            GlobalUnlock(hmem);
            if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return Err("SetClipboardData failed".into());
            }
            CloseClipboard();
            Ok(())
        })();

        if !temp_hwnd.is_null() {
            DestroyWindow(temp_hwnd);
        }
        result
    }
}

pub fn is_valid_league_dir(dir: &Path) -> bool {
    dir.join("LeagueClientUx.exe").is_file() && dir.join("libcef.dll").is_file()
}

/// Accept a client, its installation root, or the game's executable directory.
pub fn resolve_league_dir(dir: &Path) -> Option<PathBuf> {
    if is_valid_league_dir(dir) {
        return Some(dir.to_path_buf());
    }
    let client = dir.join("LeagueClient");
    if is_valid_league_dir(&client) {
        return Some(client);
    }
    if !dir.file_name()?.eq_ignore_ascii_case("Game") {
        return None;
    }
    let root = dir.parent()?;
    let sibling = root.join("LeagueClient");
    if is_valid_league_dir(&sibling) {
        return Some(sibling);
    }
    is_valid_league_dir(root).then(|| root.to_path_buf())
}

/// Each live lobby counts once, even during a UX restart. A launcher alone
/// is not a running lobby and must not override a complete installation.
pub fn running_league_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return dirs;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry);
        while more != 0 {
            let name = entry
                .szExeFile
                .split(|&c| c == 0)
                .next()
                .unwrap_or_default();
            if String::from_utf16_lossy(name).eq_ignore_ascii_case("LeagueClientUx.exe") {
                let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !proc.is_null() {
                    let mut buf = [0u16; 1024];
                    let mut len = buf.len() as u32;
                    let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
                    CloseHandle(proc);
                    if ok != 0 {
                        let mut dir = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
                        if dir.pop()
                            && !dirs
                                .iter()
                                .any(|d| d.as_os_str().eq_ignore_ascii_case(&dir))
                            && is_valid_league_dir(&dir)
                        {
                            dirs.push(dir);
                        }
                    }
                }
            }
            more = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    dirs
}

pub fn find_running_league_dir() -> Option<PathBuf> {
    let mut dirs = running_league_dirs();
    if dirs.len() == 1 {
        dirs.pop()
    } else {
        None
    }
}

#[derive(Clone, Debug)]
pub struct DetectedClient {
    pub path: PathBuf,
    pub source_en: &'static str,
    pub source_zh: &'static str,
    pub running: bool,
}

fn running_client(path: PathBuf) -> DetectedClient {
    DetectedClient {
        path,
        source_en: "Running Process",
        source_zh: "运行中进程",
        running: true,
    }
}

fn tencent_install_path() -> Option<PathBuf> {
    use windows_sys::core::w;
    let mut buf = [0u16; 1024];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Tencent\LOL"),
            w!("InstallPath"),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if err != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0)?;
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Disk,
    Registered,
    Saved,
}

// A complete game beats a stale client folder, even one remembered in hexloom.conf.
type Rank = (bool, Origin);

fn rank(path: &Path, origin: Origin) -> Rank {
    let game = r"Game\League of Legends.exe";
    let complete = path.join("LeagueClient.exe").is_file()
        && (path.join(game).is_file()
            || (path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("LeagueClient"))
                && path.parent().is_some_and(|root| root.join(game).is_file())));
    (complete, origin)
}

fn offline_clients() -> Vec<(Rank, DetectedClient)> {
    let mut found: Vec<(Rank, DetectedClient)> = Vec::new();
    // Probe in descending source order so duplicate paths retain the best evidence.
    let mut add = |path: PathBuf, origin, source_en, source_zh| {
        if !is_valid_league_dir(&path)
            || found
                .iter()
                .any(|(_, c)| c.path.as_os_str().eq_ignore_ascii_case(&path))
        {
            return;
        }
        found.push((
            rank(&path, origin),
            DetectedClient {
                path,
                source_en,
                source_zh,
                running: false,
            },
        ));
    };

    if let Some(path) = load_config().last_league_dir.map(PathBuf::from) {
        if path.is_absolute() && is_local_fixed_drive_path(&path) {
            add(path, Origin::Saved, "Saved Path", "上次记录");
        }
    }

    let mut registered = |root: PathBuf, en, zh| {
        if root.is_absolute() && is_local_fixed_drive_path(&root) {
            if let Some(path) = resolve_league_dir(&root) {
                add(path, Origin::Registered, en, zh);
            }
        }
    };
    if let Some(root) = tencent_install_path() {
        registered(root, "Tencent Registry", "腾讯安装记录");
    }
    let meta = PathBuf::from(
        r"C:\ProgramData\Riot Games\Metadata\league_of_legends.live\league_of_legends.live.product_settings.yaml",
    );
    if let Ok(txt) = fs::read_to_string(&meta) {
        for line in txt.lines() {
            if let Some(rest) = line.trim().strip_prefix("product_install_full_path:") {
                let p = PathBuf::from(rest.trim().trim_matches('"').trim_matches('\''));
                registered(p, "Riot Metadata", "Riot 安装记录");
            }
        }
    }

    // Probe only known paths on fixed disks.
    let subpaths = [
        r"WeGameApps\英雄联盟\LeagueClient",
        r"腾讯游戏\英雄联盟\LeagueClient",
        r"Games\英雄联盟\LeagueClient",
        r"Riot Games\League of Legends",
        r"Program Files\Riot Games\League of Legends",
        r"Games\Riot Games\League of Legends",
    ];
    let mask = unsafe { GetLogicalDrives() };
    for bit in 0..26u32 {
        if (mask & (1 << bit)) == 0 {
            continue;
        }
        let letter = (b'A' + bit as u8) as char;
        let root: [u16; 4] = [letter as u16, b':' as u16, b'\\' as u16, 0];
        if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
            continue;
        }
        for sub in subpaths {
            add(
                PathBuf::from(format!("{letter}:\\{sub}")),
                Origin::Disk,
                "Local Disk",
                "本地磁盘",
            );
        }
    }

    found
}

/// List all installations for diagnostics, including equally likely alternatives.
pub fn locate_league_clients() -> Vec<DetectedClient> {
    let live = running_league_dirs();
    let mut offline = offline_clients();
    offline.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    let mut clients: Vec<_> = offline.into_iter().map(|(_, c)| c).collect();
    clients.retain(|c| {
        !live
            .iter()
            .any(|p| p.as_os_str().eq_ignore_ascii_case(&c.path))
    });
    live.into_iter()
        .map(running_client)
        .chain(clients)
        .collect()
}

pub enum ClientSelection {
    Found(DetectedClient),
    Ambiguous,
    Missing,
}

fn select_client(
    live: Vec<PathBuf>,
    offline: impl FnOnce() -> Vec<(Rank, DetectedClient)>,
) -> ClientSelection {
    match live.as_slice() {
        [] => {}
        [path] => return ClientSelection::Found(running_client(path.clone())),
        _ => return ClientSelection::Ambiguous,
    }
    let candidates = offline();
    let Some(best) = candidates.iter().map(|(rank, _)| *rank).max() else {
        return ClientSelection::Missing;
    };
    let mut matches = candidates.into_iter().filter(|(rank, _)| *rank == best);
    match (matches.next(), matches.next()) {
        (Some((_, client)), None) => ClientSelection::Found(client),
        _ => ClientSelection::Ambiguous,
    }
}

/// Skip all disk probes when a running client identifies the installation.
pub fn detect_league_client() -> ClientSelection {
    select_client(running_league_dirs(), offline_clients)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallStatus {
    NotInstalled,
    InstalledCurrent,
    InstalledOutdated,
    ForeignDll,
    Unreadable,
}

impl InstallStatus {
    pub fn as_code(self) -> &'static str {
        match self {
            Self::NotInstalled => "not_installed",
            Self::InstalledCurrent => "installed_current",
            Self::InstalledOutdated => "installed_outdated",
            Self::ForeignDll => "foreign_dll",
            Self::Unreadable => "unreadable",
        }
    }
}

pub fn is_hexloom_dll_bytes(bytes: &[u8]) -> bool {
    bytes
        .windows(HEXLOOM_DLL_MARKER.len())
        .any(|w| w == HEXLOOM_DLL_MARKER)
        || bytes
            .windows(b"HEXLOOM_REAL_PROCS".len())
            .any(|w| w == b"HEXLOOM_REAL_PROCS")
}

/// Fail-closed inspection of `<league_dir>\version.dll`.
///
/// Pass `expected_dll = Some(bytes)` to distinguish `InstalledCurrent` vs `InstalledOutdated`,
/// or `None` when only checking whether any HexLoom runtime is installed.
pub fn check_install_status(league_dir: &Path, expected_dll: Option<&[u8]>) -> InstallStatus {
    let dst = league_dir.join("version.dll");
    match fs::read(&dst) {
        Ok(bytes) => {
            if let Some(expected) = expected_dll {
                if bytes == expected {
                    return InstallStatus::InstalledCurrent;
                }
            }
            if is_hexloom_dll_bytes(&bytes) {
                if expected_dll.is_some() {
                    InstallStatus::InstalledOutdated
                } else {
                    InstallStatus::InstalledCurrent
                }
            } else {
                InstallStatus::ForeignDll
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => InstallStatus::NotInstalled,
        Err(_) => InstallStatus::Unreadable,
    }
}

fn cleanup_owned_old_backups(league_dir: &Path, keep: Option<&Path>) {
    if let Ok(rd) = fs::read_dir(league_dir) {
        for e in rd.flatten() {
            let path = e.path();
            if keep.is_some_and(|k| k == path) {
                continue;
            }
            let name = e.file_name();
            if name.to_string_lossy().starts_with("version.dll.old") {
                if let Ok(bytes) = fs::read(&path) {
                    if is_hexloom_dll_bytes(&bytes) {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct InstallOutcome {
    pub message: String,
    pub partial_warning: bool,
}

/// Stage-and-swap atomic installation of `dll_bytes` into `<league_dir>\version.dll`
/// with verified rollback on failure.
pub fn install(league_dir: &Path, dll_bytes: &[u8], zh: bool) -> Result<InstallOutcome, String> {
    if !is_valid_league_dir(league_dir) {
        return Err(if zh {
            "无效目录：未找到 LeagueClientUx.exe 与 libcef.dll".into()
        } else {
            "Invalid folder: LeagueClientUx.exe / libcef.dll not found".into()
        });
    }

    match check_install_status(league_dir, Some(dll_bytes)) {
        InstallStatus::ForeignDll => {
            return Err(if zh {
                "检测到非 HexLoom 的 version.dll，为防止冲突请先手动移除。".into()
            } else {
                "A non-HexLoom version.dll already exists here. Remove it manually first.".into()
            });
        }
        InstallStatus::Unreadable => {
            return Err(if zh {
                "无法读取现有的 version.dll（权限不足或文件被独占锁定）。".into()
            } else {
                "Cannot inspect existing version.dll (permission denied or exclusively locked)."
                    .into()
            });
        }
        _ => {}
    }

    let stamp = unique_stamp();
    let dst = league_dir.join("version.dll");
    let staged = league_dir.join(format!("version.dll.hexloom.{stamp}.tmp"));

    // Step 1: Write & verify full payload to a unique staging file BEFORE touching existing files
    if let Err(e) = fs::write(&staged, dll_bytes) {
        let _ = fs::remove_file(&staged);
        return Err(format!("Failed writing staged version.dll: {e}"));
    }
    if fs::read(&staged).ok().as_deref() != Some(dll_bytes) {
        let _ = fs::remove_file(&staged);
        return Err("Staged version.dll integrity verification failed".into());
    }

    // Step 2: Move existing HexLoom version.dll aside to a unique backup path
    let mut backup_path: Option<PathBuf> = None;
    if dst.exists() {
        let bak = league_dir.join(format!("version.dll.old.{stamp}"));
        if let Err(e) = fs::rename(&dst, &bak) {
            let _ = fs::remove_file(&staged);
            return Err(if zh {
                format!("无法替换正在运行的 version.dll（{e}），请先关闭客户端重试。")
            } else {
                format!("Cannot replace active version.dll ({e}). Close League Client and retry.")
            });
        }
        backup_path = Some(bak);
    }

    // Step 3: Commit staged DLL into place; verify rollback accurately on failure
    if let Err(e) = fs::rename(&staged, &dst) {
        let _ = fs::remove_file(&staged);
        if let Some(bak) = backup_path {
            return match fs::rename(&bak, &dst) {
                Ok(()) => Err(format!("Commit failed (previous version restored): {e}")),
                Err(rb_err) => Err(format!(
                    "Commit failed ({e}) and rollback failed ({rb_err}); recovery copy kept at {}",
                    bak.display()
                )),
            };
        }
        return Err(format!("Commit failed: {e}"));
    }

    // Step 4: Only prune older HexLoom-owned backups AFTER successful commit
    cleanup_owned_old_backups(league_dir, backup_path.as_deref());
    if let Some(bak) = backup_path {
        let _ = fs::remove_file(&bak);
    }

    let mut warnings: Vec<String> = Vec::new();
    if let Err(e) = save_config_key("league_dir", league_dir.to_string_lossy().into_owned()) {
        warnings.push(format!("config: {e}"));
    }
    if let Err(e) = ensure_data_layout() {
        warnings.push(format!("skill: {e}"));
    }

    if warnings.is_empty() {
        Ok(InstallOutcome {
            message: if zh {
                "已启用！启动或重启英雄联盟大厅即可生效（已同步释放 AI Skill）。".into()
            } else {
                "Enabled! Launch or restart League Client UX (AI Skill synced).".into()
            },
            partial_warning: false,
        })
    } else {
        let detail = warnings.join("; ");
        Ok(InstallOutcome {
            message: if zh {
                format!("运行库已安装，但附加同步失败：{detail}")
            } else {
                format!("Installed, but post-install sync failed: {detail}")
            },
            partial_warning: true,
        })
    }
}

/// Remove a HexLoom-owned `version.dll` cleanly, refusing to delete foreign files.
pub fn uninstall(league_dir: &Path, zh: bool) -> Result<String, String> {
    match check_install_status(league_dir, None) {
        InstallStatus::NotInstalled => {
            return Ok(if zh {
                "当前未启用。".into()
            } else {
                "Already disabled.".into()
            });
        }
        InstallStatus::ForeignDll => {
            return Err(if zh {
                "拒绝删除非 HexLoom 的 version.dll。".into()
            } else {
                "Refusing to remove a non-HexLoom version.dll.".into()
            });
        }
        InstallStatus::Unreadable => {
            return Err(if zh {
                "无法校验 version.dll 归属，请检查权限或关闭客户端后重试。".into()
            } else {
                "Cannot verify version.dll ownership; close client or check permissions.".into()
            });
        }
        InstallStatus::InstalledCurrent | InstallStatus::InstalledOutdated => {}
    }

    let dst = league_dir.join("version.dll");
    match fs::remove_file(&dst) {
        Ok(()) => Ok(if zh {
            "已干净停用，零注册表残留。".into()
        } else {
            "Disabled cleanly with zero registry residue.".into()
        }),
        Err(_) => {
            let bak = league_dir.join(format!("version.dll.old.{}", unique_stamp()));
            match fs::rename(&dst, &bak) {
                Ok(()) => Ok(if zh {
                    "已停用（旧文件被占用已重命名，重启客户端后可删除）。".into()
                } else {
                    "Disabled (in-use file renamed; safe to remove after client exits).".into()
                }),
                Err(e) => Err(if zh {
                    format!("文件被占用（{e}），请关闭客户端后重试。")
                } else {
                    format!("File in use ({e}). Close League Client and retry.")
                }),
            }
        }
    }
}

/// Verify the CDP port serves the League of Legends Client CEF runtime (`/json/version`
/// User-Agent includes `LeagueOfLegendsClient`), reading complete responses across TCP chunks.
pub fn is_cdp_alive(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let addr = match format!("127.0.0.1:{port}").parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(120)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
    let req = format!(
        "GET /json/version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut data = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    while data.len() < 8192 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let txt = String::from_utf8_lossy(&data);
    txt.starts_with("HTTP/1.1 200")
        && txt.contains("webSocketDebuggerUrl")
        && txt.contains("LeagueOfLegendsClient")
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn json_string_field(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut pos = 0usize;
    let bytes = obj.as_bytes();
    while let Some(idx) = obj[pos..].find(&needle) {
        let mut i = pos + idx + needle.len();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b':' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'"' {
                i += 1;
                let mut val = String::new();
                while i < bytes.len() {
                    let b = bytes[i];
                    if b == b'\\' && i + 1 < bytes.len() {
                        i += 1;
                        val.push(bytes[i] as char);
                    } else if b == b'"' {
                        return Some(val);
                    } else {
                        val.push(b as char);
                    }
                    i += 1;
                }
            }
        }
        pos += idx + needle.len();
    }
    None
}

pub(crate) fn extract_lcu_main_ws_path(json_body: &str) -> Option<String> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut escaped = false;
    let mut obj_start: Option<usize> = None;

    for (i, ch) in json_body.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => {
                if depth == 0 {
                    obj_start = Some(i);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(start) = obj_start.take() {
                        let obj = &json_body[start..=i];
                        let ty = json_string_field(obj, "type").unwrap_or_default();
                        let url = json_string_field(obj, "url").unwrap_or_default();
                        if ty == "page"
                            && url.contains("127.0.0.1:")
                            && url.ends_with("/index.html")
                        {
                            if let Some(ws) = json_string_field(obj, "webSocketDebuggerUrl") {
                                if let Some(rest) = ws.strip_prefix("ws://") {
                                    if let Some(slash) = rest.find('/') {
                                        return Some(rest[slash..].to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn restart_ux_via_cdp(port: u16) -> Result<(), String> {
    if port == 0 {
        return Err("CDP disabled".into());
    }
    let addr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|_| "Invalid CDP port".to_string())?;

    // Step 1: Discover main LeagueClient index.html WebSocket target from /json
    let ws_path = {
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(300))
            .map_err(|e| format!("CDP connect failed: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let req = format!(
            "GET /json HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        );
        stream
            .write_all(req.as_bytes())
            .map_err(|e| format!("CDP /json write failed: {e}"))?;
        let mut resp = Vec::with_capacity(8192);
        let mut buf = [0u8; 4096];
        while resp.len() < 262_144 {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => resp.extend_from_slice(&buf[..n]),
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&resp);
        let (_, body) = text
            .split_once("\r\n\r\n")
            .ok_or_else(|| "Malformed HTTP response from CDP /json".to_string())?;
        extract_lcu_main_ws_path(body)
            .ok_or_else(|| "League Client index.html target not found on CDP".to_string())?
    };

    // Step 2: Open loopback WebSocket and invoke POST /riotclient/kill-and-restart-ux
    let mut ws = TcpStream::connect_timeout(&addr, Duration::from_millis(300))
        .map_err(|e| format!("CDP WS connect failed: {e}"))?;
    let _ = ws.set_read_timeout(Some(Duration::from_millis(700)));
    let _ = ws.set_write_timeout(Some(Duration::from_millis(500)));

    let handshake = format!(
        "GET {ws_path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n"
    );
    ws.write_all(handshake.as_bytes())
        .map_err(|e| format!("WS handshake write failed: {e}"))?;

    let mut hdr = Vec::with_capacity(512);
    let mut byte = [0u8; 256];
    while hdr.len() < 4096 {
        let n = ws
            .read(&mut byte)
            .map_err(|e| format!("WS handshake read failed: {e}"))?;
        if n == 0 {
            return Err("WS handshake closed".into());
        }
        hdr.extend_from_slice(&byte[..n]);
        if hdr.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let hdr_end = hdr
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "Incomplete WS handshake response".to_string())?;
    let hdr_str = String::from_utf8_lossy(&hdr[..hdr_end]);
    if !hdr_str
        .lines()
        .next()
        .is_some_and(|l| l.contains(" 101 "))
    {
        return Err("WS upgrade rejected".into());
    }
    let mut ws_buf: Vec<u8> = hdr[hdr_end + 4..].to_vec();

    let payload = br#"{"id":1,"method":"Runtime.evaluate","params":{"expression":"fetch('/riotclient/kill-and-restart-ux',{method:'POST'}).then(r=>r.status)","awaitPromise":true,"returnByValue":true}}"#;
    let mask = [0x37u8, 0xFA, 0x21, 0x3D];
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x81); // FIN + Text
    if payload.len() < 126 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (idx, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[idx & 3]);
    }
    ws.write_all(&frame)
        .map_err(|e| format!("WS send failed: {e}"))?;

    // Read complete RFC 6455 frames until we receive the reply for id == 1
    let mut read_exact_ws = |n: usize| -> Result<Vec<u8>, std::io::Error> {
        let mut tmp = [0u8; 4096];
        while ws_buf.len() < n {
            let got = ws.read(&mut tmp)?;
            if got == 0 {
                return Err(std::io::Error::new(ErrorKind::UnexpectedEof, "WS closed"));
            }
            ws_buf.extend_from_slice(&tmp[..got]);
        }
        Ok(ws_buf.drain(..n).collect())
    };

    let mut msg_buf = Vec::new();
    let mut in_text = false;
    for _ in 0..32 {
        let h2 = match read_exact_ws(2) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => {
                // kill-and-restart-ux can terminate the renderer socket mid-flight
                return Ok(());
            }
            Err(e) => return Err(format!("CDP reply failed: {e}")),
        };
        let fin = (h2[0] & 0x80) != 0;
        let opcode = h2[0] & 0x0F;
        let masked = (h2[1] & 0x80) != 0;
        let mut len = (h2[1] & 0x7F) as usize;
        if len == 126 {
            let ext = read_exact_ws(2).map_err(|e| format!("CDP len16 error: {e}"))?;
            len = u16::from_be_bytes([ext[0], ext[1]]) as usize;
        } else if len == 127 {
            let ext = read_exact_ws(8).map_err(|e| format!("CDP len64 error: {e}"))?;
            len = u64::from_be_bytes([
                ext[0], ext[1], ext[2], ext[3], ext[4], ext[5], ext[6], ext[7],
            ]) as usize;
        }
        if len > 262_144 {
            return Err("CDP frame too large".into());
        }
        let mkey = if masked {
            Some(read_exact_ws(4).map_err(|e| format!("CDP mask error: {e}"))?)
        } else {
            None
        };
        let mut body = if len > 0 {
            read_exact_ws(len).map_err(|e| format!("CDP payload error: {e}"))?
        } else {
            Vec::new()
        };
        if let Some(k) = mkey {
            for (i, b) in body.iter_mut().enumerate() {
                *b ^= k[i & 3];
            }
        }

        match opcode {
            8 => return Ok(()), // Close frame emitted as UX shuts down
            9 | 10 => continue, // Ping/Pong
            1 => {
                msg_buf = body;
                in_text = true;
            }
            0 if in_text => msg_buf.extend_from_slice(&body),
            _ => continue,
        }
        if fin && in_text {
            in_text = false;
            let text = String::from_utf8_lossy(&msg_buf);
            if let Some(verdict) = parse_cdp_restart_reply(&text) {
                return verdict;
            }
        }
    }
    Err("No matching CDP response for restart-ux".into())
}

pub(crate) fn parse_cdp_restart_reply(json: &str) -> Option<Result<(), String>> {
    // Check if this JSON message corresponds to request id == 1
    let compact: String = json.chars().filter(|c| !c.is_whitespace()).collect();
    if !compact.contains("\"id\":1,") && !compact.contains("\"id\":1}") {
        return None;
    }
    if compact.contains("\"error\":") || compact.contains("\"exceptionDetails\":") {
        return Some(Err("CDP evaluate error during restart-ux".into()));
    }
    // Extract numeric HTTP status from `"value":<digits>`
    if let Some(pos) = compact.find("\"value\":") {
        let rest = &compact[pos + 8..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(code) = digits.parse::<u16>() {
            if (200..300).contains(&code) {
                return Some(Ok(()));
            }
            return Some(Err(format!("LCU returned HTTP {code}")));
        }
    }
    Some(Err("Unexpected restart-ux reply from CDP".into()))
}

fn read_shared_lockfile(league_dir: &Path) -> Option<String> {
    const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4; // READ | WRITE | DELETE
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_ALL)
        .open(league_dir.join("lockfile"))
        .ok()?;
    let mut buf = String::new();
    file.read_to_string(&mut buf).ok()?;
    let trimmed = buf.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn restart_ux_via_lockfile(league_dir: &Path) -> Result<(), String> {
    let text = read_shared_lockfile(league_dir)
        .ok_or_else(|| "lockfile unavailable or empty".to_string())?;
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() < 5 {
        return Err("Invalid lockfile format".into());
    }
    let port: u16 = parts[2].parse().map_err(|_| "Invalid LCU port".to_string())?;
    let password = parts[3];
    let secure = parts[4].eq_ignore_ascii_case("https");

    let auth_b64 = base64_encode(format!("riot:{password}").as_bytes());
    let headers_w: Vec<u16> = format!("Authorization: Basic {auth_b64}\r\n\0")
        .encode_utf16()
        .collect();
    let agent_w: Vec<u16> = "HexLoom\0".encode_utf16().collect();
    let host_w: Vec<u16> = "127.0.0.1\0".encode_utf16().collect();
    let method_w: Vec<u16> = "POST\0".encode_utf16().collect();
    let path_w: Vec<u16> = "/riotclient/kill-and-restart-ux\0"
        .encode_utf16()
        .collect();

    unsafe {
        let session = WinHttpOpen(
            agent_w.as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let _ = WinHttpSetTimeouts(session, 500, 500, 800, 1000);
        let conn = WinHttpConnect(session, host_w.as_ptr(), port, 0);
        if conn.is_null() {
            WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".into());
        }
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let req = WinHttpOpenRequest(
            conn,
            method_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            flags,
        );
        if req.is_null() {
            WinHttpCloseHandle(conn);
            WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".into());
        }
        if secure {
            // Strictly loopback 127.0.0.1 uses Riot's local self-signed LCU certificate
            let mut sec_flags: u32 =
                SECURITY_FLAG_IGNORE_UNKNOWN_CA | SECURITY_FLAG_IGNORE_CERT_CN_INVALID;
            let _ = WinHttpSetOption(
                req,
                WINHTTP_OPTION_SECURITY_FLAGS,
                &mut sec_flags as *mut u32 as *mut _,
                std::mem::size_of::<u32>() as u32,
            );
        }
        let sent = WinHttpSendRequest(
            req,
            headers_w.as_ptr(),
            (headers_w.len() - 1) as u32,
            ptr::null(),
            0,
            0,
            0,
        );
        let result = if sent != 0 && WinHttpReceiveResponse(req, ptr::null_mut()) != 0 {
            let mut status: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                &mut status as *mut u32 as *mut _,
                &mut size,
                ptr::null_mut(),
            ) != 0
                && (200..300).contains(&status)
            {
                Ok(())
            } else {
                Err(format!("LCU returned HTTP {status}"))
            }
        } else {
            Err("LCU HTTP request failed".into())
        };
        WinHttpCloseHandle(req);
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(session);
        result
    }
}

/// Restart only the League Client frontend UX (`POST /riotclient/kill-and-restart-ux`)
/// while preserving the active login session.
///
/// `cdp_port`: `Some(0)` explicitly disables CDP, `Some(p)` uses port `p`, `None` reads `hexloom.conf`.
/// When `league_dir` is explicitly provided and a different client installation is running,
/// CDP is skipped to avoid restarting the wrong installation.
pub fn restart_ux(
    league_dir: Option<&Path>,
    cdp_port: Option<u16>,
    zh: bool,
) -> Result<String, String> {
    let live = running_league_dirs();
    if live.len() > 1 && league_dir.is_none() {
        return Err(if zh {
            "多个大厅正在运行，请先选择目录".into()
        } else {
            "Multiple lobbies are running. Choose a folder first.".into()
        });
    }
    let target_running = live.iter().any(|dir| match league_dir {
        Some(target) => dir.as_os_str().eq_ignore_ascii_case(target),
        None => true,
    });
    let allow_cdp = live.len() <= 1 && (league_dir.is_none() || target_running);

    let port = cdp_port.unwrap_or_else(|| load_config().cdp_port);
    if allow_cdp && port > 0 && restart_ux_via_cdp(port).is_ok() {
        return Ok(if zh {
            "正在重启客户端界面…".into()
        } else {
            "Restarting client UX…".into()
        });
    }

    if let Some(dir) = league_dir {
        if restart_ux_via_lockfile(dir).is_ok() {
            return Ok(if zh {
                "正在重启客户端界面…".into()
            } else {
                "Restarting client UX…".into()
            });
        }
    }

    if !target_running {
        Err(if zh {
            "所选英雄联盟客户端未运行".into()
        } else {
            "Selected League Client is not running".into()
        })
    } else {
        Err(if zh {
            "无法连接客户端（请开启「允许 AI 连接客户端」并重启一次大厅）".into()
        } else {
            "Cannot reach client UX (enable AI connection and restart client once)".into()
        })
    }
}

pub fn open_path_in_shell(path: &Path) -> Result<(), String> {
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
    };
    if rc > 32 {
        Ok(())
    } else {
        Err(format!("Failed to open {} (ShellExecute code {rc})", path.display()))
    }
}

pub fn open_url_in_shell(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https:// URLs are permitted".into());
    }
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
    };
    if rc > 32 {
        Ok(())
    } else {
        Err(format!("Failed to open browser (ShellExecute code {rc})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_inline_comments_and_quoted_paths() {
        assert_eq!(parse_value("0 # disable cdp"), "0");
        assert_eq!(parse_value("true ; enable"), "true");
        assert_eq!(
            parse_value(r#""C:\Games#2;LoL\LeagueClient" # trailing"#),
            r"C:\Games#2;LoL\LeagueClient"
        );
        assert_eq!(
            format_config_value("league_dir", r"C:\Games#2;LoL\LeagueClient"),
            r#""C:\Games#2;LoL\LeagueClient""#
        );
    }

    #[test]
    fn prompt_uses_one_root_and_the_configured_port() {
        let root = Path::new(r"C:\User Data\HexLoom");
        let prompt = format_ai_prompt(root, &root.join("plugins"), 9333, true);
        assert_eq!(prompt.matches(root.to_str().unwrap()).count(), 1);
        assert!(prompt.contains(r"skills\hexloom 下的 SKILL.md 和 references\LCU_MAP.md"));
        assert!(prompt.ends_with("插件目录：plugins\nCDP：http://127.0.0.1:9333/json\n\n需求："));
    }

    #[test]
    fn prompt_preserves_external_paths_and_disabled_cdp() {
        let root = Path::new(r"C:\HexLoom");
        let external = Path::new(r"D:\自定义 插件");
        let prompt = format_ai_prompt(root, external, 0, false);
        assert!(prompt.contains(r"Plugins: D:\自定义 插件"));
        assert!(prompt.contains("CDP: disabled"));
        assert!(!prompt.contains("127.0.0.1"));
        let prompt = format_ai_prompt(root, root, 0, true);
        assert!(prompt.contains("插件目录：.\nCDP：已关闭"));
    }

    fn test_client(path: &Path, running: bool) -> DetectedClient {
        DetectedClient {
            path: path.to_path_buf(),
            running,
            source_en: "Test",
            source_zh: "测试",
        }
    }

    #[test]
    fn live_client_skips_saved_and_disk_probes() {
        let live = test_client(Path::new(r"E:\WeGameApps\英雄联盟\LeagueClient"), true);
        let selected = select_client(vec![live.path.clone()], || {
            panic!("unexpected offline scan")
        });
        assert!(matches!(selected, ClientSelection::Found(c) if c.path == live.path && c.running));
    }

    #[test]
    fn multiple_live_lobbies_do_not_depend_on_process_order() {
        let live = vec![
            PathBuf::from(r"D:\LeagueClient"),
            PathBuf::from(r"E:\LeagueClient"),
        ];
        assert!(matches!(
            select_client(live, || panic!("unexpected offline scan")),
            ClientSelection::Ambiguous
        ));
    }

    #[test]
    fn equally_likely_installs_require_a_choice() {
        let d = test_client(Path::new(r"D:\旧目录"), false);
        let e = test_client(Path::new(r"E:\新目录"), false);
        let disk = (true, Origin::Disk);
        assert!(matches!(
            select_client(Vec::new(), Vec::new),
            ClientSelection::Missing
        ));
        assert!(matches!(
            select_client(Vec::new(), || vec![(disk, d.clone()), (disk, e.clone())]),
            ClientSelection::Ambiguous
        ));
        assert!(matches!(
            select_client(Vec::new(), || vec![(disk, d), ((true, Origin::Registered), e.clone())]),
            ClientSelection::Found(c) if c.path == e.path
        ));
    }

    #[test]
    fn complete_game_beats_saved_remnants_and_accepts_game_folder() {
        let tmp = std::env::temp_dir().join(format!("hexloom-detect-{}", unique_stamp()));
        let root = tmp.join("英雄联盟");
        let client = root.join("LeagueClient");
        let old = tmp.join("old").join("LeagueClient");
        for dir in [&client, &old] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("LeagueClientUx.exe"), []).unwrap();
            assert!(resolve_league_dir(dir).is_none());
            fs::write(dir.join("libcef.dll"), []).unwrap();
            fs::write(dir.join("LeagueClient.exe"), []).unwrap();
        }
        fs::create_dir(root.join("Game")).unwrap();
        fs::write(root.join(r"Game\League of Legends.exe"), []).unwrap();
        for dir in [&root, &client, &root.join("Game")] {
            assert_eq!(resolve_league_dir(dir).as_ref(), Some(&client));
        }
        let selected = select_client(Vec::new(), || {
            vec![
                (rank(&old, Origin::Saved), test_client(&old, false)),
                (rank(&client, Origin::Disk), test_client(&client, false)),
            ]
        });
        assert!(matches!(selected, ClientSelection::Found(c) if c.path == client));

        // Global Riot layout has Game below the client instead of alongside it.
        fs::rename(root.join("Game"), client.join("Game")).unwrap();
        assert_eq!(
            resolve_league_dir(&client.join("Game")).as_ref(),
            Some(&client)
        );
        assert!(rank(&client, Origin::Saved) > (true, Origin::Registered));
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn check_install_status_classification() {
        let dir = std::env::temp_dir().join(format!("hexloom-host-test-{}", unique_stamp()));
        fs::create_dir_all(&dir).unwrap();

        let fake_v1 = b"MZ...HEXLOOM_VERSION_PROXY_V1...old";
        let fake_v2 = b"MZ...HEXLOOM_VERSION_PROXY_V1...new";
        let foreign = b"MZ...some other proxy dll";

        assert_eq!(
            check_install_status(&dir, Some(fake_v2)),
            InstallStatus::NotInstalled
        );

        fs::write(dir.join("version.dll"), fake_v1).unwrap();
        assert_eq!(
            check_install_status(&dir, Some(fake_v2)),
            InstallStatus::InstalledOutdated
        );
        assert_eq!(
            check_install_status(&dir, None),
            InstallStatus::InstalledCurrent
        );

        fs::write(dir.join("version.dll"), fake_v2).unwrap();
        assert_eq!(
            check_install_status(&dir, Some(fake_v2)),
            InstallStatus::InstalledCurrent
        );

        fs::write(dir.join("version.dll"), foreign).unwrap();
        assert_eq!(
            check_install_status(&dir, Some(fake_v2)),
            InstallStatus::ForeignDll
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cdp_ws_target_and_base64_helpers() {
        assert_eq!(base64_encode(b"riot:secret"), "cmlvdDpzZWNyZXQ=");
        let sample = r#"[
            {"type":"iframe","url":"https://lol.qq.com/x","webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/page/IGNORE"},
            {"type":"page","url":"https://127.0.0.1:63270/index.html","webSocketDebuggerUrl":"ws://127.0.0.1:9222/devtools/page/MAIN42"}
        ]"#;
        assert_eq!(
            extract_lcu_main_ws_path(sample).as_deref(),
            Some("/devtools/page/MAIN42")
        );
        assert!(parse_cdp_restart_reply(r#"{"method":"Runtime.consoleAPICalled"}"#).is_none());
        assert!(parse_cdp_restart_reply(r#"{"id":1,"result":{"result":{"type":"number","value":204}}}"#).unwrap().is_ok());
        assert!(parse_cdp_restart_reply(r#"{"id":1,"result":{"result":{"type":"number","value":503}}}"#).unwrap().is_err());
        assert!(parse_cdp_restart_reply(r#"{"id":1,"error":{"code":-32000}}"#).unwrap().is_err());
    }
}
