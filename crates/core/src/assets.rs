use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::UNIX_EPOCH;

use hexloom_cef_sys::{
    cef_browser_t, cef_callback_t, cef_frame_t, cef_request_context_t, cef_request_t,
    cef_resource_handler_t, cef_resource_read_callback_t, cef_resource_skip_callback_t,
    cef_response_t, cef_scheme_handler_factory_t, cef_string_t, CefObject, CefRef, CefScopedStr,
    CefUtf16, ERR_FILE_NOT_FOUND, ERR_NONE,
};

use hexloom_host::plugins;

use crate::config::Config;
use crate::files;
use crate::{is_safe_mode, log_info, log_warn};

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn resolve_safe_path(base_dir: &Path, rel_url_path: &str) -> Option<PathBuf> {
    let decoded = percent_decode(rel_url_path);
    let trimmed = decoded.trim_start_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }

    let mut clean_rel = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(part) => clean_rel.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    let mut candidate = base_dir.join(&clean_rel);
    if candidate.is_dir() {
        candidate = candidate.join("index.js");
    } else if !candidate.is_file() && candidate.extension().is_none() {
        let with_js = candidate.with_extension("js");
        if with_js.is_file() {
            candidate = with_js;
        }
    }

    let canon_base = fs::canonicalize(base_dir).ok()?;
    let canon_target = fs::canonicalize(&candidate).ok()?;
    if !canon_target.starts_with(&canon_base) || !canon_target.is_file() {
        return None;
    }
    Some(canon_target)
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("ogg") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn file_mtime_ms(path: &Path) -> u128 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn plugin_list(root: &Path) -> std::io::Result<Vec<u8>> {
    let rows = plugins::discover(root, true)?.map(|p| {
        let header = p.header();
        let js = p.has_script();
        format!(
            r#"{{"file":"{}","id":"{}","name":"{}","description":"{}","version":"{}","js":{js}}}"#,
            json_escape(&p.name), json_escape(p.id()), json_escape(&header.name),
            json_escape(&header.description), json_escape(&header.version),
        )
    }).collect::<Vec<_>>();
    Ok(format!("[{}]", rows.join(",")).into_bytes())
}

fn build_manifest_json(plugins_dir: &Path) -> Vec<u8> {
    let safe_mode = is_safe_mode();
    let mut css_entries: Vec<(String, u128)> = Vec::new();
    let mut js_entries: Vec<(String, u128)> = Vec::new();

    if !safe_mode {
        if let Ok(projects) = plugins::discover(plugins_dir, false) {
            for project in projects {
                for path in project.entries {
                    let Ok(relative) = path.strip_prefix(plugins_dir) else {
                        continue;
                    };
                    let relative = relative.to_string_lossy().replace('\\', "/");
                    let entries = if plugins::is_css(&path) {
                        &mut css_entries
                    } else {
                        &mut js_entries
                    };
                    entries.push((relative, file_mtime_ms(&path)));
                }
            }
        }
    }

    css_entries.sort_by(|a, b| a.0.cmp(&b.0));
    js_entries.sort_by(|a, b| a.0.cmp(&b.0));

    // Minimize disclosure: do not expose local filesystem paths in manifest JSON
    let hotkeys = Config::get().hotkeys;
    let auto = Config::get().auto_update_plugins;
    let mut json =
        format!("{{\"safeMode\":{safe_mode},\"hotkeys\":{hotkeys},\"autoUpdate\":{auto},\"css\":[");
    for (i, (p, m)) in css_entries.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        json.push_str(&format!(
            "{{\"path\":\"{}\",\"mtime\":{}}}",
            json_escape(p),
            m
        ));
    }
    json.push_str("],\"js\":[");
    for (i, (p, m)) in js_entries.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        json.push_str(&format!(
            "{{\"path\":\"{}\",\"mtime\":{}}}",
            json_escape(p),
            m
        ));
    }
    json.push_str("]}");
    json.into_bytes()
}

fn parse_byte_range(header: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;

    if start_s.is_empty() {
        let suffix: u64 = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        Some((start, total_len - 1))
    } else {
        let start: u64 = start_s.parse().ok()?;
        if start >= total_len {
            return None;
        }
        let end = if end_s.is_empty() {
            total_len - 1
        } else {
            end_s.parse::<u64>().ok()?.min(total_len - 1)
        };
        if start > end {
            return None;
        }
        Some((start, end))
    }
}

