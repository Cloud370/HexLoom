use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

use hexloom_cef_sys::{
    cef_app_t, cef_browser_settings_t, cef_browser_t, cef_client_t, cef_command_line_t,
    cef_dictionary_value_t, cef_event_handle_t, cef_key_event_t, cef_keyboard_handler_t,
    cef_life_span_handler_t, cef_main_args_t, cef_request_context_handler_t,
    cef_request_context_settings_t, cef_request_context_t, cef_settings_t, cef_string_t,
    cef_str_to_string, cef_window_info_t, CefBrowserHostCreateBrowserFn, CefInitializeFn,
    CefObject, CefRef, CefRequestContextCreateContextFn, CefUtf16, LibCefApi,
    EVENTFLAG_CONTROL_DOWN, EVENTFLAG_SHIFT_DOWN, KEYEVENT_RAWKEYDOWN,
};
use minhook::MinHook;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F12, VK_SHIFT};

use crate::config::{redact_url, Config};
use crate::{assets, devtools, log, log_error, log_info, set_safe_mode, window};

static ORIG_CEF_INITIALIZE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ORIG_CREATE_BROWSER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static ORIG_CREATE_REQUEST_CONTEXT: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static AUTO_DEVTOOLS_OPENED: AtomicBool = AtomicBool::new(false);

/// Per-instance original callback tables keyed by CEF C object pointer (`self_ as usize`),
/// preventing cross-dispatch or recursion when multiple handlers exist.
static ORIG_ON_BEFORE_CMDLINE: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();
static ORIG_GET_KEYBOARD_HANDLER: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();
static ORIG_ON_PRE_KEY_EVENT: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();
static ORIG_GET_LIFESPAN_HANDLER: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();
static ORIG_ON_AFTER_CREATED: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();

fn cb_map(
    slot: &'static OnceLock<Mutex<HashMap<usize, Option<usize>>>>,
) -> &'static Mutex<HashMap<usize, Option<usize>>> {
    slot.get_or_init(|| Mutex::new(HashMap::new()))
}

fn record_instance_orig(
    slot: &'static OnceLock<Mutex<HashMap<usize, Option<usize>>>>,
    instance: usize,
    candidate: Option<usize>,
    self_wrapper: *const (),
) {
    if candidate == Some(self_wrapper as usize) {
        return;
    }
    if let Ok(mut map) = cb_map(slot).lock() {
        map.insert(instance, candidate);
    }
}

fn lookup_instance_orig(
    slot: &'static OnceLock<Mutex<HashMap<usize, Option<usize>>>>,
    instance: usize,
) -> Option<usize> {
    cb_map(slot).lock().ok().and_then(|m| m.get(&instance).copied().flatten())
}

type OnBeforeCommandLineFn = unsafe extern "C" fn(
    self_: *mut cef_app_t,
    process_type: *const cef_string_t,
    command_line: *mut cef_command_line_t,
);

type GetKeyboardHandlerFn =
    unsafe extern "C" fn(self_: *mut cef_client_t) -> *mut cef_keyboard_handler_t;

type OnPreKeyEventFn = unsafe extern "C" fn(
    self_: *mut cef_keyboard_handler_t,
    browser: *mut cef_browser_t,
    event: *const cef_key_event_t,
    os_event: cef_event_handle_t,
    is_keyboard_shortcut: *mut i32,
) -> i32;

type GetLifeSpanHandlerFn =
    unsafe extern "C" fn(self_: *mut cef_client_t) -> *mut cef_life_span_handler_t;

type OnAfterCreatedFn =
    unsafe extern "C" fn(self_: *mut cef_life_span_handler_t, browser: *mut cef_browser_t);

unsafe extern "C" fn hooked_on_after_created(
    self_: *mut cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) {
    let keep_browser = CefRef::add_ref_from_raw(browser);

    if let Some(orig) = lookup_instance_orig(&ORIG_ON_AFTER_CREATED, self_ as usize) {
        let orig_fn: OnAfterCreatedFn = std::mem::transmute(orig);
        orig_fn(self_, browser);
    } else {
        drop(CefRef::from_raw_owned(browser));
    }

    if let Some(ref b) = keep_browser {
        window::setup_main_window(b.as_ptr());
        if Config::get().auto_devtools && !AUTO_DEVTOOLS_OPENED.load(Ordering::Acquire) {
            if devtools::open_or_focus(b.as_ptr()) {
                AUTO_DEVTOOLS_OPENED.store(true, Ordering::Release);
                log_info!("auto_devtools enabled -> opened DevTools on main browser creation");
            } else {
                log_error!("auto_devtools enabled -> show_dev_tools unavailable on browser creation");
            }
        }
    }
}

