//! Only local configuration selects network destinations. Plugins never supply URLs.
mod http;
mod install;

use crate::{import, parse_value};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

type Result<T> = std::result::Result<T, &'static str>;
type Get = dyn Fn(&str, &str, usize) -> Result<Vec<u8>>;
const OFFICIAL: &str = "github:Cloud370/HexLoom";

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn valid_id(id: &str) -> bool {
    id.len() <= 96
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && import::valid_part(id)
}

fn version(text: &str) -> Result<[u32; 3]> {
    let mut fields = text.split('.');
    let mut value = [0; 3];
    for part in &mut value {
        let s = fields.next().ok_or("invalid")?;
        if s.len() > 9
            || s.len() > 1 && s.starts_with('0')
            || !s.bytes().all(|b| b.is_ascii_digit())
        {
            return Err("invalid");
        }
        *part = s.parse().map_err(|_| "invalid")?;
    }
    if fields.next().is_some() {
        return Err("invalid");
    }
    Ok(value)
}

#[derive(Deserialize)]
struct Index {
    schema: u32,
    plugins: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    version: String,
    file: String,
    sha256: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
}

struct Settings {
    sources: BTreeMap<String, String>,
    values: BTreeMap<String, String>,
}

impl Settings {
    fn parse(text: &str) -> Self {
        let mut sources = BTreeMap::from([("official".into(), OFFICIAL.into())]);
        let mut values = BTreeMap::new();
        for (k, v) in text.lines().filter_map(|line| line.split_once('=')) {
            let key = k.trim().to_ascii_lowercase();
            let value = parse_value(v);
            if let Some(name) = key.strip_prefix("source.").filter(|s| valid_id(s)) {
                if value.is_empty() {
                    sources.remove(name);
                } else {
                    sources.insert(name.into(), value.trim_end_matches('/').into());
                }
            } else if key.starts_with("key.")
                || matches!(
                    key.as_str(),
                    "proxy" | "github_proxy" | "auto_update_plugins"
                )
            {
                values.insert(key, value.into());
            }
        }
        Self { sources, values }
    }

    fn value(&self, key: &str) -> &str {
        self.values.get(key).map(String::as_str).unwrap_or("")
    }

    fn source<'a>(&'a self, name: &'a str, get: &'a Get) -> Result<Source<'a>> {
        let address = self.sources.get(name).ok_or("config")?;
        let github = address.strip_prefix("github:");
        let base = if let Some(repo) = github {
            let (owner, project) = repo.split_once('/').ok_or("config")?;
            if !valid_id(owner) || !valid_id(project) {
                return Err("config");
            }
            format!("https://raw.githubusercontent.com/{repo}/registry")
        } else if address.starts_with("https://") {
            address.clone()
        } else {
            return Err("config");
        };
        let key = if name == "official" {
            include_str!("../official.pub").trim()
        } else {
            self.value(&format!("key.{name}"))
        };
        let prefix = if github.is_some() {
            self.value("github_proxy").trim_end_matches('/')
        } else {
            ""
        };
        if !prefix.is_empty() && !prefix.starts_with("https://") {
            return Err("config");
        }
        let accelerated = if prefix.is_empty() {
            base.clone()
        } else {
            format!("{prefix}/{base}")
        };
        let identity = format!("{name}@{}", if key.is_empty() { &base } else { key });
        Ok(Source {
            identity,
            base,
            accelerated,
            key,
            proxy: self.value("proxy"),
            get,
        })
    }
}

struct Source<'a> {
    identity: String,
    base: String,
    accelerated: String,
    key: &'a str,
    proxy: &'a str,
    get: &'a Get,
}

