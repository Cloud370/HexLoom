use super::{digest, version, Package, Result, Source};
use crate::{atomic_replace_file, import, plugins, unique_stamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

// Cover names, empty directories and user-added files, including files/.
// The root's enable/disable prefix is intentionally outside this hash.
fn fingerprint(path: &Path) -> io::Result<String> {
    fn visit(path: &Path, hash: &mut Sha256, depth: usize, budget: &mut u64) -> io::Result<()> {
        let meta = path.symlink_metadata()?;
        if !plugins::regular(&meta) || depth > 24 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if meta.is_dir() {
            let mut items = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
            items.sort_by_key(|e| e.file_name());
            hash.update(b"D");
            hash.update((items.len() as u64).to_le_bytes());
            for entry in items {
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| io::ErrorKind::InvalidData)?;
                hash.update(name.as_bytes());
                hash.update([0]);
                visit(&entry.path(), hash, depth + 1, budget)?;
            }
        } else {
            *budget = budget
                .checked_sub(meta.len())
                .ok_or(io::ErrorKind::InvalidData)?;
            hash.update(b"F");
            hash.update(meta.len().to_le_bytes());
            let file = fs::File::open(path)?;
            if io::copy(&mut file.take(meta.len() + 1), hash)? != meta.len() {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        Ok(())
    }
    let mut hash = Sha256::new();
    let mut budget = import::MAX_BYTES;
    visit(path, &mut hash, 1, &mut budget)?;
    Ok(format!("{:x}", hash.finalize()))
}

#[derive(Deserialize, Serialize)]
struct Receipt {
    source: String,
    version: String,
    fingerprint: String,
}

#[derive(PartialEq)]
pub(super) struct Status {
    pub state: &'static str,
    pub version: Option<String>,
    path: PathBuf,
    expected: Option<String>,
}

pub(super) struct Store<'a> {
    pub dir: PathBuf,
    root: &'a Path,
}

impl<'a> Store<'a> {
    pub fn new(data: &Path, root: &'a Path) -> Result<Self> {
        fs::create_dir_all(root).map_err(|_| "disk")?;
        let canonical = root.canonicalize().map_err(|_| "disk")?;
        let dir = data
            .join("subscriptions")
            .join(digest(canonical.to_string_lossy().as_bytes()));
        fs::create_dir_all(&dir).map_err(|_| "disk")?;
        Ok(Self { dir, root })
    }

    fn receipt(&self, p: &Package) -> PathBuf {
        self.dir.join(format!("{}.json", p.id))
    }

    pub fn inspect(&self, source: &Source, p: &Package) -> Status {
        let mut status = self.lookup(source, p);
        if status.expected.is_some() && fingerprint(&status.path).ok() != status.expected {
            status.state = "modified";
        }
        status
    }

    fn lookup(&self, source: &Source, p: &Package) -> Status {
        let mut status = Status {
            state: "local",
            version: None,
            expected: None,
            path: self.root.join(format!(".{}", p.id)),
        };
        let mut occupied = import::existing(self.root, &p.id);
        let Some(path) = occupied.next() else {
            status.state = "install";
            return status;
        };
        if occupied.next().is_some() {
            return status;
        }
        let Some(receipt) = fs::read(self.receipt(p))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Receipt>(&bytes).ok())
        else {
            return status;
        };
        if receipt.source != source.identity {
            return status;
        }
        status.expected = Some(receipt.fingerprint);
        status.state = if let (Ok(old), Ok(new)) = (version(&receipt.version), version(&p.version))
        {
            if old < new {
                "update"
            } else {
                "installed"
            }
        } else {
            "local"
        };
        status.version = Some(receipt.version);
        status.path = path;
        status
    }

    pub fn install(&self, source: &Source, p: &Package, automatic: bool) -> Result<bool> {
        let old = self.inspect(source, p);
        let replace = old.state == "update";
        if !replace && (automatic || old.state != "install") {
            return Err("changed");
        }
        let bytes = source.download(p)?;
        let stage = self.root.join(format!("..hl-stage-{}", unique_stamp()));
        fs::create_dir(&stage).map_err(|_| "disk")?;
        let incoming = stage.join("incoming");
        let result = import::unpack(&bytes, &incoming)
            .map_err(|_| "invalid")
            .and_then(|()| self.commit(source, p, &old, &incoming));
        if result != Err("restore") {
            let _ = fs::remove_dir_all(stage);
        }
        result
    }

    fn commit(&self, source: &Source, p: &Package, old: &Status, stage: &Path) -> Result<bool> {
        let mut entries = fs::read_dir(stage).map_err(|_| "disk")?;
        let item = entries.next().and_then(|e| e.ok()).ok_or("invalid")?;
        if entries.next().is_some() || item.file_name().to_str() != Some(&p.id) {
            return Err("invalid");
        }
        let new = item.path();
        let plugin = plugins::Plugin::inspect(&new).ok_or("invalid")?;
        if plugin.header().version != p.version {
            return Err("invalid");
        }
        let receipt = Receipt {
            source: source.identity.clone(),
            version: p.version.clone(),
            fingerprint: fingerprint(&new).map_err(|_| "invalid")?,
        };
        let record = serde_json::to_vec(&receipt).map_err(|_| "disk")?;
        let temp = self.dir.join(format!("{}.tmp", unique_stamp()));
        if self.lookup(source, p) != *old {
            return Err("changed");
        }
        let replace = old.state == "update";
        let backup = stage.join("..previous");
        let reload = old.path == self.root.join(&p.id)
            && (plugin.has_script()
                || plugins::Plugin::inspect(&old.path).is_some_and(|p| p.has_script()));
        if replace {
            plugins::move_new(&old.path, &backup).map_err(|_| "disk")?;
            // Check the exact tree we would delete. A walk of the live directory
            // could miss files added after read_dir had enumerated their parent.
            if fingerprint(&backup).ok() != old.expected {
                plugins::move_new(&backup, &old.path).map_err(|_| "restore")?;
                return Err("changed");
            }
        }
        if plugins::move_new(&new, &old.path).is_err() {
            if replace {
                plugins::move_new(&backup, &old.path).map_err(|_| "restore")?;
            }
            return Err("disk");
        }
        if fs::write(&temp, record).is_err()
            || atomic_replace_file(&temp, &self.receipt(p)).is_err()
        {
            let _ = fs::remove_file(temp);
            plugins::move_new(&old.path, &new).map_err(|_| "restore")?;
            if replace {
                plugins::move_new(&backup, &old.path).map_err(|_| "restore")?;
            }
            return Err("disk");
        }
        Ok(reload)
    }
}
