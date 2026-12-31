//! Thin wrapper binding `hexloom-host` to this executable's embedded `version.dll`.

use std::path::Path;

pub use hexloom_host::{
    build_ai_prompt, copy_text_to_clipboard, ensure_data_layout, is_cdp_alive,
    is_local_fixed_drive_path, is_valid_league_dir, load_config, locate_league_clients,
    open_path_in_shell, open_url_in_shell, resolve_data_paths, restart_ux, save_config_key,
    uninstall, DetectedClient, InstallOutcome, InstallStatus, UserConfig, GITHUB_REPO_URL,
    THIRD_PARTY_NOTICES,
};

/// Embedded `version.dll` built by `hexloom-entry-version`.
pub const EMBEDDED_VERSION_DLL: &[u8] = include_bytes!("../../../dist/version.dll");

pub fn check_install_status(league_dir: &Path) -> InstallStatus {
    hexloom_host::check_install_status(league_dir, Some(EMBEDDED_VERSION_DLL))
}

pub fn install(league_dir: &Path, zh: bool) -> Result<InstallOutcome, String> {
    hexloom_host::install(league_dir, EMBEDDED_VERSION_DLL, zh)
}
