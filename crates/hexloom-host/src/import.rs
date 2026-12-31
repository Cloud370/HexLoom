//! Stage a drop under a hidden directory. Only confirmed projects enter the plugin list.
use crate::plugins::{self, Plugin};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 2048;
pub(crate) const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_DEPTH: usize = 24;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(crate) fn valid_part(s: &str) -> bool {
    let base = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !s.is_empty()
        && !s.ends_with(['.', ' '])
        && !s.contains(['/', '\\', ':', '"', '<', '>', '|', '?', '*'])
        && !s.chars().any(char::is_control)
        && !matches!(
            base.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        )
        && !((base.starts_with("COM") || base.starts_with("LPT"))
            && base.chars().count() == 4
            && base.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c)))
}

struct Budget {
    entries: usize,
    bytes: u64,
}

impl Budget {
    fn count(&mut self, depth: usize) -> io::Result<()> {
        if self.entries == 0 || depth > MAX_DEPTH {
            return Err(invalid());
        }
        self.entries -= 1;
        Ok(())
    }

    fn write(&mut self, path: &Path, reader: impl Read, size: u64) -> io::Result<()> {
        if size > self.bytes {
            return Err(invalid());
        }
        let mut out = File::create_new(path)?;
        let actual = io::copy(&mut reader.take(size + 1), &mut out)?;
        if actual != size {
            return Err(invalid());
        }
        self.bytes -= actual;
        Ok(())
    }

    fn copy(&mut self, src: &Path, dst: &Path, depth: usize) -> io::Result<()> {
        self.count(depth)?;
        let meta = src.symlink_metadata()?;
        if !plugins::regular(&meta) {
            return Err(invalid());
        }
        if meta.is_dir() {
            fs::create_dir(dst)?;
            for entry in fs::read_dir(src)? {
                let entry = entry?;
                self.copy(&entry.path(), &dst.join(entry.file_name()), depth + 1)?;
            }
            Ok(())
        } else if meta.is_file() {
            self.write(dst, File::open(src)?, meta.len())
        } else {
            Err(invalid())
        }
    }

    fn extract(&mut self, src: &Path, dst: &Path) -> io::Result<()> {
        let file = File::open(src)?;
        if file.metadata()?.len() > MAX_BYTES {
            return Err(invalid());
        }
        self.unpack(file, dst)
    }

    fn unpack(&mut self, file: impl Read + io::Seek, dst: &Path) -> io::Result<()> {
        let mut zip = zip::ZipArchive::new(file)?;
        if zip.len() > self.entries {
            return Err(invalid());
        }
        fs::create_dir(dst)?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if entry.is_symlink() || entry.encrypted() {
                return Err(invalid());
            }
            let mut path = dst.to_owned();
            let name = entry.name().trim_end_matches(['/', '\\']);
            let parts = name.split(['/', '\\']);
            self.count(parts.clone().count())?;
            for part in parts {
                if !valid_part(part) {
                    return Err(invalid());
                }
                path.push(part);
            }
            if entry.is_dir() {
                fs::create_dir_all(path)?;
            } else {
                fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
                let size = entry.size();
                self.write(&path, &mut entry, size)?;
            }
        }
        Ok(())
    }
}

#[cfg(feature = "registry")]
pub(crate) fn unpack(bytes: &[u8], dst: &Path) -> io::Result<()> {
    Budget {
        entries: MAX_ENTRIES,
        bytes: MAX_BYTES,
    }
    .unpack(io::Cursor::new(bytes), dst)
}

struct Item {
    path: PathBuf,
    id: String,
    conflict: bool,
}

pub struct Import {
    root: PathBuf,
    stage: PathBuf,
    items: Vec<Item>,
}

impl Drop for Import {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.stage);
    }
}

pub(crate) fn existing<'a>(root: &'a Path, id: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    ["", ".", "_"].into_iter()
        .map(move |prefix| root.join(format!("{prefix}{id}")))
        .filter(|path| !matches!(path.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound))
}