/// Restrict CORS strictly to local LCU loopback origins (`https://127.0.0.1:<port>` or `https://plugins`).
fn allowed_cors_origin(origin: Option<&str>) -> Option<String> {
    let o = origin?.trim();
    if o.starts_with("https://127.0.0.1:")
        || o.starts_with("https://localhost:")
        || o == "https://plugins"
    {
        Some(o.to_string())
    } else {
        None
    }
}

// ============================================================================
// Streaming CEF ResourceHandler
// - Single-owner byte offset tracking (never double-applies offsets when CEF calls Skip)
// - Always reads into initialized stack scratch buffer before copying to `data_out`
// - Properly releases every incoming CEF transferred reference via CefRef
// ============================================================================
enum BodySource {
    Empty,
    Memory(Vec<u8>),
    File(File),
}

struct ResourceStateInner {
    status: i32,
    status_text: &'static str,
    mime: &'static str,
    cors_origin: Option<String>,
    content_length: i64,
    content_range: Option<String>,
    /// Start byte of requested range (0 for full response)
    range_start: u64,
    /// Exclusive end byte of requested range
    range_end_excl: u64,
    /// Current stream cursor relative to file start (0 initially; updated by both Skip and Read)
    cursor: u64,
    source: BodySource,
    reply: Option<Receiver<Vec<u8>>>,
}

struct ResourceState(UnsafeCell<ResourceStateInner>, OnceLock<Arc<AtomicU16>>);

unsafe fn read_header(request: *mut cef_request_t, name: &str) -> Option<String> {
    let get_hdr = (*request).get_header_by_name?;
    let k = CefUtf16::new(name);
    let raw = get_hdr(request, k.as_cef_str().as_ptr());
    let s = CefScopedStr::from_raw(raw).to_string_lossy();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

// CEF open callbacks are designed to be resumed asynchronously. Only the
// callback moves to the worker thread, never a request or the handler state.
struct OpenCallback(CefRef<cef_callback_t>);
unsafe impl Send for OpenCallback {}
impl OpenCallback {
    fn finish(self) {
        if let Some(cont) = self.0.cont {
            unsafe { cont(self.0.as_ptr()) }
        }
    }
}

// 0 means CEF cancelled the request. Only the Windows chooser supplies a path.
fn pick_directory(id: &str, status: &AtomicU16) -> u16 {
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    if unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) } < 0 {
        return 500;
    }
    let hwnd = crate::window::MAIN_HWND.load(Ordering::Acquire) as _;
    let title =
        format!("HexLoom · {id}  选择专用文件夹。插件可读取其中的文件，请勿选择含私人资料的目录。");
    let chosen = unsafe { hexloom_host::browse_folder(hwnd, &title) };
    unsafe { CoUninitialize() };
    let Some(dir) = chosen else {
        return 204;
    };
    if !hexloom_host::is_local_fixed_drive_path(&dir)
        || dir.parent().is_none()
        || fs::read_dir(&dir).is_err()
    {
        return 400;
    }
    let Ok(mut dirs) = Config::get().file_dirs.write() else {
        return 500;
    };
    if status.load(Ordering::Acquire) == 0 {
        return 204;
    }
    let key = id.to_lowercase();
    if hexloom_host::save_config_key(&format!("files_dir.{key}"), dir.to_string_lossy()).is_err() {
        return 500;
    }
    dirs.insert(key, dir);
    200
}

// No paths, clipboard contents or commands are supplied by the renderer.
enum DesktopAction {
    Choose(String),
    SetEnabled(String, bool),
    Registry(String, Sender<Vec<u8>>),
    OpenConfig,
    OpenPlugins,
    OpenData,
    CopyPrompt,
}

