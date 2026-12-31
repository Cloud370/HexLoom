use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::{Mutex, OnceLock};

use hexloom_cef_sys::{
    cef_browser_settings_t, cef_browser_t, cef_client_t, cef_event_handle_t, cef_key_event_t,
    cef_keyboard_handler_t, cef_life_span_handler_t, cef_rect_t, cef_window_info_t, CefObject,
    CefRef, CefScopedStr, CefUtf16, EVENTFLAG_CONTROL_DOWN, KEYEVENT_KEYDOWN, KEYEVENT_RAWKEYDOWN,
};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_OEM_MINUS, VK_OEM_PLUS};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowRect, IsIconic, SetForegroundWindow, SetWindowPos, ShowWindow,
    SWP_FRAMECHANGED, SWP_NOMOVE, SW_RESTORE, SW_SHOWNORMAL, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

use crate::log_info;

static DEVTOOLS_WINDOWS: OnceLock<Mutex<HashMap<i32, isize>>> = OnceLock::new();

fn devtools_map() -> &'static Mutex<HashMap<i32, isize>> {
    DEVTOOLS_WINDOWS.get_or_init(|| Mutex::new(HashMap::new()))
}

unsafe fn get_window_scaling(hwnd: HWND) -> f64 {
    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if !monitor.is_null()
        && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0
        && dpi_x > 0
    {
        dpi_x as f64 / 96.0
    } else {
        1.0
    }
}

unsafe fn setup_devtools_window(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    let dark: u32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );

    let mut rc: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut rc) != 0 {
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            0,
            0,
            (rc.right - 2).max(400),
            rc.bottom.max(300),
            SWP_NOMOVE | SWP_FRAMECHANGED,
        );
    }
}

// ============================================================================
// DevTools LifeSpanHandler
// ============================================================================
struct DevToolsLifeSpanState {
    parent_browser_id: i32,
}

unsafe extern "C" fn dt_on_after_created(
    self_: *mut cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) {
    // Adopt transferred `browser` reference from CEF so it is released on exit
    let Some(browser_ref) = CefRef::from_raw_owned(browser) else {
        return;
    };
    if self_.is_null() {
        return;
    }
    let obj = CefObject::<cef_life_span_handler_t, DevToolsLifeSpanState>::from_raw(self_);
    let Some(get_host) = browser_ref.get_host else {
        return;
    };
    let Some(host) = CefRef::from_raw_owned(get_host(browser_ref.as_ptr())) else {
        return;
    };

    if let Some(get_hwnd) = host.get_window_handle {
        let hwnd = get_hwnd(host.as_ptr()) as HWND;
        if let Ok(mut map) = devtools_map().lock() {
            map.insert(obj.state.parent_browser_id, hwnd as isize);
        }
        if let Some(set_zoom) = host.set_zoom_level {
            let zoom = get_window_scaling(hwnd) - 1.0;
            set_zoom(host.as_ptr(), zoom);
        }
        setup_devtools_window(hwnd);
        log_info!(
            "DevTools window created: parent_id={} hwnd={:p}",
            obj.state.parent_browser_id,
            hwnd
        );
    }
}

unsafe extern "C" fn dt_on_before_close(
    self_: *mut cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) {
    let _browser = CefRef::from_raw_owned(browser);
    if self_.is_null() {
        return;
    }
    let obj = CefObject::<cef_life_span_handler_t, DevToolsLifeSpanState>::from_raw(self_);
    if let Ok(mut map) = devtools_map().lock() {
        map.remove(&obj.state.parent_browser_id);
    }
    log_info!(
        "DevTools window closed: parent_id={}",
        obj.state.parent_browser_id
    );
}

fn new_devtools_life_span_handler(parent_browser_id: i32) -> *mut cef_life_span_handler_t {
    let mut raw = cef_life_span_handler_t::default();
    raw.on_after_created = Some(dt_on_after_created);
    raw.on_before_close = Some(dt_on_before_close);
    CefObject::into_raw(raw, DevToolsLifeSpanState { parent_browser_id })
}

// ============================================================================
// DevTools KeyboardHandler (Ctrl+ / Ctrl- / Ctrl+0 zoom)
// ============================================================================
unsafe extern "C" fn dt_on_pre_key_event(
    _self: *mut cef_keyboard_handler_t,
    browser: *mut cef_browser_t,
    event: *const cef_key_event_t,
    _os_event: cef_event_handle_t,
    _is_keyboard_shortcut: *mut i32,
) -> i32 {
    let Some(browser_ref) = CefRef::from_raw_owned(browser) else {
        return 0;
    };
    if event.is_null() {
        return 0;
    }
    let ev = &*event;
    if ev.type_ != KEYEVENT_RAWKEYDOWN && ev.type_ != KEYEVENT_KEYDOWN {
        return 0;
    }
    if (ev.modifiers & EVENTFLAG_CONTROL_DOWN as u32) == 0 {
        return 0;
    }

    let Some(get_host) = browser_ref.get_host else {
        return 0;
    };
    let Some(host) = CefRef::from_raw_owned(get_host(browser_ref.as_ptr())) else {
        return 0;
    };

    let code = ev.windows_key_code;
    if code == VK_OEM_PLUS as i32 {
        if let (Some(get_z), Some(set_z)) = (host.get_zoom_level, host.set_zoom_level) {
            set_z(host.as_ptr(), get_z(host.as_ptr()) + 0.2);
            return 1;
        }
    } else if code == VK_OEM_MINUS as i32 {
        if let (Some(get_z), Some(set_z)) = (host.get_zoom_level, host.set_zoom_level) {
            set_z(host.as_ptr(), get_z(host.as_ptr()) - 0.2);
            return 1;
        }
    } else if code == b'0' as i32 {
        if let (Some(get_hwnd), Some(set_z)) = (host.get_window_handle, host.set_zoom_level) {
            let hwnd = get_hwnd(host.as_ptr()) as HWND;
            set_z(host.as_ptr(), get_window_scaling(hwnd) - 1.0);
            return 1;
        }
    }

    0
}

