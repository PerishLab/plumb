use crate::command::cache::transport::Carrier;
use crate::command::cache::transport::baseline::{self, Attempts, Claim};
use crate::command::cache::transport::provider::{Blob, Commit};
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
fn extraction() {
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

fn runtime(repository: &str, tree: &str, commit: &str) -> plumb::guard::Runtime {
    #[derive(serde::Serialize)]
    struct Proof<'a> {
        schema: &'a str,
        repository: &'a str,
        tree: &'a str,
        plumb: &'a str,
        depot: &'a str,
        platform: &'a str,
        actions: &'a [plumb::guard::Action],
    }

    let actions = vec![plumb::guard::Action {
        name: "guard/rust".into(),
        input: "1".repeat(64),
        world: "2".repeat(64),
    }];
    let claim = Proof {
        schema: plumb::guard::SCHEMA,
        repository,
        tree,
        plumb: "v0.186.1",
        depot: "local",
        platform: "linux-x86_64",
        actions: &actions,
    };
    let proof = plumb::depot::sha(&serde_json::to_vec(&claim).unwrap());
    let guard = plumb::guard::Descriptor {
        schema: plumb::guard::SCHEMA.into(),
        repository: repository.into(),
        tree: tree.into(),
        plumb: "v0.186.1".into(),
        depot: "local".into(),
        platform: "linux-x86_64".into(),
        actions,
        resolution: None,
        digest: proof,
    };
    let digest = plumb::guard::Runtime::seal(commit, &guard).unwrap();
    let raw = serde_json::to_vec(&plumb::guard::Runtime {
        schema: plumb::guard::Runtime::SCHEMA.into(),
        root: "/workspace".into(),
        pass: true,
        strength: "full".into(),
        boundary: "head".into(),
        commit: commit.into(),
        guard,
        digest,
    })
    .unwrap();
    plumb::guard::Runtime::parse(&raw).unwrap()
}

fn commit(sha: &str, tree: &str, parents: &[&str]) -> Commit {
    Commit {
        sha: sha.into(),
        tree: Blob { sha: tree.into() },
        parents: parents
            .iter()
            .map(|parent| Blob {
                sha: (*parent).into(),
            })
            .collect(),
    }
}

#[test]
fn verification() {
    let repo = "PerishLab/plumb";
    let tree = "a".repeat(40);
    let base = "b".repeat(40);
    let head = "c".repeat(40);
    let synth = "d".repeat(40);
    let other = "e".repeat(40);

    let direct = Claim {
        repository: repo,
        run: 10,
        attempt: 1,
        event: "merge_group",
        head: &head,
        tree: &tree,
        merged: None,
    };
    let held = direct.verify(runtime(repo, &tree, &head)).unwrap();
    assert_eq!(held.commit, head);
    assert_eq!(
        plumb::guard::Runtime::seal(&held.commit, &held.guard).unwrap(),
        held.digest
    );

    let pair = commit(&synth, &tree, &[&base, &head]);
    let group = Claim {
        merged: Some(&pair),
        ..direct
    };
    assert!(group.verify(runtime(repo, &tree, &synth)).is_err());

    let pull = Claim {
        event: "pull_request",
        merged: Some(&pair),
        ..direct
    };
    let staged = pull.verify(runtime(repo, &tree, &synth)).unwrap();
    assert_eq!(staged.commit, synth);
    assert_eq!(
        plumb::guard::Runtime::seal(&staged.commit, &staged.guard).unwrap(),
        staged.digest
    );

    let unmerged = Claim {
        merged: None,
        ..pull
    };
    assert!(unmerged.verify(runtime(repo, &tree, &synth)).is_err());
    assert!(
        unmerged
            .verify(runtime(repo, &tree, &head))
            .is_ok_and(|ok| ok.commit == head)
    );

    for bad in [
        commit(&other, &tree, &[&base, &head]),
        commit(&synth, &other, &[&base, &head]),
        commit(&synth, &tree, &[&head]),
        commit(&synth, &tree, &[&base, &head, &other]),
        commit(&synth, &tree, &[&head, &base]),
        commit(&synth, &tree, &[&head, &head]),
        commit(&synth, &tree, &[&base, &other]),
    ] {
        let invalid = Claim {
            merged: Some(&bad),
            ..pull
        };
        assert!(invalid.verify(runtime(repo, &tree, &synth)).is_err());
    }

    assert!(
        pull.verify(runtime("PerishLab/other", &tree, &synth))
            .is_err()
    );
    assert!(pull.verify(runtime(repo, &other, &synth)).is_err());
    let zero = Claim { run: 0, ..pull };
    assert!(zero.verify(runtime(repo, &tree, &synth)).is_err());
}

#[test]
fn attempts() {
    let mut tracker = Attempts::new();
    assert!(tracker.skip(1, "mismatch").is_none());
    assert!(tracker.skip(2, "mismatch").is_none());
    assert_eq!(tracker.skip(3, "mismatch"), Some(None));

    let mut budgeted = Attempts::new();
    assert_eq!(
        budgeted.skip(1, "cache restore exceeded its 90s budget"),
        Some(None)
    );
}
