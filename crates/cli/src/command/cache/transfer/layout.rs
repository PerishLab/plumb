use crate::command::cache::transport::Carrier;
use crate::command::cache::transport::record::Hint;
use crate::command::cache::transport::target::{Target, triple};

#[test]
fn triples() {
    for name in [
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
    ] {
        assert!(triple(name), "{name}");
    }
    for name in [
        "debug",
        "doc",
        "package",
        "x86_64",
        "a--b",
        "Upper-case-name",
        "a-b-c-d-e",
    ] {
        assert!(!triple(name), "{name}");
    }
}

#[test]
fn host() {
    let root = tempfile::tempdir().unwrap();
    for name in ["debug", "release", "tmp", "x86_64-unknown-linux-gnu/debug"] {
        std::fs::create_dir_all(root.path().join(name)).unwrap();
    }
    assert!(Target(root.path()).supported().unwrap());
    let before = Target(root.path()).seal().unwrap();
    std::fs::write(
        root.path().join("x86_64-unknown-linux-gnu/debug/unit"),
        "lock",
    )
    .unwrap();
    let after = Target(root.path()).seal().unwrap();
    assert_eq!(
        before.sha, after.sha,
        "per-target output stays outside the seal"
    );
    std::fs::create_dir(root.path().join("doc")).unwrap();
    assert!(!Target(root.path()).supported().unwrap());
}

#[test]
fn reasons() {
    let root = tempfile::tempdir().unwrap();
    let context = Carrier {
        image: format!("sha256:{}", "a".repeat(64)),
    };
    assert_eq!(
        Hint::refusal(root.path(), &context).unwrap(),
        Some("snapshot-missing")
    );
    assert!(!Hint::ready(root.path(), &context).unwrap());
}

#[test]
fn baseline() {
    use crate::command::cache::transport::baseline;
    use std::collections::BTreeSet;
    use std::io::Write as _;

    let zipped = |entries: &[(&str, &[u8])]| {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut zip = zip::ZipWriter::new(file.reopen().unwrap());
        let opt = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            zip.start_file(*name, opt).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap();
        let sha = format!(
            "sha256:{}",
            plumb::depot::sha(&std::fs::read(file.path()).unwrap())
        );
        (file, sha)
    };
    let trees = BTreeSet::from(["a".repeat(40)]);
    assert!(baseline::admitted(&trees, &"a".repeat(40)));
    assert!(!baseline::admitted(&trees, &"b".repeat(40)));
    let (ok, sha) = zipped(&[("guard-runtime.json", b"{}")]);
    assert_eq!(baseline::extract(ok.path(), &sha).unwrap(), b"{}");
    assert!(baseline::extract(ok.path(), &format!("sha256:{}", "0".repeat(64))).is_err());
    for bad in [
        &[("a.json", b"{}".as_slice()), ("b.json", b"{}")][..],
        &[("../escape.json", b"{}".as_slice())][..],
    ] {
        let (zip, sha) = zipped(bad);
        assert!(baseline::extract(zip.path(), &sha).is_err());
    }
}