impl DesktopAction {
    fn run(self, status: &AtomicU16) -> u16 {
        if status.load(Ordering::Acquire) == 0 {
            return 204;
        }
        let result = match self {
            Self::Registry(command, tx) => {
                let cfg = Config::get();
                let bytes = hexloom_host::registry::run(&cfg.data_dir, &cfg.plugins_dir, &command);
                let _ = tx.send(bytes);
                return 200;
            }
            Self::OpenConfig => {
                let file = Config::get().data_dir.join("hexloom.conf");
                hexloom_host::open_path_in_shell(&file).or_else(|_| {
                    let windows = std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?;
                    std::process::Command::new(PathBuf::from(windows).join("System32/notepad.exe"))
                        .arg(file)
                        .spawn()
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })
            }
            Self::SetEnabled(name, enabled) => {
                return match plugins::set_enabled(&Config::get().plugins_dir, &name, enabled) {
                    Ok(()) => 204,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => 409,
                    Err(_) => 500,
                };
            }
            Self::Choose(id) => return pick_directory(&id, status),
            Self::CopyPrompt => hexloom_host::build_ai_prompt(&hexloom_host::load_config())
                .and_then(|text| hexloom_host::copy_text_to_clipboard(std::ptr::null_mut(), &text)),
            Self::OpenPlugins | Self::OpenData => {
                let config = Config::get();
                let dir = if matches!(self, Self::OpenPlugins) {
                    &config.plugins_dir
                } else {
                    &config.data_dir
                };
                if !dir.is_dir() {
                    return 400;
                }
                hexloom_host::open_path_in_shell(dir)
            }
        };
        if result.is_ok() {
            204
        } else {
            500
        }
    }
}

fn run_action(action: DesktopAction, cb: CefRef<cef_callback_t>, status: Arc<AtomicU16>) -> bool {
    static OPEN: AtomicBool = AtomicBool::new(false);
    static DOWNLOADING: AtomicBool = AtomicBool::new(false);
    let busy = if matches!(action, DesktopAction::Registry(..)) {
        &DOWNLOADING
    } else {
        &OPEN
    };
    if busy.swap(true, Ordering::AcqRel) {
        return false;
    }
    let callback = OpenCallback(cb);
    let result = std::thread::Builder::new().spawn(move || {
        let code = action.run(&status);
        busy.store(false, Ordering::Release);
        if status
            .compare_exchange(102, code, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            callback.finish();
        }
    });
    if result.is_err() {
        busy.store(false, Ordering::Release);
    }
    result.is_ok()
}

unsafe extern "C" fn rh_cancel(self_: *mut cef_resource_handler_t) {
    let obj = CefObject::<cef_resource_handler_t, ResourceState>::from_raw(self_);
    if let Some(status) = obj.state.1.get() {
        status.store(0, Ordering::Release);
    }
}

