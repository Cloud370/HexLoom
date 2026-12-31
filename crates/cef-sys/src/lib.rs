#![allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    clippy::all
)]

use std::ffi::c_void;
use std::ops::Deref;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

include!(concat!(env!("OUT_DIR"), "/cef_bindings.rs"));

/// `cef_event_handle_t` is a C `#define MSG*` on Windows, re-exported here as a type alias.
pub type cef_event_handle_t = *mut MSG;

// ============================================================================
// Runtime-resolved libcef.dll CAPI exports (zero static dependency on libcef.dll)
// ============================================================================
pub type CefVersionInfoFn = unsafe extern "C" fn(entry: i32) -> i32;
pub type CefStringUserfreeUtf16FreeFn = unsafe extern "C" fn(str_: cef_string_userfree_utf16_t);
pub type CefDictionaryValueCreateFn = unsafe extern "C" fn() -> *mut cef_dictionary_value_t;

pub type CefInitializeFn = unsafe extern "C" fn(
    args: *const cef_main_args_t,
    settings: *const cef_settings_t,
    application: *mut cef_app_t,
    windows_sandbox_info: *mut c_void,
) -> i32;

pub type CefExecuteProcessFn = unsafe extern "C" fn(
    args: *const cef_main_args_t,
    application: *mut cef_app_t,
    windows_sandbox_info: *mut c_void,
) -> i32;

pub type CefBrowserHostCreateBrowserFn = unsafe extern "C" fn(
    window_info: *const cef_window_info_t,
    client: *mut cef_client_t,
    url: *const cef_string_t,
    settings: *const cef_browser_settings_t,
    extra_info: *mut cef_dictionary_value_t,
    request_context: *mut cef_request_context_t,
) -> i32;

pub type CefRequestContextCreateContextFn = unsafe extern "C" fn(
    settings: *const cef_request_context_settings_t,
    handler: *mut cef_request_context_handler_t,
) -> *mut cef_request_context_t;

pub type CefRegisterSchemeHandlerFactoryFn = unsafe extern "C" fn(
    scheme_name: *const cef_string_t,
    domain_name: *const cef_string_t,
    factory: *mut cef_scheme_handler_factory_t,
) -> i32;

pub struct LibCefApi {
    pub module: HMODULE,
    pub cef_version_info: CefVersionInfoFn,
    pub cef_string_userfree_utf16_free: CefStringUserfreeUtf16FreeFn,
    pub cef_dictionary_value_create: CefDictionaryValueCreateFn,
    pub cef_register_scheme_handler_factory: CefRegisterSchemeHandlerFactoryFn,
    pub cef_initialize: *mut c_void,
    pub cef_execute_process: *mut c_void,
    pub cef_browser_host_create_browser: *mut c_void,
    pub cef_request_context_create_context: *mut c_void,
}

unsafe impl Send for LibCefApi {}
unsafe impl Sync for LibCefApi {}

static LIBCEF_API: OnceLock<LibCefApi> = OnceLock::new();

unsafe fn resolve(module: HMODULE, name: &[u8]) -> Option<*mut c_void> {
    let p = GetProcAddress(module, name.as_ptr())?;
    Some(p as *mut c_void)
}