fn new_devtools_keyboard_handler() -> *mut cef_keyboard_handler_t {
    let mut raw = cef_keyboard_handler_t::default();
    raw.on_pre_key_event = Some(dt_on_pre_key_event);
    CefObject::into_raw(raw, ())
}

// ============================================================================
// DevTools Client
// ============================================================================
struct DevToolsClientState {
    parent_browser_id: i32,
}

unsafe extern "C" fn dt_get_life_span_handler(
    self_: *mut cef_client_t,
) -> *mut cef_life_span_handler_t {
    let obj = CefObject::<cef_client_t, DevToolsClientState>::from_raw(self_);
    new_devtools_life_span_handler(obj.state.parent_browser_id)
}

unsafe extern "C" fn dt_get_keyboard_handler(
    _self: *mut cef_client_t,
) -> *mut cef_keyboard_handler_t {
    new_devtools_keyboard_handler()
}

fn new_devtools_client(parent_browser_id: i32) -> *mut cef_client_t {
    let mut raw = cef_client_t::default();
    raw.get_life_span_handler = Some(dt_get_life_span_handler);
    raw.get_keyboard_handler = Some(dt_get_keyboard_handler);
    CefObject::into_raw(raw, DevToolsClientState { parent_browser_id })
}

// ============================================================================
// Public Entry: Open or focus DevTools for the given CEF browser
// ============================================================================
pub unsafe fn open_or_focus(browser: *mut cef_browser_t) -> bool {
    if browser.is_null() {
        return false;
    }
    let browser_id = (*browser).get_identifier.map(|f| f(browser)).unwrap_or(0);

    // Copy HWND out and release the mutex BEFORE calling Win32 window APIs (avoid reentrant deadlock)
    let existing_hwnd = devtools_map()
        .lock()
        .ok()
        .and_then(|map| map.get(&browser_id).copied())
        .map(|h| h as HWND);

    if let Some(hwnd) = existing_hwnd {
        if !hwnd.is_null() {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOWNORMAL);
            }
            SetForegroundWindow(hwnd);
            log_info!("Focused existing DevTools window (parent_id={browser_id})");
            return true;
        }
    }

    let Some(get_host) = (*browser).get_host else {
        return false;
    };
    let Some(host) = CefRef::from_raw_owned(get_host(browser)) else {
        return false;
    };
    let Some(show_dev_tools) = host.show_dev_tools else {
        return false;
    };

    let mut bounds = cef_rect_t {
        x: 120,
        y: 120,
        width: 1180,
        height: 760,
    };
    if let Some(get_hwnd) = host.get_window_handle {
        let parent_hwnd = get_hwnd(host.as_ptr()) as HWND;
        let mut rc: RECT = std::mem::zeroed();
        if !parent_hwnd.is_null() && GetWindowRect(parent_hwnd, &mut rc) != 0 {
            bounds.x = rc.left + 80;
            bounds.y = rc.top + 80;
            bounds.width = (rc.right - rc.left).max(960);
            bounds.height = (rc.bottom - rc.top).max(640);
        }
    }

    let mut title = String::from("HexLoom DevTools");
    if let Some(get_frame) = (*browser).get_focused_frame {
        if let Some(frame) = CefRef::from_raw_owned(get_frame(browser)) {
            if let Some(get_url) = frame.get_url {
                let url = CefScopedStr::from_raw(get_url(frame.as_ptr())).to_string_lossy();
                if !url.is_empty() {
                    title.push_str(" - ");
                    title.push_str(&crate::config::redact_url(&url));
                }
            }
        }
    }

    // `show_dev_tools` synchronously copies `windowInfo.window_name`; borrowed stack storage avoids any leak.
    let title_u16 = CefUtf16::new(&title);
    let mut window_info = cef_window_info_t::default();
    window_info.ex_style = WS_EX_APPWINDOW;
    window_info.style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | WS_VISIBLE;
    window_info.bounds = bounds;
    window_info.window_name = *title_u16.as_cef_str();

    let mut settings = cef_browser_settings_t::default();
    settings.size = std::mem::size_of::<cef_browser_settings_t>();

    let client = new_devtools_client(browser_id);
    log_info!("Opening DevTools for browser_id={browser_id}: {title}");
    show_dev_tools(host.as_ptr(), &window_info, client, &settings, ptr::null());
    true
}
