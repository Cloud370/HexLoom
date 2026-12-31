use super::*;
use crate::{plugins, unique_stamp};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

struct Fixture {
    data: std::path::PathBuf,
    root: std::path::PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let data = std::env::temp_dir().join(format!("hl-feed-{}", unique_stamp()));
        let root = data.join("plugins");
        fs::create_dir(&data).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(data.join("hexloom.conf"),"source.demo = https://example.org/feed/\nsource.extra = https://example.net\nauto_update_plugins = demo").unwrap();
        Self { data, root }
    }
    fn call(&self, command: &str, get: &Get) -> Result<Value> {
        execute(&self.data, &self.root, command, get)
    }
    fn install(&self, id: &str, get: &Get) -> Result<Value> {
        let hash = self.call("catalog/demo", get)?["plugins"][0]["sha256"]
            .as_str()
            .unwrap()
            .to_owned();
        self.call(&format!("install/demo/{id}/{hash}"), get)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.data);
    }
}

fn feed(id: &str, path: &str, v: &str) -> Box<Get> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file(path, SimpleFileOptions::default()).unwrap();
    writeln!(z, "// @version {v}").unwrap();
    let data = z.finish().unwrap().into_inner();
    let index = json!({"schema":1,"plugins":[{"id":id,"version":v,"file":format!("packages/{id}/{v}.zip"),"sha256":digest(&data)}]}).to_string();
    Box::new(move |url, _, _| {
        Ok(if url.ends_with("index.json") {
            index.as_bytes().to_vec()
        } else {
            data.clone()
        })
    })
}

#[test]
fn sources_and_transport_are_independent() {
    let cfg=Settings::parse("source.demo=github:me/test\ngithub_proxy=https://relay/\nsource.site=https://example.org/test/\nproxy=http://127.0.0.1:7890");
    let get = |_: &str, _: &str, _| Err("network");
    let official = cfg.source("official", &get).unwrap();
    assert_eq!(
        official.accelerated,
        "https://relay/https://raw.githubusercontent.com/Cloud370/HexLoom/registry"
    );
    assert_eq!(official.proxy, "http://127.0.0.1:7890");
    let other = cfg.source("site", &get).unwrap();
    assert_eq!(other.accelerated, "https://example.org/test");
    let demo = cfg
        .source("demo", &|url, _, _| {
            assert_eq!(
                url,
                "https://raw.githubusercontent.com/me/test/registry/index.json"
            );
            Err("network")
        })
        .unwrap();
    assert!(demo.index().is_err());
    assert!(!Settings::parse("source.official =")
        .sources
        .contains_key("official"));
    assert!(cfg.source("../", &get).is_err());
}

#[test]
fn no_adoption_no_downgrade_and_no_overwriting_local_edits() {
    let f = Fixture::new();
    let v1 = feed("theme", "theme/index.js", "1.0.0");
    let v2 = feed("theme", "theme/index.js", "1.0.1");
    let state = |get: &Get| f.call("catalog/demo", get).unwrap()["plugins"][0]["state"].clone();
    assert_eq!(state(&*v1), "install");
    assert_eq!(f.install("theme", &*v1).unwrap()["reload"], false);
    assert!(f.root.join(".theme/index.js").is_file());
    assert_eq!(
        f.call("catalog/extra", &*v2).unwrap()["plugins"][0]["state"],
        "local"
    );
    assert_eq!(state(&*v2), "update");
    f.install("theme", &*v2).unwrap();
    assert!(f.root.join(".theme/index.js").is_file());
    assert_eq!(state(&*v1), "installed");
    assert_eq!(f.install("theme", &*v1), Err("changed"));
    fs::write(f.root.join(".theme/video.mp4"), "user").unwrap();
    assert_eq!(state(&*v2), "modified");
    assert_eq!(f.install("theme", &*v2), Err("changed"));
    assert_eq!(fs::read(f.root.join(".theme/video.mp4")).unwrap(), b"user");
    fs::create_dir(f.root.join("_theme")).unwrap();
    assert_eq!(state(&*v2), "local");
}

#[test]
fn auto_updates_only_installed_and_once_daily() {
    let f = Fixture::new();
    fs::write(
        f.data.join("hexloom.conf"),
        "source.Demo = https://example.org/feed/\nauto_update_plugins = DeMo",
    )
    .unwrap();
    let v1 = feed("a.js", "a.js", "1.0.0");
    let v2 = feed("a.js", "a.js", "1.0.1");
    f.install("a.js", &*v1).unwrap();
    plugins::set_enabled(&f.root, ".a.js", true).unwrap();
    assert_eq!(f.call("auto", &*v2).unwrap()["reload"], json!(["a.js"]));
    assert_eq!(
        fs::read_to_string(f.root.join("a.js")).unwrap(),
        "// @version 1.0.1\n"
    );
    f.call("auto", &|_, _, _| panic!("unexpected request"))
        .unwrap();
    let fresh = Fixture::new();
    fresh.call("auto", &*v2).unwrap();
    assert_eq!(fs::read_dir(fresh.root.as_path()).unwrap().count(), 0);
}

