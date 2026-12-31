use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicIsize, Ordering};

use hexloom_cef_sys::{cef_browser_t, CefRef};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GetAncestor, IsWindow, SetWindowLongPtrW, GA_ROOT, GWLP_WNDPROC,
    HWND_TOPMOST, WINDOWPOS, WM_NCDESTROY, WM_WINDOWPOSCHANGING, WNDPROC,
};

use crate::config::Config;
use crate::log_info;

pub(crate) static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);

const DWMSBT_MAINWINDOW: u32 = 2;
const DWMSBT_TRANSIENTWINDOW: u32 = 3;
const DWMSBT_TABBEDWINDOW: u32 = 4;

unsafe extern "system" fn silent_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_WINDOWPOSCHANGING && lparam != 0 {
        let wp = &mut *(lparam as *mut WINDOWPOS);
        if wp.hwndInsertAfter == HWND_TOPMOST {
            wp.hwndInsertAfter = ptr::null_mut();
        }
    }

    let orig = ORIG_WNDPROC.load(Ordering::Acquire);

    if msg == WM_NCDESTROY {
        // Restore original WndProc and clear stored handle on window destruction
        if orig != 0 {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, orig);
        }
        ORIG_WNDPROC.store(0, Ordering::Release);
        MAIN_HWND.store(0, Ordering::Release);
    }

    if orig != 0 {
        let orig_proc: WNDPROC = std::mem::transmute(orig);
        CallWindowProcW(orig_proc, hwnd, msg, wparam, lparam)
    } else {
        0
    }
}

pub unsafe fn setup_main_window(browser: *mut cef_browser_t) {
    if browser.is_null() {
        return;
    }
    let Some(get_host) = (*browser).get_host else {
        return;
    };
    let Some(host) = CefRef::from_raw_owned(get_host(browser)) else {
        return;
    };
    let Some(get_hwnd) = host.get_window_handle else {
        return;
    };

    let child_hwnd = get_hwnd(host.as_ptr()) as HWND;
    if child_hwnd.is_null() {
        return;
    }
    let root_hwnd = GetAncestor(child_hwnd, GA_ROOT);
    let target = if root_hwnd.is_null() {
        child_hwnd
    } else {
        root_hwnd
    };
    let prev_hwnd = MAIN_HWND.load(Ordering::Acquire);
    if prev_hwnd == target as isize {
        return;
    }
    if prev_hwnd != 0 && IsWindow(prev_hwnd as HWND) != 0 {
        return;
    }
    if MAIN_HWND
        .compare_exchange(prev_hwnd, target as isize, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    let dark: u32 = 1;
    let _ = DwmSetWindowAttribute(
        target,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );

    let cfg = Config::get();

    let backdrop_val = match cfg.backdrop.as_str() {
        "mica" => Some(DWMSBT_MAINWINDOW),
        "acrylic" => Some(DWMSBT_TRANSIENTWINDOW),
        "tabbed" => Some(DWMSBT_TABBEDWINDOW),
        _ => None,
    };
    if let Some(val) = backdrop_val {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(target, &margins);
        let _ = DwmSetWindowAttribute(
            target,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            &val as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        log_info!("Applied Windows backdrop={} on hwnd={:p}", cfg.backdrop, target);
    }

    if cfg.silent_mode {
        let prev = SetWindowLongPtrW(
            target,
            GWLP_WNDPROC,
            silent_wndproc as *const () as usize as isize,
        );
        if prev != 0 && prev != (silent_wndproc as *const () as usize as isize) {
            ORIG_WNDPROC.store(prev, Ordering::Release);
            log_info!("Enabled silent_mode topmost guard on hwnd={:p}", target);
        }
    }
}
