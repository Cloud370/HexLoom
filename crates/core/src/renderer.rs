use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

use hexloom_cef_sys::{
    cef_app_t, cef_browser_t, cef_dictionary_value_t, cef_frame_t, cef_main_args_t,
    cef_render_process_handler_t, cef_v8context_t, CefExecuteProcessFn, CefRef, CefScopedStr,
    CefUtf16, LibCefApi,
};
use minhook::MinHook;

use crate::config::redact_url;
use crate::log_info;

const PRELOAD_JS: &str = include_str!("preload.js");

static ORIG_CEF_EXECUTE_PROCESS: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// Per-instance original callback maps keyed by C handler pointer (`self_ as usize`).
static ORIG_GET_RENDER_HANDLER: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();
static ORIG_ON_BROWSER_CREATED: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();
static ORIG_ON_BROWSER_DESTROYED: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();
static ORIG_ON_CONTEXT_CREATED: OnceLock<Mutex<HashMap<usize, Option<usize>>>> = OnceLock::new();

/// Wrapper to store a retained `CefRef<cef_browser_t>` in a global `Mutex`.
/// CEF renderer callbacks all execute on the CEF renderer main thread.
struct SendBrowserRef(CefRef<cef_browser_t>);
unsafe impl Send for SendBrowserRef {}

static MAIN_BROWSER: OnceLock<Mutex<Option<SendBrowserRef>>> = OnceLock::new();

fn main_browser_slot() -> &'static Mutex<Option<SendBrowserRef>> {
    MAIN_BROWSER.get_or_init(|| Mutex::new(None))
}

/// Compare a retained main browser against a callback `browser` using CEF's `is_same`,
/// properly transferring one `add_ref`'d reference for the `that` parameter per CEF CAPI rules.
unsafe fn is_same_browser(stored: &CefRef<cef_browser_t>, other: *mut cef_browser_t) -> bool {
    if other.is_null() {
        return false;
    }
    let Some(is_same) = (*stored.as_ptr()).is_same else {
        return false;
    };
    let Some(transferred) = CefRef::add_ref_from_raw(other) else {
        return false;
    };
    is_same(stored.as_ptr(), transferred.into_raw()) != 0
}

type GetRenderProcessHandlerFn =
    unsafe extern "C" fn(self_: *mut cef_app_t) -> *mut cef_render_process_handler_t;

type OnBrowserCreatedFn = unsafe extern "C" fn(
    self_: *mut cef_render_process_handler_t,
    browser: *mut cef_browser_t,
    extra_info: *mut cef_dictionary_value_t,
);

type OnBrowserDestroyedFn = unsafe extern "C" fn(
    self_: *mut cef_render_process_handler_t,
    browser: *mut cef_browser_t,
);

type OnContextCreatedFn = unsafe extern "C" fn(
    self_: *mut cef_render_process_handler_t,
    browser: *mut cef_browser_t,
    frame: *mut cef_frame_t,
    context: *mut cef_v8context_t,
);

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

unsafe extern "C" fn hooked_on_browser_created(
    self_: *mut cef_render_process_handler_t,
    browser: *mut cef_browser_t,
    extra_info: *mut cef_dictionary_value_t,
) {
    if !browser.is_null() && !extra_info.is_null() {
        if let Some(has_key) = (*extra_info).has_key {
            let key = CefUtf16::new("hexloom_main");
            if has_key(extra_info, key.as_cef_str().as_ptr()) != 0 {
                let id = (*browser).get_identifier.map(|f| f(browser)).unwrap_or(-1);
                if let Some(retained) = CefRef::add_ref_from_raw(browser) {
                    let prev = main_browser_slot()
                        .lock()
                        .ok()
                        .and_then(|mut g| g.replace(SendBrowserRef(retained)));
                    drop(prev);
                    log_info!("Renderer identified main LCU browser (id={id})");
                }
            }
        }
    }

    if let Some(orig) = lookup_instance_orig(&ORIG_ON_BROWSER_CREATED, self_ as usize) {
        let orig_fn: OnBrowserCreatedFn = std::mem::transmute(orig);
        orig_fn(self_, browser, extra_info);
    } else {
        drop(CefRef::from_raw_owned(browser));
        drop(CefRef::from_raw_owned(extra_info));
    }
}

unsafe extern "C" fn hooked_on_browser_destroyed(
    self_: *mut cef_render_process_handler_t,
    browser: *mut cef_browser_t,
) {
    if !browser.is_null() {
        let cleared = if let Ok(mut g) = main_browser_slot().lock() {
            if g.as_ref().is_some_and(|cur| is_same_browser(&cur.0, browser)) {
                g.take()
            } else {
                None
            }
        } else {
            None
        };
        drop(cleared);
    }

    if let Some(orig) = lookup_instance_orig(&ORIG_ON_BROWSER_DESTROYED, self_ as usize) {
        let orig_fn: OnBrowserDestroyedFn = std::mem::transmute(orig);
        orig_fn(self_, browser);
    } else {
        drop(CefRef::from_raw_owned(browser));
    }
}