unsafe extern "C" fn rh_open(
    self_: *mut cef_resource_handler_t,
    request: *mut cef_request_t,
    handle_request: *mut i32,
    callback: *mut cef_callback_t,
) -> i32 {
    // Adopt transferred references so CEF objects never leak
    let req_ref = CefRef::from_raw_owned(request);
    let cb = CefRef::from_raw_owned(callback);

    let obj = CefObject::<cef_resource_handler_t, ResourceState>::from_raw(self_);
    let state = &mut *obj.state.0.get();

    if let Some(ref req) = req_ref {
        let req_ptr = req.as_ptr();
        let origin_hdr = read_header(req_ptr, "Origin");
        state.cors_origin = allowed_cors_origin(origin_hdr.as_deref());

        if let Some(get_url) = req.get_url {
            let full_url = CefScopedStr::from_raw(get_url(req_ptr)).to_string_lossy();
            let without_origin = full_url.strip_prefix("https://plugins").unwrap_or("");
            let path_only = without_origin.split('?').next().unwrap_or("");
            let range_header = read_header(req_ptr, "Range");
            let config = Config::get();
            let plugins_dir = &config.plugins_dir;
            let files_path = path_only.strip_prefix("/__hexloom/files/");
            let project = files_path.and_then(|p| p.strip_suffix("/"));
            let command = path_only.strip_prefix("/__hexloom/actions/");
            if project.is_some() || command.is_some() {
                let method = req
                    .get_method
                    .map(|f| CefScopedStr::from_raw(f(req_ptr)).to_string_lossy());
                if method.as_deref() == Some("POST") {
                    let local = origin_hdr
                        .as_deref()
                        .and_then(|s| s.strip_prefix("https://127.0.0.1:"))
                        .is_some_and(|port| port.parse::<u16>().is_ok());
                    if !is_safe_mode() && local && !handle_request.is_null() {
                        let action = match command {
                            Some("open-plugins") => Some(DesktopAction::OpenPlugins),
                            Some("open-config") => Some(DesktopAction::OpenConfig),
                            Some("open-data") => Some(DesktopAction::OpenData),
                            Some("copy-prompt") => Some(DesktopAction::CopyPrompt),
                            Some(op) => op.split_once('/').and_then(|(verb, file)| match verb {
                                "registry" => {
                                    let (tx, rx) = channel();
                                    state.reply = Some(rx);
                                    Some(DesktopAction::Registry(file.to_owned(), tx))
                                }
                                "enable" | "disable" => Some(DesktopAction::SetEnabled(
                                    percent_decode(file),
                                    verb == "enable",
                                )),
                                _ => None,
                            }),
                            None => project
                                .map(percent_decode)
                                .filter(|id| files::project_path(plugins_dir, id).is_some())
                                .map(DesktopAction::Choose),
                        };
                        if let (Some(action), Some(cb)) = (action, cb) {
                            let status = obj.state.1.get_or_init(|| Arc::new(AtomicU16::new(102)));
                            *handle_request = 0;
                            if run_action(action, cb, status.clone()) {
                                return 1;
                            }
                        }
                    }
                    state.status = 403;
                    state.status_text = "Forbidden";
                    if !handle_request.is_null() {
                        *handle_request = 1;
                    }
                    return 1;
                }
            }
            let resource = files_path.and_then(|path| {
                if is_safe_mode() {
                    return None;
                }
                let (project, file) = path.split_once('/')?;
                let id = percent_decode(project);
                let dir = files::directory(
                    plugins_dir,
                    &id,
                    config.file_dirs.read().ok()?.get(&id.to_lowercase()),
                )?;
                Some((dir, percent_decode(file)))
            });

            let builtin = match path_only {
                "/__hexloom/plugins.json" if !is_safe_mode() && state.cors_origin.is_some() => {
                    plugin_list(plugins_dir).ok()
                }
                "/__hexloom/manifest.json" => Some(build_manifest_json(plugins_dir)),
                "/__hexloom/lcu.js" => Some(include_bytes!("lcu.js").to_vec()),
                "/__hexloom/registry.js" => Some(include_bytes!("registry.js").to_vec()),
                "/__hexloom/panel.js" => Some(include_bytes!("panel.js").to_vec()),
                "/__hexloom/welcome.js" => Some(include_bytes!("welcome.js").to_vec()),
                "/__hexloom/logo.svg" => {
                    Some(include_bytes!("../../../assets/hexloom-icon.svg").to_vec())
                }
                _ => None,
            };
            if let Some(bytes) = builtin {
                let len = bytes.len() as u64;
                state.status = 200;
                state.status_text = "OK";
                state.mime = mime_for_path(Path::new(path_only));
                state.content_length = len as i64;
                state.range_start = 0;
                state.range_end_excl = len;
                state.cursor = 0;
                state.source = BodySource::Memory(bytes);
            } else if is_safe_mode() {
                // Safe mode denies serving user plugin assets
                state.status = 403;
                state.status_text = "Forbidden";
            } else if let Some((dir, _)) = resource.as_ref().filter(|(_, n)| n.is_empty()) {
                let Ok(names) = files::list(dir) else {
                    state.status = 500;
                    state.status_text = "Cannot read directory";
                    if !handle_request.is_null() {
                        *handle_request = 1;
                    }
                    return 1;
                };
                let names = names
                    .iter()
                    .map(|n| format!("\"{}\"", json_escape(n)))
                    .collect::<Vec<_>>();
                let bytes = format!("[{}]", names.join(",")).into_bytes();
                state.status = 200;
                state.status_text = "OK";
                state.mime = "application/json; charset=utf-8";
                state.content_length = bytes.len() as i64;
                state.range_end_excl = bytes.len() as u64;
                state.source = BodySource::Memory(bytes);
            } else if let Some(project) = files_path.and_then(|p| p.strip_suffix("/")) {
                let id = percent_decode(project);
                if files::project_path(plugins_dir, &id).is_some()
                    && config
                        .file_dirs
                        .read()
                        .is_ok_and(|dirs| !dirs.contains_key(&id.to_lowercase()))
                {
                    state.status = 200;
                    state.status_text = "OK";
                    state.mime = "application/json; charset=utf-8";
                    state.content_length = 2;
                    state.range_end_excl = 2;
                    state.source = BodySource::Memory(b"[]".to_vec());
                } else {
                    state.status = 403;
                    state.status_text = "Directory unavailable";
                }
            } else if let Some(file_path) = if files_path.is_some() {
                resource.and_then(|(dir, name)| files::resolve(&dir, &name))
            } else {
                resolve_safe_path(plugins_dir, path_only)
            } {
                match File::open(&file_path) {
                    Ok(file) => {
                        let total = file.metadata().map(|m| m.len()).unwrap_or(0);
                        let mime = mime_for_path(&file_path);
                        state.mime = if files_path.is_some()
                            && !(mime.starts_with("video/")
                                || mime.starts_with("audio/")
                                || (mime.starts_with("image/") && mime != "image/svg+xml"))
                        {
                            "application/octet-stream"
                        } else {
                            mime
                        };
                        state.cursor = 0;

                        if let Some(ref hdr) = range_header {
                            if let Some((start, end)) = parse_byte_range(hdr, total) {
                                // Do NOT pre-seek here: CEF's StreamReaderURLLoader calls `skip(start)`.
                                // If a caller skips calling `skip`, `rh_read` will seek once when `cursor < range_start`.
                                state.status = 206;
                                state.status_text = "Partial Content";
                                state.content_length = (end - start + 1) as i64;
                                state.content_range = Some(format!("bytes {start}-{end}/{total}"));
                                state.range_start = start;
                                state.range_end_excl = end + 1;
                                state.source = BodySource::File(file);
                            } else {
                                state.status = 416;
                                state.status_text = "Range Not Satisfiable";
                                state.content_length = 0;
                                state.content_range = Some(format!("bytes */{total}"));
                                state.range_start = 0;
                                state.range_end_excl = 0;
                                state.source = BodySource::Empty;
                            }
                        } else {
                            state.status = 200;
                            state.status_text = "OK";
                            state.content_length = total as i64;
                            state.range_start = 0;
                            state.range_end_excl = total;
                            state.source = BodySource::File(file);
                        }
                    }
                    Err(e) => {
                        log_warn!("Failed to open plugin asset {:?}: {e}", file_path);
                        state.status = 500;
                        state.status_text = "Internal Server Error";
                    }
                }
            } else {
                state.status = 404;
                state.status_text = "Not Found";
            }
        }
    }

    if !handle_request.is_null() {
        *handle_request = 1;
    }
    1
}