fn occupied(root: &Path, id: &str) -> bool {
    existing(root, id).next().is_some()
}

impl Import {
    pub fn prepare(root: PathBuf, sources: Vec<PathBuf>) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        let stage = root.join(format!("..hl-import-{}", crate::unique_stamp()));
        fs::create_dir(&stage)?;
        let mut plan = Self {
            root,
            stage,
            items: Vec::new(),
        };
        let mut budget = Budget {
            entries: MAX_ENTRIES,
            bytes: MAX_BYTES,
        };
        let mut seen = HashSet::new();
        for (index, src) in sources.into_iter().enumerate() {
            let meta = src.symlink_metadata()?;
            if !plugins::regular(&meta)
                || (meta.is_dir() && plan.root.canonicalize()?.starts_with(src.canonicalize()?))
            {
                return Err(invalid());
            }
            let zip = meta.is_file()
                && src
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("zip"));
            if !zip && !meta.is_dir() && !plugins::standalone(&src) {
                return Err(invalid());
            }
            let name = if zip {
                src.file_stem()
            } else {
                src.file_name()
            }
            .ok_or_else(invalid)?;
            if !name.to_str().is_some_and(valid_part) {
                return Err(invalid());
            }
            let slot = plan.stage.join(index.to_string());
            fs::create_dir(&slot)?;
            let dest = slot.join(name);
            if zip {
                budget.extract(&src, &dest)?;
            } else {
                budget.copy(&src, &dest, 1)?;
            }
            for (path, id) in candidates(&dest)? {
                if !valid_part(&id) {
                    return Err(invalid());
                }
                let conflict = occupied(&plan.root, &id) || !seen.insert(id.to_lowercase());
                plan.items.push(Item { path, id, conflict });
            }
        }
        if plan.items.is_empty() {
            return Err(invalid());
        }
        Ok(plan)
    }

    pub fn preview(&self, zh: bool) -> Vec<String> {
        self.items
            .iter()
            .map(|item| {
                if !item.conflict {
                    return item.id.clone();
                }
                let skip = if zh {
                    "重名，跳过"
                } else {
                    "conflict, skipped"
                };
                format!("{}  ({skip})", item.id)
            })
            .collect()
    }

    pub fn count(&self) -> usize {
        self.items.iter().filter(|x| !x.conflict).count()
    }

    pub fn install(self) -> usize {
        self.items
            .iter()
            .filter(|item| {
                if item.conflict || occupied(&self.root, &item.id) {
                    return false;
                }
                plugins::move_new(&item.path, &self.root.join(format!(".{}", item.id))).is_ok()
            })
            .count()
    }
}