impl LibCefApi {
    /// Resolve libcef.dll symbols from the already-loaded module in this process.
    /// Does NOT permanently cache transient lookup failures.
    pub fn get() -> Option<&'static Self> {
        if let Some(api) = LIBCEF_API.get() {
            return Some(api);
        }
        let resolved = unsafe {
            let module = GetModuleHandleA(b"libcef.dll\0".as_ptr());
            if module.is_null() {
                return None;
            }
            let cef_version_info: CefVersionInfoFn =
                std::mem::transmute(resolve(module, b"cef_version_info\0")?);
            let cef_string_userfree_utf16_free: CefStringUserfreeUtf16FreeFn =
                std::mem::transmute(resolve(module, b"cef_string_userfree_utf16_free\0")?);
            let cef_dictionary_value_create: CefDictionaryValueCreateFn =
                std::mem::transmute(resolve(module, b"cef_dictionary_value_create\0")?);
            let cef_register_scheme_handler_factory: CefRegisterSchemeHandlerFactoryFn =
                std::mem::transmute(resolve(module, b"cef_register_scheme_handler_factory\0")?);
            let cef_initialize = resolve(module, b"cef_initialize\0")?;
            let cef_execute_process = resolve(module, b"cef_execute_process\0")?;
            let cef_browser_host_create_browser =
                resolve(module, b"cef_browser_host_create_browser\0")?;
            let cef_request_context_create_context =
                resolve(module, b"cef_request_context_create_context\0")?;

            Self {
                module,
                cef_version_info,
                cef_string_userfree_utf16_free,
                cef_dictionary_value_create,
                cef_register_scheme_handler_factory,
                cef_initialize,
                cef_execute_process,
                cef_browser_host_create_browser,
                cef_request_context_create_context,
            }
        };
        let _ = LIBCEF_API.set(resolved);
        LIBCEF_API.get()
    }

    pub fn major_version(&self) -> i32 {
        unsafe { (self.cef_version_info)(0) }
    }

    pub fn full_version_string(&self) -> String {
        unsafe {
            let maj = (self.cef_version_info)(0);
            let min = (self.cef_version_info)(1);
            let pat = (self.cef_version_info)(2);
            let chr_maj = (self.cef_version_info)(4);
            let chr_bld = (self.cef_version_info)(6);
            let chr_pat = (self.cef_version_info)(7);
            format!("{maj}.{min}.{pat} (Chromium {chr_maj}.0.{chr_bld}.{chr_pat})")
        }
    }
}

// ============================================================================
// Safe UTF-16 CEF String Helpers
// ============================================================================
/// Convert a valid `cef_string_t` pointer to an owned Rust `String`.
///
/// # Safety
/// `s` must either be null or point to a valid `cef_string_t` whose `str_` buffer
/// is valid for `length` UTF-16 code units.
pub unsafe fn cef_str_to_string(s: *const cef_string_t) -> String {
    if s.is_null() {
        return String::new();
    }
    let r = &*s;
    if r.str_.is_null() || r.length == 0 {
        return String::new();
    }
    let slice = std::slice::from_raw_parts(r.str_, r.length);
    String::from_utf16_lossy(slice)
}

/// Owned UTF-16 string that can be passed to CEF as a borrowed `cef_string_t`,
/// or transferred into a CEF struct with a proper destructor (`into_raw_owned`).
pub struct CefUtf16 {
    buf: Vec<u16>,
}

/// Borrowed view of a `CefUtf16` tied to its lifetime so Rust's borrow checker
/// statically prevents dangling `cef_string_t` pointers from temporaries.
pub struct CefStrRef<'a> {
    raw: cef_string_t,
    _marker: std::marker::PhantomData<&'a [u16]>,
}

impl<'a> CefStrRef<'a> {
    pub fn as_ptr(&self) -> *const cef_string_t {
        &self.raw
    }
}

impl<'a> Deref for CefStrRef<'a> {
    type Target = cef_string_t;
    fn deref(&self) -> &Self::Target {
        &self.raw
    }
}

impl CefUtf16 {
    pub fn new(s: &str) -> Self {
        Self {
            buf: s.encode_utf16().collect(),
        }
    }

