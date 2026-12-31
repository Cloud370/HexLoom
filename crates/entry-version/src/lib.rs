use std::arch::global_asm;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    DisableThreadLibraryCalls, GetProcAddress, LoadLibraryW,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

/// Embedded marker so `hexloom.exe` can reliably distinguish HexLoom's own `version.dll`
/// from any unrelated third-party proxy DLL without exporting extra PE symbols.
#[used]
static HEXLOOM_BINARY_MARKER: &[u8] = b"HEXLOOM_VERSION_PROXY_V1\0";

static REAL_VERSION_MOD: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static REAL_PROCS: [AtomicUsize; 17] = [const { AtomicUsize::new(0) }; 17];

const EXPORT_NAMES: [&[u8]; 17] = [
    b"GetFileVersionInfoA\0",
    b"GetFileVersionInfoByHandle\0",
    b"GetFileVersionInfoExA\0",
    b"GetFileVersionInfoExW\0",
    b"GetFileVersionInfoSizeA\0",
    b"GetFileVersionInfoSizeExA\0",
    b"GetFileVersionInfoSizeExW\0",
    b"GetFileVersionInfoSizeW\0",
    b"GetFileVersionInfoW\0",
    b"VerFindFileA\0",
    b"VerFindFileW\0",
    b"VerInstallFileA\0",
    b"VerInstallFileW\0",
    b"VerLanguageNameA\0",
    b"VerLanguageNameW\0",
    b"VerQueryValueA\0",
    b"VerQueryValueW\0",
];

unsafe extern "C" fn resolve_real_proc(index: usize) -> usize {
    let cached = REAL_PROCS[index].load(Ordering::Acquire);
    if cached != 0 {
        return cached;
    }

    let mut module = REAL_VERSION_MOD.load(Ordering::Acquire);
    if module.is_null() {
        let mut sys_dir = [0u16; 1024];
        let len = GetSystemDirectoryW(sys_dir.as_mut_ptr(), (sys_dir.len() - 32) as u32) as usize;
        if len > 0 {
            const SUFFIX: &[u8] = b"\\version.dll\0";
            for (i, &b) in SUFFIX.iter().enumerate() {
                sys_dir[len + i] = b as u16;
            }
            let loaded = LoadLibraryW(sys_dir.as_ptr());
            if !loaded.is_null() {
                let _ = REAL_VERSION_MOD.compare_exchange(
                    ptr::null_mut(),
                    loaded,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                module = REAL_VERSION_MOD.load(Ordering::Acquire);
            }
        }
    }

    if module.is_null() {
        return 0;
    }

    let proc = GetProcAddress(module as HMODULE, EXPORT_NAMES[index].as_ptr())
        .map(|f| f as usize)
        .unwrap_or(0);
    REAL_PROCS[index].store(proc, Ordering::Release);
    proc
}

macro_rules! define_proxy_stub {
    ($name:ident, $idx:literal) => {
        global_asm!(
            concat!(
                ".globl ", stringify!($name), "\n",
                stringify!($name), ":\n",
                "    mov rax, qword ptr [rip + {procs} + ", stringify!($idx), " * 8]\n",
                "    test rax, rax\n",
                "    jz 2f\n",
                "    jmp rax\n",
                "2:\n",
                "    push rcx\n",
                "    push rdx\n",
                "    push r8\n",
                "    push r9\n",
                "    sub rsp, 40\n",
                "    mov rcx, ", stringify!($idx), "\n",
                "    call {resolver}\n",
                "    add rsp, 40\n",
                "    pop r9\n",
                "    pop r8\n",
                "    pop rdx\n",
                "    pop rcx\n",
                "    test rax, rax\n",
                "    jz 3f\n",
                "    jmp rax\n",
                "3:\n",
                "    xor eax, eax\n",
                "    ret\n",
            ),
            procs = sym REAL_PROCS,
            resolver = sym resolve_real_proc,
        );
    };
}

define_proxy_stub!(GetFileVersionInfoA, 0);
define_proxy_stub!(GetFileVersionInfoByHandle, 1);
define_proxy_stub!(GetFileVersionInfoExA, 2);
define_proxy_stub!(GetFileVersionInfoExW, 3);
define_proxy_stub!(GetFileVersionInfoSizeA, 4);
define_proxy_stub!(GetFileVersionInfoSizeExA, 5);
define_proxy_stub!(GetFileVersionInfoSizeExW, 6);
define_proxy_stub!(GetFileVersionInfoSizeW, 7);
define_proxy_stub!(GetFileVersionInfoW, 8);
define_proxy_stub!(VerFindFileA, 9);
define_proxy_stub!(VerFindFileW, 10);
define_proxy_stub!(VerInstallFileA, 11);
define_proxy_stub!(VerInstallFileW, 12);
define_proxy_stub!(VerLanguageNameA, 13);
define_proxy_stub!(VerLanguageNameW, 14);
define_proxy_stub!(VerQueryValueA, 15);
define_proxy_stub!(VerQueryValueW, 16);

#[no_mangle]
unsafe extern "system" fn DllMain(
    hinst_dll: HMODULE,
    fdw_reason: u32,
    _lpv_reserved: *mut c_void,
) -> i32 {
    if fdw_reason == DLL_PROCESS_ATTACH {
        DisableThreadLibraryCalls(hinst_dll);
        hexloom_core::on_process_attach(hinst_dll as *mut c_void);
    }
    1
}