impl Source<'_> {
    fn index(&self) -> Result<Vec<Package>> {
        // Without a publisher key the index must come from the original HTTPS host.
        let origin = if self.key.is_empty() {
            &self.base
        } else {
            &self.accelerated
        };
        let bytes = (self.get)(&format!("{origin}/index.json"), self.proxy, 1024 * 1024)?;
        if !self.key.is_empty() {
            if self.key.len() != 64 || !self.key.is_ascii() {
                return Err("config");
            }
            let mut public = [0; 32];
            for (i, b) in public.iter_mut().enumerate() {
                *b = u8::from_str_radix(&self.key[2 * i..2 * i + 2], 16).map_err(|_| "config")?;
            }
            let url = format!("{origin}/signatures/{}.sig", digest(&bytes));
            let sig = (self.get)(&url, self.proxy, 64)?;
            VerifyingKey::from_bytes(&public)
                .map_err(|_| "config")?
                .verify_strict(
                    &bytes,
                    &Signature::from_slice(&sig).map_err(|_| "signature")?,
                )
                .map_err(|_| "signature")?;
        }
        let index: Index = serde_json::from_slice(&bytes).map_err(|_| "invalid")?;
        let mut ids = HashSet::new();
        if index.schema != 1 || index.plugins.len() > 512 {
            return Err("invalid");
        }
        for p in &index.plugins {
            version(&p.version)?;
            if !valid_id(&p.id)
                || !ids.insert(p.id.to_ascii_lowercase())
                || p.file != format!("packages/{}/{}.zip", p.id, p.version)
                || p.sha256.len() != 64
                || !p.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || [&p.name, &p.description, &p.author]
                    .iter()
                    .any(|s| s.chars().count() > 200 || s.chars().any(char::is_control))
            {
                return Err("invalid");
            }
        }
        Ok(index.plugins)
    }

    fn download(&self, p: &Package) -> Result<Vec<u8>> {
        let data = (self.get)(
            &format!("{}/{}", self.accelerated, p.file),
            self.proxy,
            import::MAX_BYTES as usize,
        )?;
        if digest(&data) != p.sha256 {
            return Err("digest");
        }
        Ok(data)
    }
}

fn execute(data: &Path, root: &Path, command: &str, get: &Get) -> Result<Value> {
    let text = fs::read_to_string(data.join("hexloom.conf")).map_err(|_| "config")?;
    let settings = Settings::parse(&text);
    let store = install::Store::new(data, root)?;
    let parts = command.split('/').collect::<Vec<_>>();
    match parts.as_slice() {
        ["sources"] => Ok(json!({ "sources": settings.sources.keys().collect::<Vec<_>>() })),
        ["catalog", name] => {
            let source = settings.source(name, get)?;
            let mut rows = Vec::new();
            for p in source.index()? {
                let status = store.inspect(&source, &p);
                rows.push(json!({"id": p.id, "name": p.name, "version": p.version, "author": p.author,
                    "description": p.description, "sha256": p.sha256, "state": status.state, "current": status.version}));
            }
            Ok(json!({"plugins": rows, "signed": !source.key.is_empty()}))
        }
        ["install", name, id, hash] => {
            let source = settings.source(name, get)?;
            let p = source
                .index()?
                .into_iter()
                .find(|p| p.id == *id && p.sha256 == *hash)
                .ok_or("changed")?;
            let reload = store.install(&source, &p, false)?;
            Ok(json!({"installed": p.id, "reload":reload}))
        }
        ["auto"] => {
            let mut reload = vec![];
            let mut failed = vec![];
            for name in settings
                .value("auto_update_plugins")
                .to_ascii_lowercase()
                .split(',')
                .map(str::trim)
                .filter(|n| settings.sources.contains_key(*n))
            {
                let stamp = store.dir.join(format!("{name}.checked"));
                if stamp
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age < Duration::from_secs(86400))
                {
                    continue;
                }
                let result = settings.source(name, get).and_then(|source| {
                    for p in source.index()? {
                        if store.inspect(&source, &p).state == "update" {
                            match store.install(&source, &p, true) {
                                Ok(true) => reload.push(p.id),
                                Ok(false) => (),
                                Err(_) => failed.push(p.id),
                            }
                        }
                    }
                    fs::write(stamp, []).map_err(|_| "disk")
                });
                if result.is_err() {
                    failed.push(name.to_owned());
                }
            }
            Ok(json!({"reload":reload, "failed": failed}))
        }
        _ => Err("config"),
    }
}

pub fn run(data: &Path, root: &Path, command: &str) -> Vec<u8> {
    execute(data, root, command, &http::get)
        .unwrap_or_else(|error| json!({"error":error}))
        .to_string()
        .into_bytes()
}

#[cfg(test)]
mod tests;