#[test]
fn rejects_wrong_signature_hash_path_and_changed_selection() {
    let f = Fixture::new();
    assert_eq!(
        f.call("catalog/official", &|_, _, _| Ok(vec![0; 64])),
        Err("signature")
    );
    for path in ["other.js", "../bad.js", "a.js/unknown.txt"] {
        assert_eq!(
            f.install("a.js", &*feed("a.js", path, "1.0.0")),
            Err("invalid")
        );
    }
    let ok = feed("a.js", "a.js", "1.0.0");
    assert_eq!(f.call("install/demo/a.js/wrong", &*ok), Err("changed"));
    let tampered = move |url: &str, proxy: &str, limit| {
        if url.ends_with(".zip") {
            Ok(vec![0])
        } else {
            ok(url, proxy, limit)
        }
    };
    assert_eq!(f.install("a.js", &tampered), Err("digest"));
    fs::write(f.root.join("a.js"), b"manual").unwrap();
    assert_eq!(
        f.install("a.js", &*feed("a.js", "a.js", "1.0.0")),
        Err("changed")
    );
    assert_eq!(fs::read(f.root.join("a.js")).unwrap(), b"manual");
    assert!(!f.data.join("bad.js").exists());
}

#[test]
#[ignore = "requires the two public registry branches"]
fn public_feeds() {
    let f = Fixture::new();
    fs::write(
        f.data.join("hexloom.conf"),
        "source.demo=github:Cloud370/HexLoom-Plugin-Template",
    )
    .unwrap();
    for (source, id) in [("official", "quick-start"), ("demo", "hello.js")] {
        let index = f.call(&format!("catalog/{source}"), &http::get).unwrap();
        let p = index["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == id)
            .unwrap();
        let hash = p["sha256"].as_str().unwrap();
        f.call(&format!("install/{source}/{id}/{hash}"), &http::get)
            .unwrap();
        let path = f.root.join(format!(".{id}"));
        assert!(plugins::Plugin::inspect(&path).is_some_and(|p| !p.enabled() && p.has_script()));
    }
}

#[test]
fn concurrent_edits_and_failed_receipt_are_recoverable() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let v1 = feed("a.js", "a.js", "1.0.0");
    let v2 = feed("a.js", "a.js", "1.0.1");
    f.install("a.js", &*v1).unwrap();
    let old = f.root.join(".a.js");
    let store = install::Store::new(&f.data, &f.root).unwrap();
    // Allow reads, deny replacement of the receipt after swapping plugin files.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(store.dir.join("a.js.json"))
        .unwrap();
    assert_eq!(f.install("a.js", &*v2), Err("disk"));
    assert_eq!(fs::read_to_string(&old).unwrap(), "// @version 1.0.0\n");
    drop(lock);
    let path = old.clone();
    let modifying = move |url: &str, proxy: &str, limit| {
        if url.ends_with(".zip") {
            fs::write(&path, "edited during download").unwrap();
        }
        v2(url, proxy, limit)
    };
    assert_eq!(f.install("a.js", &modifying), Err("changed"));
    assert_eq!(fs::read_to_string(old).unwrap(), "edited during download");
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 1);
}

#[test]
fn late_user_files_survive_a_directory_update() {
    let f = Fixture::new();
    f.install("theme", &*feed("theme", "theme/index.js", "1.0.0"))
        .unwrap();
    let v2 = feed("theme", "theme/index.js", "1.0.1");
    let theme = f.root.join(".theme");
    let files = theme.join("files");
    let editing = move |url: &str, proxy: &str, limit| {
        if url.ends_with(".zip") {
            fs::create_dir(&files).unwrap();
            fs::write(files.join("user.jpg"), b"keep").unwrap();
        }
        v2(url, proxy, limit)
    };
    assert_eq!(f.install("theme", &editing), Err("changed"));
    assert_eq!(fs::read(theme.join("files/user.jpg")).unwrap(), b"keep");
    assert_eq!(
        fs::read_to_string(theme.join("index.js")).unwrap(),
        "// @version 1.0.0\n"
    );
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 1);
}
