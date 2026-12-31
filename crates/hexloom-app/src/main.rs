#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gdip;
mod gui;
mod import;
mod ops;

pub(crate) const APP_VERSION: &str = env!("HEXLOOM_EFFECTIVE_VERSION");

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::ptr;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_UNKNOWN};
use windows_sys::Win32::System::Console::{
    AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
};

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        gui::run_gui();
        return;
    }

    unsafe {
        let stdout_handle = GetStdHandle(STD_OUTPUT_HANDLE);
        let has_redirected_stdout = !stdout_handle.is_null()
            && stdout_handle != INVALID_HANDLE_VALUE
            && GetFileType(stdout_handle) != FILE_TYPE_UNKNOWN;
        if !has_redirected_stdout {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }

    let cfg = ops::load_config();
    let cmd = args[0].as_str();
    let target_dir = || {
        if let Some(dir) = args.get(1).filter(|a| !a.starts_with('-')) {
            let path = PathBuf::from(dir);
            let Some(client) = ops::resolve_league_dir(&path) else {
                eprintln!("No valid League client found at {}.", path.display());
                std::process::exit(1);
            };
            return Some(client);
        }
        match ops::detect_league_client() {
            ops::ClientSelection::Found(client) => Some(client.path),
            ops::ClientSelection::Missing => None,
            ops::ClientSelection::Ambiguous => {
                eprintln!(
                    "Multiple League clients found. Run hexloom status, then pass a directory to hexloom {cmd} <dir>."
                );
                std::process::exit(1);
            }
        }
    };

    match cmd {
        "status" => {
            let as_json = args.iter().skip(1).any(|a| a == "--json");
            let (plugins, conf, log, skill) = ops::resolve_data_paths(&cfg);
            let clients = ops::locate_league_clients();
            let cdp_alive = ops::is_cdp_alive(cfg.cdp_port);

            if as_json {
                let mut client_objs = Vec::with_capacity(clients.len());
                for c in &clients {
                    let st = ops::check_install_status(&c.path);
                    client_objs.push(format!(
                        "{{\"path\":{},\"status\":{},\"source\":{},\"running\":{}}}",
                        json_escape(&c.path.to_string_lossy()),
                        json_escape(st.as_code()),
                        json_escape(c.source_en),
                        c.running
                    ));
                }
                let _ = writeln!(
                    io::stdout(),
                    "{{\"version\":{},\"config\":{},\"plugins\":{},\"skill\":{},\"log\":{},\"cdp\":{{\"port\":{},\"enabled\":{},\"alive\":{}}},\"clients\":[{}]}}",
                    json_escape(APP_VERSION),
                    json_escape(&conf.to_string_lossy()),
                    json_escape(&plugins.to_string_lossy()),
                    json_escape(&skill.to_string_lossy()),
                    json_escape(&log.to_string_lossy()),
                    cfg.cdp_port,
                    cfg.cdp_port > 0,
                    cdp_alive,
                    client_objs.join(",")
                );
                return;
            }

            println!("HexLoom v{APP_VERSION}");
            println!("Config  : {}", conf.display());
            println!("Plugins : {}", plugins.display());
            println!("Skill   : {}", skill.display());
            println!("Log     : {}", log.display());
            println!(
                "CDP     : {}",
                if cfg.cdp_port == 0 {
                    "disabled".into()
                } else if cdp_alive {
                    format!("ONLINE (127.0.0.1:{})", cfg.cdp_port)
                } else {
                    format!("waiting (port {})", cfg.cdp_port)
                }
            );
            if clients.is_empty() {
                println!("League  : (not auto-detected)");
            } else {
                for c in clients {
                    let st = match ops::check_install_status(&c.path) {
                        ops::InstallStatus::InstalledCurrent => "ON (current)",
                        ops::InstallStatus::InstalledOutdated => "ON (outdated)",
                        ops::InstallStatus::NotInstalled => "OFF",
                        ops::InstallStatus::ForeignDll => "CONFLICT (foreign version.dll)",
                        ops::InstallStatus::Unreadable => "UNREADABLE",
                    };
                    let run = if c.running { ", running" } else { "" };
                    println!(
                        "League  : {}  [{}; {}{}]",
                        c.path.display(),
                        st,
                        c.source_en,
                        run
                    );
                }
            }
        }
        "install" => {
            let Some(dir) = target_dir() else {
                eprintln!(
                    "Error: LeagueClient directory not found. Pass path: hexloom install <path>"
                );
                std::process::exit(1);
            };
            match ops::install(&dir, false) {
                Ok(outcome) => {
                    if outcome.partial_warning {
                        eprintln!("[WARN] {}: {}", dir.display(), outcome.message);
                    } else {
                        println!("[OK] {}: {}", dir.display(), outcome.message);
                    }
                }
                Err(e) => {
                    eprintln!("[ERR] {e}");
                    std::process::exit(1);
                }
            }
        }
        "uninstall" => {
            let Some(dir) = target_dir() else {
                eprintln!(
                    "Error: LeagueClient directory not found. Pass path: hexloom uninstall <path>"
                );
                std::process::exit(1);
            };
            match ops::uninstall(&dir, false) {
                Ok(msg) => println!("[OK] {}: {msg}", dir.display()),
                Err(e) => {
                    eprintln!("[ERR] {e}");
                    std::process::exit(1);
                }
            }
        }
        "open-plugins" => match ops::ensure_data_layout() {
            Ok((plugins, _, _, _)) => {
                if let Err(e) = ops::open_path_in_shell(&plugins) {
                    eprintln!("[ERR] {e}");
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("[ERR] {e}");
                std::process::exit(1);
            }
        },
        "copy-prompt" => match ops::build_ai_prompt(&cfg) {
            Ok(prompt) => match ops::copy_text_to_clipboard(ptr::null_mut(), &prompt) {
                Ok(()) => println!("[OK] AI prompt copied to clipboard."),
                Err(e) => {
                    eprintln!("[ERR] {e}");
                    std::process::exit(1);
                }
            },
            Err(e) => {
                eprintln!("[ERR] {e}");
                std::process::exit(1);
            }
        },
        "restart-ux" => match ops::restart_ux(target_dir().as_deref(), Some(cfg.cdp_port), false) {
            Ok(msg) => println!("[OK] {msg}"),
            Err(e) => {
                eprintln!("[ERR] {e}");
                std::process::exit(1);
            }
        },
        "licenses" | "--licenses" => {
            let _ = io::stdout().write_all(ops::THIRD_PARTY_NOTICES.as_bytes());
        }
        "export-skill" => match ops::ensure_data_layout() {
            Ok((_, _, _, skill)) => println!("[OK] Skill synced to {}", skill.display()),
            Err(e) => {
                eprintln!("[ERR] {e}");
                std::process::exit(1);
            }
        },
        "-h" | "--help" | "help" => {
            println!("HexLoom — AI-Native Minimal CEF Runtime for League Client");
            println!("Usage:");
            println!("  hexloom                  Launch minimalist native Windows GUI");
            println!("  hexloom status [--json]  Show detected client, install & CDP status");
            println!("  hexloom install [dir]    Install embedded version.dll & sync Skill");
            println!("  hexloom uninstall [dir]  Remove HexLoom version.dll cleanly");
            println!("  hexloom restart-ux [dir] Restart only League Client UX (keeps login)");
            println!("  hexloom open-plugins     Open the plugins folder");
            println!("  hexloom copy-prompt      Copy AI agent onboarding prompt to clipboard");
            println!("  hexloom export-skill     Sync bundled Skill & CDP scripts");
            println!("  hexloom licenses         Show third-party open-source license notices");
        }
        other => {
            eprintln!("Unknown command: {other}");
            eprintln!("Run `hexloom --help` for usage.");
            std::process::exit(1);
        }
    }
}