    pub fn as_cef_str(&self) -> CefStrRef<'_> {
        CefStrRef {
            raw: cef_string_t {
                str_: if self.buf.is_empty() {
                    ptr::null_mut()
                } else {
                    self.buf.as_ptr() as *mut u16
                },
                length: self.buf.len(),
                dtor: None,
            },
            _marker: std::marker::PhantomData,
        }
    }

    /// Transfer ownership to a `cef_string_t` whose `dtor` frees the Rust allocation
    /// when CEF clears the struct (e.g. `cef_window_info_t::window_name`).
    pub fn into_cef_owned(self) -> cef_string_t {
        unsafe extern "C" fn free_boxed_u16(ptr: *mut u16) {
            if ptr.is_null() {
                return;
            }
            // Length header stored in one usize immediately before the string data.
            let header = (ptr as *mut usize).sub(1);
            let total_u16 = *header;
            let layout = std::alloc::Layout::from_size_align_unchecked(
                std::mem::size_of::<usize>() + total_u16 * std::mem::size_of::<u16>(),
                std::mem::align_of::<usize>(),
            );
            std::alloc::dealloc(header as *mut u8, layout);
        }

        let len = self.buf.len();
        if len == 0 {
            return cef_string_t::default();
        }
        unsafe {
            let layout = std::alloc::Layout::from_size_align_unchecked(
                std::mem::size_of::<usize>() + len * std::mem::size_of::<u16>(),
                std::mem::align_of::<usize>(),
            );
            let raw = std::alloc::alloc(layout);
            if raw.is_null() {
                return cef_string_t::default();
            }
            *(raw as *mut usize) = len;
            let str_ptr = (raw as *mut usize).add(1) as *mut u16;
            ptr::copy_nonoverlapping(self.buf.as_ptr(), str_ptr, len);
            cef_string_t {
                str_: str_ptr,
                length: len,
                dtor: Some(free_boxed_u16),
            }
        }
    }
}

/// RAII wrapper for `cef_string_userfree_t` returned by CEF getters.
pub struct CefScopedStr {
    raw: cef_string_userfree_t,
}

impl CefScopedStr {
    /// Take ownership of a `cef_string_userfree_t` returned by a CEF getter.
    ///
    /// # Safety
    /// `raw` must be null or a unique, unfreed pointer returned by CEF.
    pub unsafe fn from_raw(raw: cef_string_userfree_t) -> Self {
        Self { raw }
    }

    pub fn to_string_lossy(&self) -> String {
        unsafe { cef_str_to_string(self.raw) }
    }
}

impl Drop for CefScopedStr {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            if let Some(api) = LibCefApi::get() {
                unsafe { (api.cef_string_userfree_utf16_free)(self.raw) };
            }
            self.raw = ptr::null_mut();
        }
    }
}

// ============================================================================
// RAII Smart Pointer for CEF Ref-Counted Objects (prevents leaks!)
// ============================================================================
pub trait HasCefBase {
    fn cef_base(&self) -> &cef_base_ref_counted_t;
    fn cef_base_mut(&mut self) -> &mut cef_base_ref_counted_t;
}

macro_rules! impl_has_cef_base {
    ($($ty:ty),* $(,)?) => {
        $(
            impl HasCefBase for $ty {
                #[inline]
                fn cef_base(&self) -> &cef_base_ref_counted_t {
                    &self.base
                }
                #[inline]
                fn cef_base_mut(&mut self) -> &mut cef_base_ref_counted_t {
                    &mut self.base
                }
            }
        )*
    };
}

impl_has_cef_base!(
    cef_browser_t,
    cef_browser_host_t,
    cef_frame_t,
    cef_client_t,
    cef_command_line_t,
    cef_life_span_handler_t,
    cef_keyboard_handler_t,
    cef_render_process_handler_t,
    cef_scheme_handler_factory_t,
    cef_resource_handler_t,
    cef_request_t,
    cef_response_t,
    cef_callback_t,
    cef_resource_skip_callback_t,
    cef_resource_read_callback_t,
    cef_v8context_t,
    cef_dictionary_value_t,
);

impl HasCefBase for cef_request_context_t {
    #[inline]
    fn cef_base(&self) -> &cef_base_ref_counted_t {
        &self.base.base
    }
    #[inline]
    fn cef_base_mut(&mut self) -> &mut cef_base_ref_counted_t {
        &mut self.base.base
    }
}

/// Owning RAII reference to a CEF object returned with an existing refcount (e.g., `get_host`).
pub struct CefRef<T: HasCefBase> {
    ptr: NonNull<T>,
}