unsafe extern "C" fn rh_get_response_headers(
    self_: *mut cef_resource_handler_t,
    response: *mut cef_response_t,
    response_length: *mut i64,
    _redirect_url: *mut cef_string_t,
) {
    let Some(resp) = CefRef::from_raw_owned(response) else {
        return;
    };
    let resp_ptr = resp.as_ptr();
    let obj = CefObject::<cef_resource_handler_t, ResourceState>::from_raw(self_);
    let state = &mut *obj.state.0.get();
    if let Some(bytes) = state.reply.take().and_then(|rx| rx.try_recv().ok()) {
        state.mime = "application/json";
        state.content_length = bytes.len() as i64;
        state.range_end_excl = bytes.len() as u64;
        state.source = BodySource::Memory(bytes);
    }

    if let Some(set_header) = resp.set_header_by_name {
        if let Some(ref origin) = state.cors_origin {
            let cors_k = CefUtf16::new("Access-Control-Allow-Origin");
            let cors_v = CefUtf16::new(origin);
            set_header(
                resp_ptr,
                cors_k.as_cef_str().as_ptr(),
                cors_v.as_cef_str().as_ptr(),
                1,
            );

            let vary_k = CefUtf16::new("Vary");
            let vary_v = CefUtf16::new("Origin");
            set_header(
                resp_ptr,
                vary_k.as_cef_str().as_ptr(),
                vary_v.as_cef_str().as_ptr(),
                1,
            );
        }

        let cc_k = CefUtf16::new("Cache-Control");
        let cc_v = CefUtf16::new("no-store");
        set_header(
            resp_ptr,
            cc_k.as_cef_str().as_ptr(),
            cc_v.as_cef_str().as_ptr(),
            1,
        );

        let ar_k = CefUtf16::new("Accept-Ranges");
        let ar_v = CefUtf16::new("bytes");
        set_header(
            resp_ptr,
            ar_k.as_cef_str().as_ptr(),
            ar_v.as_cef_str().as_ptr(),
            1,
        );

        if let Some(ref cr) = state.content_range {
            let cr_k = CefUtf16::new("Content-Range");
            let cr_v = CefUtf16::new(cr);
            set_header(
                resp_ptr,
                cr_k.as_cef_str().as_ptr(),
                cr_v.as_cef_str().as_ptr(),
                1,
            );
        }
    }

    let (status, text) = match obj.state.1.get().map(|s| s.load(Ordering::Acquire)) {
        Some(200) => (200, "OK"),
        Some(204) => (204, "No Content"),
        Some(400) => (400, "Invalid directory"),
        Some(409) => (409, "Plugin already exists"),
        Some(_) => (500, "Desktop action failed"),
        None => (state.status, state.status_text),
    };
    if let Some(set_status) = resp.set_status {
        set_status(resp_ptr, status);
    }
    if let Some(set_text) = resp.set_status_text {
        let t = CefUtf16::new(text);
        set_text(resp_ptr, t.as_cef_str().as_ptr());
    }

    if status == 200 || status == 206 {
        if let Some(set_err) = resp.set_error {
            set_err(resp_ptr, ERR_NONE);
        }
        if let Some(set_mime) = resp.set_mime_type {
            let m = CefUtf16::new(state.mime);
            set_mime(resp_ptr, m.as_cef_str().as_ptr());
        }
        if !response_length.is_null() {
            *response_length = state.content_length;
        }
    } else {
        if let Some(set_err) = resp.set_error {
            set_err(
                resp_ptr,
                // Async desktop actions replace the initial 404 with their result.
                if status == 404 {
                    ERR_FILE_NOT_FOUND
                } else {
                    ERR_NONE
                },
            );
        }
        if !response_length.is_null() {
            *response_length = 0;
        }
    }
}

