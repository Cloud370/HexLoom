//! The loader, management panel and desktop importer share the same entry rules.
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT};

pub fn regular(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

pub fn is_css(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("css"))
}

pub fn standalone(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            ["js", "mjs", "css"]
                .iter()
                .any(|s| ext.eq_ignore_ascii_case(s))
        })
}

pub struct Plugin {
    pub name: String,
    pub entries: Vec<PathBuf>,
}

impl Plugin {
    pub fn inspect(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_owned();
        let id = name.strip_prefix(['.', '_']).unwrap_or(&name);
        if id.is_empty() || id.starts_with(['.', '_']) || id.ends_with([' ', '.']) {
            return None;
        }
        let meta = path.symlink_metadata().ok()?;
        if !regular(&meta) {
            return None;
        }
        let entries = if meta.is_dir() {
            [
                "preload.js",
                "index.js",
                "theme.css",
                "style.css",
                "index.css",
            ]
            .iter()
            .map(|file| path.join(file))
            .filter(|p| {
                p.symlink_metadata()
                    .is_ok_and(|m| m.is_file() && regular(&m))
            })
            .collect::<Vec<_>>()
        } else if meta.is_file() && standalone(Path::new(id)) {
            vec![path.to_owned()]
        } else {
            return None;
        };
        (!entries.is_empty()).then_some(Self { name, entries })
    }

    pub fn id(&self) -> &str {
        self.name.strip_prefix(['.', '_']).unwrap_or(&self.name)
    }

    pub fn has_script(&self) -> bool {
        self.entries.iter().any(|path| !is_css(path))
    }

    pub fn enabled(&self) -> bool {
        self.name == self.id()
    }

    // Only the management view reads the header. Never read source on a polling tick.
    pub fn header(&self) -> Header {
        let mut bytes = Vec::new();
        if let Ok(file) = File::open(&self.entries[0]) {
            let _ = file.take(4096).read_to_end(&mut bytes);
        }
        let mut header = Header::default();
        for line in String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .lines()
        {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some(comment) = line.strip_prefix("//").or_else(|| line.strip_prefix("/*")) else {
                break;
            };
            let comment = comment.trim_end_matches("*/").trim();
            if let Some((key, text)) = comment.split_once(char::is_whitespace) {
                let field = match key {
                    "@name" => &mut header.name,
                    "@description" => &mut header.description,
                    "@version" => &mut header.version,
                    _ => continue,
                };
                *field = text.trim().chars().take(200).collect();
            }
        }
        header
    }
}

#[derive(Default)]
pub struct Header {
    pub name: String,
    pub description: String,
    pub version: String,
}

pub fn discover(root: &Path, include_disabled: bool) -> io::Result<impl Iterator<Item = Plugin>> {
    Ok(fs::read_dir(root)?.flatten().filter_map(move |entry| {
        if !include_disabled && entry.file_name().to_str()?.starts_with(['.', '_']) {
            return None;
        }
        Plugin::inspect(&entry.path())
    }))
}

// Unlike std::fs::rename on Windows this never replaces an existing destination.
pub fn move_new(source: &Path, dest: &Path) -> io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileExW(wide(source).as_ptr(), wide(dest).as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn set_enabled(root: &Path, name: &str, enabled: bool) -> io::Result<()> {
    // Resolve only a currently listed item. The renderer never supplies a filesystem path.
    let plugin = discover(root, true)?
        .find(|p| p.name == name && p.enabled() != enabled)
        .ok_or(io::ErrorKind::NotFound)?;
    let target = if enabled {
        plugin.id().to_owned()
    } else {
        format!(".{name}")
    };
    move_new(&root.join(&plugin.name), &root.join(target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_uses_the_same_entries_as_the_loader() {
        let root = std::env::temp_dir().join(format!("hl-plugins-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("示例")).unwrap();
        fs::write(
            root.join("示例/index.js"),
            "// @name 展示\n// @version 1.0\n",
        )
        .unwrap();
        fs::write(root.join("示例/style.css"), "").unwrap();
        fs::write(root.join("_test.MJS"), "").unwrap();
        fs::write(root.join(".theme.css"), "/* @description A theme */").unwrap();
        fs::write(root.join("README.md"), "").unwrap();
        assert_eq!(discover(&root, true).unwrap().count(), 3);
        let p = discover(&root, false).unwrap().next().unwrap();
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.header().name, "展示");
        assert_eq!(p.header().version, "1.0");
        assert_eq!(
            Plugin::inspect(&root.join(".theme.css"))
                .unwrap()
                .header()
                .description,
            "A theme"
        );
        set_enabled(&root, "示例", false).unwrap();
        assert_eq!(discover(&root, false).unwrap().count(), 0);
        set_enabled(&root, ".示例", true).unwrap();
        set_enabled(&root, "_test.MJS", true).unwrap();
        fs::write(root.join("theme.css"), "keep").unwrap();
        for name in [".theme.css", "../test.js", "README.md", "_test.MJS"] {
            assert!(set_enabled(&root, name, true).is_err());
        }
        assert!(set_enabled(&root, "README.md", false).is_err());
        assert_eq!(fs::read_to_string(root.join("theme.css")).unwrap(), "keep");
        fs::remove_dir_all(root).unwrap();
    }
}
