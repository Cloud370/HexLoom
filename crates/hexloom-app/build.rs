use std::env;
use std::path::PathBuf;
use std::process::Command;

fn find_windows_sdk_rc() -> Option<PathBuf> {
    // 1. Already on PATH (VS Developer Prompt / GitHub Actions windows-latest)
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    // 2. Standard Windows 10/11 SDK locations
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(rd) = std::fs::read_dir(&kits) {
        let mut versions: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        versions.sort();
        if let Some(best) = versions.pop() {
            return Some(best);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-env-changed=HEXLOOM_VERSION");
    let pkg = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let ver = env::var("HEXLOOM_VERSION")
        .ok()
        .map(|s| s.trim().trim_start_matches(['v', 'V']).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(pkg);
    println!("cargo:rustc-env=HEXLOOM_EFFECTIVE_VERSION={ver}");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let rc_path = manifest_dir.join("hexloom.rc");
    let ico_path = manifest_dir.join("../../assets/hexloom.ico");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    println!("cargo:rerun-if-changed={}", rc_path.display());
    println!("cargo:rerun-if-changed={}", ico_path.display());
    println!("cargo:rerun-if-changed=../../assets/hexloom-header-64.pargb");
    println!("cargo:rerun-if-changed=../../assets/github-32.alpha");
    let dll_path = manifest_dir.join("../../dist/version.dll");
    println!("cargo:rerun-if-changed={}", dll_path.display());
    if let Ok(dll_bytes) = std::fs::read(&dll_path) {
        let marker = format!("HEXLOOM_VER={ver}\0");
        assert!(
            dll_bytes
                .windows(marker.len())
                .any(|w| w == marker.as_bytes()),
            "dist/version.dll version mismatch: expected embedded marker 'HEXLOOM_VER={ver}'. Rebuild hexloom-entry-version first."
        );
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        let res_file = out_dir.join("hexloom_res.res");
        let rc_exe = find_windows_sdk_rc()
            .expect("Windows SDK rc.exe not found (install Windows 10/11 SDK or run in VS Dev Shell)");
        let status = Command::new(rc_exe)
            .arg("/nologo")
            .arg("/I")
            .arg(&manifest_dir)
            .arg("/fo")
            .arg(&res_file)
            .arg(&rc_path)
            .status()
            .expect("Failed to execute rc.exe");
        assert!(status.success(), "rc.exe failed to compile hexloom.rc");
        println!("cargo:rustc-link-arg={}", res_file.display());
    } else {
        let res_obj = out_dir.join("hexloom_res.o");
        let windres = if Command::new("x86_64-w64-mingw32-windres")
            .arg("--version")
            .output()
            .is_ok()
        {
            "x86_64-w64-mingw32-windres"
        } else {
            "windres"
        };
        let status = Command::new(windres)
            .arg("-I")
            .arg(&manifest_dir)
            .arg("-i")
            .arg(&rc_path)
            .arg("-o")
            .arg(&res_obj)
            .arg("-O")
            .arg("coff")
            .status()
            .unwrap_or_else(|e| panic!("Failed to execute {windres}: {e}"));
        assert!(status.success(), "{windres} failed to compile hexloom.rc");
        println!("cargo:rustc-link-arg={}", res_obj.display());
    }
}
