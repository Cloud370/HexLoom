//! Opt-in, flat file directories. No enumeration during manifest polling.
use std::fs;
use std::path::{Path, PathBuf};

fn visible(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '_'])
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.ends_with(['.', ' '])
}

pub fn project_path(plugins: &Path, project: &str) -> Option<PathBuf> {
    if !visible(project) || project.contains(['=', '#', ';', '\r', '\n']) {
        return None;
    }
    let root = plugins.canonicalize().ok()?;
    let plugin = root.join(project).canonicalize().ok()?;
    if plugin.parent() != Some(&root) || !plugin.is_dir() {
        return None;
    }
    Some(plugin)
}

pub fn directory(plugins: &Path, project: &str, external: Option<&PathBuf>) -> Option<PathBuf> {
    let plugin = project_path(plugins, project)?;
    if let Some(path) = external {
        return path.canonicalize().ok().filter(|p| p.is_dir());
    }
    let dir = plugin.join("files").canonicalize().ok()?;
    (dir.parent() == Some(&plugin) && dir.is_dir()).then_some(dir)
}

pub fn list(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut names: Vec<_> = fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|s| visible(s))
        .collect();
    names.sort();
    Ok(names)
}

pub fn resolve(dir: &Path, name: &str) -> Option<PathBuf> {
    if !visible(name) {
        return None;
    }
    let path = dir.join(name);
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    (path.parent() == Some(dir) && path.file_name()?.to_str()? == name).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_direct_files_from_the_selected_folder() {
        let root = std::env::temp_dir().join(format!("hexloom-files-{}", std::process::id()));
        let local = root.join("wallpaper/files");
        let other = root.join("external");
        fs::create_dir_all(&local).unwrap();
        fs::create_dir(&other).unwrap();
        for name in ["角色.mp4", "01.WEBM", ".off.jpg", "_off.png", "info.txt"] {
            fs::write(local.join(name), b"").unwrap();
        }
        fs::write(other.join("outside.jpg"), b"").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(other.join("outside.jpg"), local.join("link.jpg")).unwrap();
        let dir = directory(&root, "wallpaper", None).unwrap();
        assert_eq!(list(&dir).unwrap(), ["01.WEBM", "info.txt", "角色.mp4"]);
        assert!(resolve(&dir, "角色.mp4").is_some());
        for name in [
            "link.jpg",
            "_off.png",
            "../external/outside.jpg",
            r"..\outside.jpg",
            "a:x.jpg",
        ] {
            assert!(resolve(&dir, name).is_none());
        }
        assert!(directory(&root, "..", Some(&other)).is_none());
        assert_eq!(
            list(&directory(&root, "wallpaper", Some(&other)).unwrap()).unwrap(),
            ["outside.jpg"]
        );
        fs::remove_dir_all(root).unwrap();
    }
}