fn candidates(path: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    let project = Plugin::inspect(path);
    if let Some(plugin) = &project {
        if path.is_file() || plugin.has_script() {
            return Ok(vec![(path.to_owned(), plugin.id().to_owned())]);
        }
    }
    // A bundle may have a common enclosing directory (e.g. release/plugins/...).
    let mut projects: Vec<_> = plugins::discover(path, true)?
        .map(|p| (path.join(&p.name), p.id().to_owned()))
        .collect();
    // A loose theme.css alongside other plugins belongs to the bundle.
    if let Some(plugin) = project {
        if !projects
            .iter()
            .any(|(file, _)| file.is_dir() || !plugins::is_css(file))
        {
            return Ok(vec![(path.to_owned(), plugin.id().to_owned())]);
        }
    }
    if projects.is_empty() {
        let dirs: Vec<_> = fs::read_dir(path)?
            .flatten()
            .filter(|e| {
                e.path().is_dir() && !e.file_name().to_string_lossy().starts_with(['.', '_'])
            })
            .collect();
        if dirs.len() == 1 {
            return candidates(&dirs[0].path());
        }
        return Err(invalid());
    }
    projects.sort();
    Ok(projects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hl-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn archive(path: &Path, files: &[&str]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for name in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"// test").unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn standalone_js_and_folders_are_inert_until_enabled() {
        let src = fixture("single");
        let root = src.join("plugins");
        let file = src.join("裸脚本.js");
        let folder = src.join("project");
        fs::write(&file, "console.log(1)").unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("index.js"), "import './helper.js'").unwrap();
        fs::write(folder.join("helper.js"), "").unwrap();
        let plan = Import::prepare(root.clone(), vec![file.clone(), folder]).unwrap();
        assert_eq!(plan.count(), 2);
        assert_eq!(plugins::discover(&root, true).unwrap().count(), 0);
        assert_eq!(plan.install(), 2);
        assert!(root.join(".裸脚本.js").is_file());
        assert!(root.join(".project/helper.js").is_file());
        assert_eq!(plugins::discover(&root, false).unwrap().count(), 0);
        plugins::set_enabled(&root, ".裸脚本.js", true).unwrap();
        assert_eq!(
            fs::read(&file).unwrap(),
            fs::read(root.join("裸脚本.js")).unwrap()
        );
        assert_eq!(plugins::discover(&root, false).unwrap().count(), 1);
        assert_eq!(
            Import::prepare(root.clone(), vec![file]).unwrap().count(),
            0
        );
        fs::remove_dir_all(src).unwrap();
    }

    #[test]
    fn zip_bundle_preview_cancel_conflict_and_commit() {
        let src = fixture("bundle");
        let root = src.join("plugins");
        let file = src.join("示例.zip");
        archive(
            &file,
            &[
                "pack/a/index.js",
                "pack/a/util.js",
                "pack/b/theme.css",
                "pack/hello.mjs",
                "pack/README.md",
            ],
        );
        let prepare = || Import::prepare(root.clone(), vec![file.clone()]).unwrap();
        let plan = prepare();
        assert_eq!(plan.preview(false), ["a", "b", "hello.mjs"]);
        drop(plan);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::write(root.join("_hello.mjs"), "keep").unwrap();
        let plan = prepare();
        assert_eq!(plan.count(), 2);
        fs::write(root.join(".a"), "late conflict").unwrap();
        assert_eq!(plan.install(), 1);
        assert!(root.join(".b/theme.css").is_file());
        assert_eq!(fs::read_to_string(root.join("_hello.mjs")).unwrap(), "keep");
        assert_eq!(
            fs::read_to_string(root.join(".a")).unwrap(),
            "late conflict"
        );
        archive(&file, &["theme.css", "standalone.js", "folder/index.js"]);
        assert_eq!(
            prepare().preview(false),
            ["folder", "standalone.js", "theme.css"]
        );
        archive(&file, &["preload.js", "lib.js", "files/picture.png"]);
        assert_eq!(prepare().install(), 1);
        assert!(root.join(".示例/lib.js").is_file());
        fs::remove_dir_all(src).unwrap();
    }

    #[test]
    fn invalid_archive_and_over_limit_do_not_publish_files() {
        let src = fixture("limits");
        let root = src.join("plugins");
        let file = src.join("bad.zip");
        for bad in [
            "../outside.js",
            r"..\outside.js",
            "/abs.js",
            "C:/windows.js",
            "x.js:ads",
            "NUL.js",
            "ends. /x",
        ] {
            archive(&file, &["ok.js", bad]);
            assert!(
                Import::prepare(root.clone(), vec![file.clone()]).is_err(),
                "{bad}"
            );
            assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        }
        let mut zip = zip::ZipWriter::new(File::create(&file).unwrap());
        zip.add_symlink("link.js", "elsewhere.js", SimpleFileOptions::default())
            .unwrap();
        zip.finish().unwrap();
        assert!(Import::prepare(root, vec![file]).is_err());
        let mut budget = Budget {
            entries: 1,
            bytes: 2,
        };
        assert!(budget.count(MAX_DEPTH + 1).is_err());
        assert!(budget.write(&src.join("no.js"), &b"123"[..], 3).is_err());
        assert!(budget.write(&src.join("over.js"), &b"123"[..], 2).is_err());
        assert!(!src.join("no.js").exists());
        fs::remove_dir_all(src).unwrap();
    }
}