unsafe extern "C" fn hooked_get_life_span_handler(
    self_: *mut cef_client_t,
) -> *mut cef_life_span_handler_t {
    let handler = if let Some(orig) = lookup_instance_orig(&ORIG_GET_LIFESPAN_HANDLER, self_ as usize) {
        let orig_fn: GetLifeSpanHandlerFn = std::mem::transmute(orig);
        orig_fn(self_)
    } else {
        ptr::null_mut()
    };

    if !handler.is_null() {
        record_instance_orig(
            &ORIG_ON_AFTER_CREATED,
            handler as usize,
            (*handler).on_after_created.map(|f| f as usize),
            hooked_on_after_created as *const (),
        );
        (*handler).on_after_created = Some(hooked_on_after_created);
    }
    handler
}

unsafe fn handle_hotkey(browser: *mut cef_browser_t, event: *const cef_key_event_t) -> bool {
    if browser.is_null() || event.is_null() || !Config::get().hotkeys {
        return false;
    }
    let ev = &*event;
    if ev.type_ != KEYEVENT_RAWKEYDOWN || ev.focus_on_editable_field != 0 {
        return false;
    }

    let code = ev.windows_key_code;
    let ctrl_shift_mask = (EVENTFLAG_CONTROL_DOWN | EVENTFLAG_SHIFT_DOWN) as u32;
    let has_ctrl_shift = (ev.modifiers & ctrl_shift_mask) == ctrl_shift_mask;

    if code == VK_F12 as i32 || (has_ctrl_shift && code == b'I' as i32) {
        devtools::open_or_focus(browser);
        return true;
    }

    if has_ctrl_shift && code == b'R' as i32 {
        if let Some(reload) = (*browser).reload_ignore_cache {
            log_info!("Ctrl+Shift+R -> reload_ignore_cache()");
            reload(browser);
            return true;
        }
    }

    false
}

unsafe extern "C" fn hooked_on_pre_key_event(
    self_: *mut cef_keyboard_handler_t,
    browser: *mut cef_browser_t,
    event: *const cef_key_event_t,
    os_event: cef_event_handle_t,
    is_keyboard_shortcut: *mut i32,
) -> i32 {
    if handle_hotkey(browser, event) {
        // Intercepted: original callback will not run, so we must release transferred `browser`.
        drop(CefRef::from_raw_owned(browser));
        return 1;
    }

    if let Some(orig) = lookup_instance_orig(&ORIG_ON_PRE_KEY_EVENT, self_ as usize) {
        let orig_fn: OnPreKeyEventFn = std::mem::transmute(orig);
        return orig_fn(self_, browser, event, os_event, is_keyboard_shortcut);
    }

    drop(CefRef::from_raw_owned(browser));
    0
}

unsafe extern "C" fn fallback_on_pre_key_event(
    _self: *mut cef_keyboard_handler_t,
    browser: *mut cef_browser_t,
    event: *const cef_key_event_t,
    _os_event: cef_event_handle_t,
    _is_keyboard_shortcut: *mut i32,
) -> i32 {
    let _browser = CefRef::from_raw_owned(browser);
    i32::from(handle_hotkey(browser, event))
}

unsafe extern "C" fn hooked_get_keyboard_handler(
    self_: *mut cef_client_t,
) -> *mut cef_keyboard_handler_t {
    let handler = if let Some(orig) = lookup_instance_orig(&ORIG_GET_KEYBOARD_HANDLER, self_ as usize) {
        let orig_fn: GetKeyboardHandlerFn = std::mem::transmute(orig);
        orig_fn(self_)
    } else {
        ptr::null_mut()
    };

    if !handler.is_null() {
        record_instance_orig(
            &ORIG_ON_PRE_KEY_EVENT,
            handler as usize,
            (*handler).on_pre_key_event.map(|f| f as usize),
            hooked_on_pre_key_event as *const (),
        );
        (*handler).on_pre_key_event = Some(hooked_on_pre_key_event);
        handler
    } else {
        let mut raw = cef_keyboard_handler_t::default();
        raw.on_pre_key_event = Some(fallback_on_pre_key_event);
        CefObject::into_raw(raw, ())
    }
}

