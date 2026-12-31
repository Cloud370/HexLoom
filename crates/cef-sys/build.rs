use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn detect_clang_resource_include() -> Option<PathBuf> {
    // 1. Ask `clang -print-resource-dir` (works on Ubuntu 22.04/24.04, Debian, Fedora, Arch)
    for bin in ["clang", "clang-19", "clang-18", "clang-17"] {
        if let Ok(out) = Command::new(bin).arg("-print-resource-dir").output() {
            if out.status.success() {
                let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()).join("include");
                if dir.is_dir() {
                    return Some(dir);
                }
            }
        }
    }

    // 2. Derive from LIBCLANG_PATH (e.g. /usr/lib/llvm-19/lib -> /usr/lib/llvm-19/lib/clang/*/include)
    if let Ok(libclang) = env::var("LIBCLANG_PATH") {
        let clang_root = PathBuf::from(libclang).join("clang");
        if let Ok(rd) = std::fs::read_dir(&clang_root) {
            for entry in rd.flatten() {
                let inc = entry.path().join("include");
                if inc.is_dir() {
                    return Some(inc);
                }
            }
        }
    }

    // 3. Fallback scan of /usr/lib/llvm-*/lib/clang/*/include
    if let Ok(rd) = std::fs::read_dir("/usr/lib") {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for entry in rd.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("llvm-") {
                let clang_root = entry.path().join("lib/clang");
                if let Ok(ver_rd) = std::fs::read_dir(&clang_root) {
                    for v in ver_rd.flatten() {
                        let inc = v.path().join("include");
                        if inc.is_dir() {
                            candidates.push(inc);
                        }
                    }
                }
            }
        }
        candidates.sort();
        if let Some(best) = candidates.pop() {
            return Some(best);
        }
    }

    None
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let cef_dir = manifest_dir.join("../../third_party/cef");
    let wrapper = manifest_dir.join("wrapper.h");

    println!("cargo:rerun-if-changed={}", wrapper.display());
    println!(
        "cargo:rerun-if-changed={}",
        cef_dir.join("include/cef_version.h").display()
    );

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    let mut builder = bindgen::Builder::default()
        .header(wrapper.to_string_lossy())
        .clang_arg(format!("-I{}", cef_dir.display()))
        // Only generate types & constants: we resolve libcef.dll symbols dynamically
        // at runtime so entry DLLs never statically depend on libcef.dll.
        .ignore_functions()
        .allowlist_type("cef_.*")
        .allowlist_type("_cef_.*")
        .allowlist_var("CEF_VERSION_.*")
        .allowlist_var("CHROME_VERSION_.*")
        .allowlist_var("ERR_.*")
        .allowlist_var("EVENTFLAG_.*")
        .allowlist_var("KEYEVENT_.*")
        .allowlist_var("PID_.*")
        .allowlist_var("RT_.*")
        .allowlist_var("V8_PROPERTY_ATTRIBUTE_.*")
        .allowlist_var("VTYPE_.*")
        .prepend_enum_name(false)
        .derive_default(true)
        .derive_debug(false)
        .layout_tests(false)
        .generate_comments(false);

    if target_os == "windows" && target_env == "msvc" {
        builder = builder.clang_arg("--target=x86_64-pc-windows-msvc");
    } else if target_os == "windows" {
        builder = builder
            .clang_arg("--target=x86_64-w64-mingw32")
            .clang_arg("-D__MINGW64__");
        if let Some(res_inc) = detect_clang_resource_include() {
            builder = builder.clang_arg(format!("-isystem{}", res_inc.display()));
        }
        let mingw_inc = Path::new("/usr/x86_64-w64-mingw32/include");
        if mingw_inc.is_dir() {
            builder = builder.clang_arg(format!("-isystem{}", mingw_inc.display()));
        }
    }

    let bindings = builder
        .generate()
        .expect("Failed to generate CEF CAPI bindings via bindgen");

    let out_path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("cef_bindings.rs");
    bindings
        .write_to_file(&out_path)
        .expect("Failed to write cef_bindings.rs");
}
