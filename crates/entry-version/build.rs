fn main() {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let def_path = format!("{manifest_dir}/version.def");
    println!("cargo:rerun-if-changed={def_path}");

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        // MSVC link.exe strictly exports only the 17 symbols listed in version.def.
        println!("cargo:rustc-cdylib-link-arg=/DEF:{def_path}");
    } else {
        println!("cargo:rustc-cdylib-link-arg={def_path}");
        println!("cargo:rustc-cdylib-link-arg=-Wl,--exclude-symbols,DllMain");
    }
}