unsafe extern "C" fn hooked_on_before_command_line(
    self_: *mut cef_app_t,
    process_type: *const cef_string_t,
    command_line: *mut cef_command_line_t,
) {
    let keep_cmd = CefRef::add_ref_from_raw(command_line);

    if let Some(orig) = lookup_instance_orig(&ORIG_ON_BEFORE_CMDLINE, self_ as usize) {
        let orig_fn: OnBeforeCommandLineFn = std::mem::transmute(orig);
        orig_fn(self_, process_type, command_line);
    } else {
        drop(CefRef::from_raw_owned(command_line));
    }

    if let Some(ref cmd) = keep_cmd {
        let cmd_ptr = cmd.as_ptr();
        let cfg = Config::get();

        if cfg.cdp_port > 0 {
            if let Some(append_val) = cmd.append_switch_with_value {
                let port_str = cfg.cdp_port.to_string();
                let k_port = CefUtf16::new("remote-debugging-port");
                let v_port = CefUtf16::new(&port_str);
                append_val(
                    cmd_ptr,
                    k_port.as_cef_str().as_ptr(),
                    v_port.as_cef_str().as_ptr(),
                );
                log_info!(
                    "Enabled CDP remote debugging on http://127.0.0.1:{}/json",
                    cfg.cdp_port
                );
            }
        }

        if cfg.optimized_client {
            if let Some(append) = cmd.append_switch {
                for sw in [
                    "disable-background-timer-throttling",
                    "disable-backgrounding-occluded-windows",
                    "disable-renderer-backgrounding",
                    "disable-metrics",
                    "disable-component-update",
                    "disable-domain-reliability",
                    "disable-translate",
                    "disable-renderer-accessibility",
                ] {
                    let s = CefUtf16::new(sw);
                    append(cmd_ptr, s.as_cef_str().as_ptr());
                }
            }
        }

        if cfg.super_potato {
            if let Some(append) = cmd.append_switch {
                for sw in ["disable-smooth-scrolling", "wm-window-animations-disabled"] {
                    let s = CefUtf16::new(sw);
                    append(cmd_ptr, s.as_cef_str().as_ptr());
                }
            }
            if let Some(append_val) = cmd.append_switch_with_value {
                let k = CefUtf16::new("animation-duration-scale");
                let v = CefUtf16::new("0");
                append_val(cmd_ptr, k.as_cef_str().as_ptr(), v.as_cef_str().as_ptr());
            }
        }
    }
}

// Windows resolves parent components in ordinary drive paths, but Chromium
// storage may reject the literal ".." and retry opening its databases.
unsafe fn normalized_cache_path(raw: &cef_string_t) -> Option<CefUtf16> {
    use std::path::{absolute, Component, Path, Prefix};
    let value = cef_str_to_string(raw);
    let path = Path::new(&value);
    if !path.is_absolute() || value.contains(char::REPLACEMENT_CHARACTER) {
        return None;
    }
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    if !matches!(prefix.kind(), Prefix::Disk(_)) || !parts.any(|p| p == Component::ParentDir) {
        return None;
    }
    Some(CefUtf16::new(absolute(path).ok()?.to_str()?))
}