unsafe extern "C" fn rh_skip(
    self_: *mut cef_resource_handler_t,
    bytes_to_skip: i64,
    bytes_skipped: *mut i64,
    callback: *mut cef_resource_skip_callback_t,
) -> i32 {
    let _cb = CefRef::from_raw_owned(callback);
    if bytes_to_skip <= 0 {
        if !bytes_skipped.is_null() {
            *bytes_skipped = 0;
        }
        return 0;
    }

    let obj = CefObject::<cef_resource_handler_t, ResourceState>::from_raw(self_);
    let state = &mut *obj.state.0.get();

    let target = state
        .cursor
        .saturating_add(bytes_to_skip as u64)
        .min(state.range_end_excl);
    let delta = target.saturating_sub(state.cursor);

    let ok = match &mut state.source {
        BodySource::Empty => false,
        BodySource::Memory(_) => {
            state.cursor = target;
            delta > 0
        }
        BodySource::File(file) => {
            if file.seek(SeekFrom::Start(target)).is_ok() {
                state.cursor = target;
                delta > 0
            } else {
                false
            }
        }
    };

    if !bytes_skipped.is_null() {
        *bytes_skipped = if ok { delta as i64 } else { -2 };
    }
    i32::from(ok)
}

unsafe extern "C" fn rh_read(
    self_: *mut cef_resource_handler_t,
    data_out: *mut c_void,
    bytes_to_read: i32,
    bytes_read: *mut i32,
    callback: *mut cef_resource_read_callback_t,
) -> i32 {
    let _cb = CefRef::from_raw_owned(callback);
    if !bytes_read.is_null() {
        *bytes_read = 0;
    }
    if data_out.is_null() || bytes_to_read <= 0 {
        return 0;
    }

    let obj = CefObject::<cef_resource_handler_t, ResourceState>::from_raw(self_);
    let state = &mut *obj.state.0.get();

    // If caller did NOT invoke `skip` before `read` on a 206 range response, seek once now.
    if state.cursor < state.range_start {
        if let BodySource::File(ref mut file) = state.source {
            if file.seek(SeekFrom::Start(state.range_start)).is_err() {
                if !bytes_read.is_null() {
                    *bytes_read = -2; // ERR_FAILED
                }
                return 0;
            }
        }
        state.cursor = state.range_start;
    }

    if state.cursor >= state.range_end_excl {
        return 0;
    }

    let remaining = state.range_end_excl - state.cursor;
    let max_want = (bytes_to_read as u64).min(remaining) as usize;

    match &mut state.source {
        BodySource::Empty => 0,
        BodySource::Memory(data) => {
            let start = state.cursor as usize;
            let avail = data.len().saturating_sub(start);
            let n = avail.min(max_want);
            if n > 0 {
                std::ptr::copy_nonoverlapping(data.as_ptr().add(start), data_out as *mut u8, n);
                state.cursor += n as u64;
            }
            if !bytes_read.is_null() {
                *bytes_read = n as i32;
            }
            i32::from(n > 0)
        }
        BodySource::File(file) => {
            // Read into an initialized stack scratch buffer to avoid forming `&mut [u8]` over uninitialized foreign memory
            let mut scratch = [0u8; 16384];
            let chunk = max_want.min(scratch.len());
            match file.read(&mut scratch[..chunk]) {
                Ok(n) if n > 0 => {
                    std::ptr::copy_nonoverlapping(scratch.as_ptr(), data_out as *mut u8, n);
                    state.cursor += n as u64;
                    if !bytes_read.is_null() {
                        *bytes_read = n as i32;
                    }
                    1
                }
                Ok(_) => {
                    // Unexpected EOF before promised range_end_excl (file truncated mid-stream)
                    if !bytes_read.is_null() {
                        *bytes_read = -2; // ERR_FAILED
                    }
                    0
                }
                Err(_) => {
                    if !bytes_read.is_null() {
                        *bytes_read = -2; // ERR_FAILED (do not silently report clean EOF)
                    }
                    0
                }
            }
        }
    }
}

