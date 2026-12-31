use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=HEXLOOM_VERSION");
    let pkg = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let ver = env::var("HEXLOOM_VERSION")
        .ok()
        .map(|s| s.trim().trim_start_matches(['v', 'V']).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(pkg);
    println!("cargo:rustc-env=HEXLOOM_EFFECTIVE_VERSION={ver}");
}