unsafe extern "C" fn hooked_cef_initialize(
    args: *const cef_main_args_t,
    settings: *const cef_settings_t,
    app: *mut cef_app_t,
    windows_sandbox_info: *mut c_void,
) -> i32 {
    log::cleanup_stale_dll_backups();

    if (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 {
        set_safe_mode(true);
        log_info!("Shift key detected at startup -> SAFE MODE enabled (user plugins skipped)");
    }

    let cfg = Config::get();
    if let Some(api) = LibCefApi::get() {
        log_info!(
            "cef_initialize intercepted! CEF={} cdp_port={} opt={} backdrop={} plugins_dir={:?}",
            api.full_version_string(),
            cfg.cdp_port,
            cfg.optimized_client,
            cfg.backdrop,
            cfg.plugins_dir
        );
    }

    if !app.is_null() {
        record_instance_orig(
            &ORIG_ON_BEFORE_CMDLINE,
            app as usize,
            (*app).on_before_command_line_processing.map(|f| f as usize),
            hooked_on_before_command_line as *const (),
        );
        (*app).on_before_command_line_processing = Some(hooked_on_before_command_line);
    }

    let orig: CefInitializeFn = std::mem::transmute(ORIG_CEF_INITIALIZE.load(Ordering::Acquire));
    if cfg.optimized_client
        && !settings.is_null()
        && (*settings).size == size_of::<cef_settings_t>()
    {
        // CEF copies these borrowed settings during initialization. Keep both
        // UTF-16 buffers alive through the call and leave caller memory intact.
        let mut copy = *settings;
        let cache = normalized_cache_path(&copy.cache_path);
        let root = normalized_cache_path(&copy.root_cache_path);
        if let Some(path) = &cache {
            copy.cache_path = *path.as_cef_str();
        }
        if let Some(path) = &root {
            copy.root_cache_path = *path.as_cef_str();
        }
        if cache.is_some() || root.is_some() {
            log_info!("Normalized CEF cache settings");
            return orig(args, &copy, app, windows_sandbox_info);
        }
    }
    orig(args, settings, app, windows_sandbox_info)
}

unsafe extern "C" fn hooked_create_request_context(
    settings: *const cef_request_context_settings_t,
    handler: *mut cef_request_context_handler_t,
) -> *mut cef_request_context_t {
    let orig: CefRequestContextCreateContextFn =
        std::mem::transmute(ORIG_CREATE_REQUEST_CONTEXT.load(Ordering::Acquire));
    if Config::get().optimized_client
        && !settings.is_null()
        && (*settings).size == size_of::<cef_request_context_settings_t>()
    {
        if let Some(path) = normalized_cache_path(&(*settings).cache_path) {
            let mut copy = *settings;
            copy.cache_path = *path.as_cef_str();
            log_info!("Normalized CEF request context cache path");
            return orig(&copy, handler);
        }
    }
    orig(settings, handler)
}

unsafe extern "C" fn hooked_create_browser(
    window_info: *const cef_window_info_t,
    client: *mut cef_client_t,
    url: *const cef_string_t,
    settings: *const cef_browser_settings_t,
    mut extra_info: *mut cef_dictionary_value_t,
    request_context: *mut cef_request_context_t,
) -> i32 {
    let url_str = cef_str_to_string(url);
    log_info!(
        "cef_browser_host_create_browser url={} req_ctx={:p}",
        redact_url(&url_str),
        request_context
    );

    let is_main = url_str.starts_with("https://riot:") && url_str.ends_with("/bootstrap.html");
    if is_main {
        // Register https://plugins/* ONLY on the exact request context used by the main LCU browser
        assets::register_plugins_domain(request_context);

        if extra_info.is_null() {
            if let Some(api) = LibCefApi::get() {
                extra_info = (api.cef_dictionary_value_create)();
            }
        }
        if !extra_info.is_null() {
            if let Some(set_null) = (*extra_info).set_null {
                let key = CefUtf16::new("hexloom_main");
                set_null(extra_info, key.as_cef_str().as_ptr());
            }
        }
        if !client.is_null() {
            record_instance_orig(
                &ORIG_GET_KEYBOARD_HANDLER,
                client as usize,
                (*client).get_keyboard_handler.map(|f| f as usize),
                hooked_get_keyboard_handler as *const (),
            );
            (*client).get_keyboard_handler = Some(hooked_get_keyboard_handler);

            record_instance_orig(
                &ORIG_GET_LIFESPAN_HANDLER,
                client as usize,
                (*client).get_life_span_handler.map(|f| f as usize),
                hooked_get_life_span_handler as *const (),
            );
            (*client).get_life_span_handler = Some(hooked_get_life_span_handler);

            log_info!("Hooked main LCU cef_client_t (keyboard + life_span)");
        }
    }

    let orig: CefBrowserHostCreateBrowserFn =
        std::mem::transmute(ORIG_CREATE_BROWSER.load(Ordering::Acquire));
    orig(
        window_info,
        client,
        url,
        settings,
        extra_info,
        request_context,
    )
}

pub unsafe fn install_hooks(api: &'static LibCefApi) -> Result<(), &'static str> {
    let orig_init = MinHook::create_hook(api.cef_initialize, hooked_cef_initialize as *mut c_void)
        .map_err(|_| "MinHook::create_hook(cef_initialize) failed")?;
    ORIG_CEF_INITIALIZE.store(orig_init, Ordering::Release);

    let orig_ctx = MinHook::create_hook(
        api.cef_request_context_create_context,
        hooked_create_request_context as *mut c_void,
    )
    .map_err(|_| "MinHook::create_hook(cef_request_context_create_context) failed")?;
    ORIG_CREATE_REQUEST_CONTEXT.store(orig_ctx, Ordering::Release);

    let orig_create = MinHook::create_hook(
        api.cef_browser_host_create_browser,
        hooked_create_browser as *mut c_void,
    )
    .map_err(|_| "MinHook::create_hook(cef_browser_host_create_browser) failed")?;
    ORIG_CREATE_BROWSER.store(orig_create, Ordering::Release);

    MinHook::enable_all_hooks().map_err(|_| "MinHook::enable_all_hooks failed")?;
    Ok(())
}

#[allow(dead_code)]
pub fn log_hook_error(err: &str) {
    log_error!("Failed to install browser hooks: {err}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_only_parent_segments_in_absolute_drive_paths() {
        let normalize = |s: &str| unsafe {
            let path = CefUtf16::new(s);
            normalized_cache_path(&path.as_cef_str())
                .map(|p| cef_str_to_string(p.as_cef_str().as_ptr()))
        };
        assert_eq!(
            normalize("D:/测试/Client/../Saved/webcache").as_deref(),
            Some(r"D:\测试\Saved\webcache")
        );
        for path in [
            "",
            "D:/already/clean",
            "C:/foo..bar/cache",
            "../cache",
            "D:../cache",
            r"\\host\share\a\..\cache",
            r"\\?\C:\a\..\cache",
        ] {
            assert_eq!(normalize(path), None, "{path}");
        }
    }
}