unsafe extern "C" fn factory_create(
    _self: *mut cef_scheme_handler_factory_t,
    browser: *mut cef_browser_t,
    frame: *mut cef_frame_t,
    _scheme_name: *const cef_string_t,
    request: *mut cef_request_t,
) -> *mut cef_resource_handler_t {
    // Adopt and release all transferred references passed to factory::create
    let _b = CefRef::from_raw_owned(browser);
    let _f = CefRef::from_raw_owned(frame);
    let _r = CefRef::from_raw_owned(request);

    let mut raw = cef_resource_handler_t::default();
    raw.open = Some(rh_open);
    raw.cancel = Some(rh_cancel);
    raw.get_response_headers = Some(rh_get_response_headers);
    raw.skip = Some(rh_skip);
    raw.read = Some(rh_read);

    CefObject::into_raw(
        raw,
        ResourceState(
            UnsafeCell::new(ResourceStateInner {
                status: 404,
                status_text: "Not Found",
                mime: "application/octet-stream",
                cors_origin: None,
                content_length: 0,
                content_range: None,
                range_start: 0,
                range_end_excl: 0,
                cursor: 0,
                source: BodySource::Empty,
                reply: None,
            }),
            OnceLock::new(),
        ),
    )
}

pub unsafe fn register_plugins_domain(ctx: *mut cef_request_context_t) {
    let scheme = CefUtf16::new("https");
    let domain = CefUtf16::new("plugins");

    if !ctx.is_null() {
        if let Some(register) = (*ctx).register_scheme_handler_factory {
            let mut factory_raw = cef_scheme_handler_factory_t::default();
            factory_raw.create = Some(factory_create);
            let factory = CefObject::into_raw(factory_raw, ());
            let ok = register(
                ctx,
                scheme.as_cef_str().as_ptr(),
                domain.as_cef_str().as_ptr(),
                factory,
            );
            log_info!(
                "Registered https://plugins/* on main ctx={:p} -> {:?} (ok={ok})",
                ctx,
                Config::get().plugins_dir
            );
        }
    } else if let Some(api) = hexloom_cef_sys::LibCefApi::get() {
        let mut factory_raw = cef_scheme_handler_factory_t::default();
        factory_raw.create = Some(factory_create);
        let factory = CefObject::into_raw(factory_raw, ());
        let ok = (api.cef_register_scheme_handler_factory)(
            scheme.as_cef_str().as_ptr(),
            domain.as_cef_str().as_ptr(),
            factory,
        );
        log_info!(
            "Registered https://plugins/* on GLOBAL ctx -> {:?} (ok={ok})",
            Config::get().plugins_dir
        );
    }
}