impl<T: HasCefBase> CefRef<T> {
    /// Take ownership of a transferred reference from CEF (does NOT call `add_ref`;
    /// calls `release` on Drop).
    pub unsafe fn from_raw_owned(ptr: *mut T) -> Option<Self> {
        NonNull::new(ptr).map(|ptr| Self { ptr })
    }

    /// Retain an independent reference to a CEF object by calling `add_ref`
    /// (calls `release` on Drop). Returns `None` if `add_ref` is missing.
    pub unsafe fn add_ref_from_raw(ptr: *mut T) -> Option<Self> {
        let nn = NonNull::new(ptr)?;
        let base =
            nn.as_ref().cef_base() as *const cef_base_ref_counted_t as *mut cef_base_ref_counted_t;
        let add_ref = (*base).add_ref?;
        add_ref(base);
        Some(Self { ptr: nn })
    }

    pub fn as_ptr(&self) -> *mut T {
        self.ptr.as_ptr()
    }

    /// Consume the RAII handle and transfer its reference directly to CEF without releasing.
    pub fn into_raw(self) -> *mut T {
        let ptr = self.ptr.as_ptr();
        std::mem::forget(self);
        ptr
    }
}

impl<T: HasCefBase> Deref for CefRef<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { self.ptr.as_ref() }
    }
}

impl<T: HasCefBase> Drop for CefRef<T> {
    fn drop(&mut self) {
        unsafe {
            let base = self.ptr.as_ref().cef_base() as *const cef_base_ref_counted_t
                as *mut cef_base_ref_counted_t;
            if let Some(release) = (*base).release {
                release(base);
            }
        }
    }
}

// ============================================================================
// Generic Heap-Allocated CEF CAPI Object Implementing RefCounting
// ============================================================================
#[repr(C)]
pub struct CefObject<Raw, State> {
    pub raw: Raw,
    ref_count: AtomicUsize,
    pub state: State,
}

impl<Raw: HasCefBase, State> CefObject<Raw, State> {
    /// Allocate a CEF CAPI object with initial refcount = 1.
    /// Ownership is transferred to CEF (CEF calls `release` to free it).
    pub fn into_raw(mut raw: Raw, state: State) -> *mut Raw {
        let base = raw.cef_base_mut();
        base.size = std::mem::size_of::<Raw>();
        base.add_ref = Some(Self::add_ref);
        base.release = Some(Self::release);
        base.has_one_ref = Some(Self::has_one_ref);
        base.has_at_least_one_ref = Some(Self::has_at_least_one_ref);

        let boxed = Box::new(Self {
            raw,
            ref_count: AtomicUsize::new(1),
            state,
        });
        Box::into_raw(boxed) as *mut Raw
    }

    pub unsafe fn from_raw<'a>(raw: *mut Raw) -> &'a Self {
        &*(raw as *const Self)
    }

    unsafe extern "C" fn add_ref(self_: *mut cef_base_ref_counted_t) {
        let obj = &*(self_ as *const Self);
        obj.ref_count.fetch_add(1, Ordering::Relaxed);
    }

    unsafe extern "C" fn release(self_: *mut cef_base_ref_counted_t) -> i32 {
        let obj = &*(self_ as *const Self);
        if obj.ref_count.fetch_sub(1, Ordering::AcqRel) == 1 {
            drop(Box::from_raw(self_ as *mut Self));
            1
        } else {
            0
        }
    }

    unsafe extern "C" fn has_one_ref(self_: *mut cef_base_ref_counted_t) -> i32 {
        let obj = &*(self_ as *const Self);
        i32::from(obj.ref_count.load(Ordering::Acquire) == 1)
    }

    unsafe extern "C" fn has_at_least_one_ref(self_: *mut cef_base_ref_counted_t) -> i32 {
        let obj = &*(self_ as *const Self);
        i32::from(obj.ref_count.load(Ordering::Acquire) > 0)
    }
}