unsafe extern "C" fn hooked_on_context_created(
    self_: *mut cef_render_process_handler_t,
    browser: *mut cef_browser_t,
    frame: *mut cef_frame_t,
    context: *mut cef_v8context_t,
) {
    let is_main_browser = !browser.is_null()
        && main_browser_slot()
            .lock()
            .ok()
            .is_some_and(|g| g.as_ref().is_some_and(|cur| is_same_browser(&cur.0, browser)));

    if is_main_browser && !frame.is_null() {
        let id = (*browser).get_identifier.map(|f| f(browser)).unwrap_or(-1);
        let is_main_frame = (*frame).is_main.map(|f| f(frame) != 0).unwrap_or(false);

        if is_main_frame {
            if let Some(get_url) = (*frame).get_url {
                let url = CefScopedStr::from_raw(get_url(frame)).to_string_lossy();
                let is_lcu_index = (url.starts_with("https://riot:")
                    || url.starts_with("https://127.0.0.1:"))
                    && url.ends_with("/index.html");
                if is_lcu_index {
                    if let Some(exec_js) = (*frame).execute_java_script {
                        let script = PRELOAD_JS.replace("__HEXLOOM_VERSION__", crate::VERSION);
                        let code = CefUtf16::new(&script);
                        let script_url = CefUtf16::new("https://plugins/__hexloom/preload.js");
                        exec_js(
                            frame,
                            code.as_cef_str().as_ptr(),
                            script_url.as_cef_str().as_ptr(),
                            1,
                        );
                        log_info!(
                            "Injected HexLoom preload.js into {} (browser_id={id})",
                            redact_url(&url)
                        );
                    }
                }
            }
        }
    }

    if let Some(orig) = lookup_instance_orig(&ORIG_ON_CONTEXT_CREATED, self_ as usize) {
        let orig_fn: OnContextCreatedFn = std::mem::transmute(orig);
        orig_fn(self_, browser, frame, context);
    } else {
        drop(CefRef::from_raw_owned(browser));
        drop(CefRef::from_raw_owned(frame));
        drop(CefRef::from_raw_owned(context));
    }
}

unsafe extern "C" fn hooked_get_render_handler(
    self_: *mut cef_app_t,
) -> *mut cef_render_process_handler_t {
    let handler = if let Some(orig) = lookup_instance_orig(&ORIG_GET_RENDER_HANDLER, self_ as usize) {
        let orig_fn: GetRenderProcessHandlerFn = std::mem::transmute(orig);
        orig_fn(self_)
    } else {
        ptr::null_mut()
    };

    if !handler.is_null() {
        record_instance_orig(
            &ORIG_ON_BROWSER_CREATED,
            handler as usize,
            (*handler).on_browser_created.map(|f| f as usize),
            hooked_on_browser_created as *const (),
        );
        (*handler).on_browser_created = Some(hooked_on_browser_created);

        record_instance_orig(
            &ORIG_ON_BROWSER_DESTROYED,
            handler as usize,
            (*handler).on_browser_destroyed.map(|f| f as usize),
            hooked_on_browser_destroyed as *const (),
        );
        (*handler).on_browser_destroyed = Some(hooked_on_browser_destroyed);

        record_instance_orig(
            &ORIG_ON_CONTEXT_CREATED,
            handler as usize,
            (*handler).on_context_created.map(|f| f as usize),
            hooked_on_context_created as *const (),
        );
        (*handler).on_context_created = Some(hooked_on_context_created);
    }

    handler
}

unsafe extern "C" fn hooked_cef_execute_process(
    args: *const cef_main_args_t,
    app: *mut cef_app_t,
    windows_sandbox_info: *mut c_void,
) -> i32 {
    if !app.is_null() {
        record_instance_orig(
            &ORIG_GET_RENDER_HANDLER,
            app as usize,
            (*app).get_render_process_handler.map(|f| f as usize),
            hooked_get_render_handler as *const (),
        );
        (*app).get_render_process_handler = Some(hooked_get_render_handler);
    }

    let orig: CefExecuteProcessFn =
        std::mem::transmute(ORIG_CEF_EXECUTE_PROCESS.load(Ordering::Acquire));
    orig(args, app, windows_sandbox_info)
}

pub unsafe fn install_hooks(api: &'static LibCefApi) -> Result<(), &'static str> {
    let orig = MinHook::create_hook(
        api.cef_execute_process,
        hooked_cef_execute_process as *mut c_void,
    )
    .map_err(|_| "MinHook::create_hook(cef_execute_process) failed")?;
    ORIG_CEF_EXECUTE_PROCESS.store(orig, Ordering::Release);

    MinHook::enable_all_hooks().map_err(|_| "MinHook::enable_all_hooks failed")?;
    Ok(())
}
