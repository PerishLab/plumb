use super::{next, promoted, reference, repository};
use plumb::seat::release::Distribution;

const LISTING: &str = "aaa\trefs/heads/release/v0.38.0\nbbb\trefs/tags/v0.38.0-beta.1\nccc\trefs/tags/v0.38.0-beta.1^{}\nddd\trefs/tags/v0.38.0-beta.3\neee\trefs/tags/v0.38.1-beta.9\n";

#[test]
fn numbering() {
    assert_eq!(next(LISTING, "v0.38.0", "beta"), 4);
    assert_eq!(next(LISTING, "v0.39.0", "beta"), 1);
    assert_eq!(next(LISTING, "v0.38.0", "rc"), 1);
}

#[test]
fn listings() {
    assert_eq!(
        reference(LISTING, "refs/heads/release/v0.38.0").as_deref(),
        Some("aaa")
    );
    assert_eq!(
        reference(LISTING, "refs/tags/v0.38.0-beta.1").as_deref(),
        Some("bbb")
    );
    assert_eq!(reference(LISTING, "refs/heads/release/v0.37.0"), None);
}

#[test]
fn remotes() {
    assert_eq!(
        repository("https://github.com/PerishLab/plumb.git").unwrap(),
        "PerishLab/plumb"
    );
    assert_eq!(
        repository("git@github.com:PerishLab/plumb.git").unwrap(),
        "PerishLab/plumb"
    );
    assert!(repository("ssh://git@git.perish.top/PerishLab/plumb.git").is_err());
}

const PROMOTION: &str = "aaa\trefs/heads/release/v0.38.0\nt1\trefs/tags/v0.38.0-beta.15\nbbb\trefs/tags/v0.38.0-beta.15^{}\nt2\trefs/tags/v0.38.0-beta.16\naaa\trefs/tags/v0.38.0-beta.16^{}\nt3\trefs/tags/v0.38.0-beta.17\naaa\trefs/tags/v0.38.0-beta.17^{}\n";

fn record(marker: &str, commit: &str, state: &str) -> Distribution {
    Distribution::parse(
        format!(r#"{{"marker":"{marker}","commit":"{commit}","state":"{state}"}}"#).as_bytes(),
        marker,
    )
    .expect("record")
}

#[test]
fn promotion() {
    let found = promoted(PROMOTION, "v0.38.0", "aaa", |_, beta| {
        Ok((beta == "v0.38.0-beta.16").then(|| record(beta, "aaa", "complete")))
    });
    assert_eq!(found.as_deref(), Ok("v0.38.0-beta.16"));
}

#[test]
fn unshipped() {
    assert!(
        promoted(PROMOTION, "v0.38.0", "ccc", |_, _| Ok(None))
            .unwrap_err()
            .contains("no rc or beta marker stands")
    );
    assert!(
        promoted(PROMOTION, "v0.38.0", "aaa", |_, _| Ok(None))
            .unwrap_err()
            .contains("has completed its distribution")
    );
    let moved = promoted(PROMOTION, "v0.38.0", "aaa", |_, beta| {
        Ok(Some(record(beta, "bbb", "complete")))
    });
    assert!(
        moved
            .unwrap_err()
            .contains("has completed its distribution")
    );
    let unfinished = promoted(PROMOTION, "v0.38.0", "aaa", |_, beta| {
        Ok(Some(record(beta, "aaa", "incomplete")))
    });
    assert!(
        unfinished
            .unwrap_err()
            .contains("has completed its distribution")
    );
}

#[test]
fn preference() {
    let listing =
        format!("{PROMOTION}t4\trefs/tags/v0.38.0-rc.1\naaa\trefs/tags/v0.38.0-rc.1^{{}}\n");
    let found = promoted(&listing, "v0.38.0", "aaa", |_, marker| {
        Ok(Some(record(marker, "aaa", "complete")))
    });
    assert_eq!(found.as_deref(), Ok("v0.38.0-rc.1"));
}

fn distributed(run: &str, state: &str, npm: &str) -> Distribution {
    Distribution::parse(
        format!(
            r#"{{"marker":"v0.43.0","commit":"abcdef0123456789","state":"{state}","attempt":{{"run":"{run}"}},"media":{{"binaries":"published","npm":"{npm}","oci":"none"}}}}"#
        )
        .as_bytes(),
        "v0.43.0",
    )
    .expect("record")
}

#[test]
fn verdict() {
    use super::status::verdict;
    let said = verdict(
        Some(distributed("9", "complete", "published")),
        "v0.43.0",
        "9",
    );
    assert_eq!(
        said.as_deref(),
        Ok(
            "v0.43.0 complete at abcdef012345\n  binaries  published\n  npm       published\n  oci       none"
        )
    );
    let stale = verdict(
        Some(distributed("8", "complete", "published")),
        "v0.43.0",
        "9",
    );
    assert!(stale.unwrap_err().contains("did not write"));
    let unfinished = verdict(
        Some(distributed("9", "incomplete", "failed")),
        "v0.43.0",
        "9",
    );
    assert!(unfinished.unwrap_err().contains("npm       failed"));
    assert!(
        verdict(None, "v0.43.0", "9")
            .unwrap_err()
            .contains("wrote no distribution record")
    );
}

#[test]
fn public() {
    let named = |npm| distributed("9", "incomplete", npm).public();
    assert_eq!(named("failed"), ["binaries"]);
    assert_eq!(named("present"), ["binaries", "npm"]);
    assert_eq!(named("skipped"), ["binaries", "npm"]);
}

fn recorded(marker: &str, commit: &str) -> Distribution {
    Distribution {
        marker: marker.to_string(),
        commit: commit.to_string(),
        state: "incomplete".to_string(),
        media: Default::default(),
        run: None,
    }
}

#[test]
fn unmoved() {
    let held = recorded("v0.72.0-rc.1", "88663ace");
    assert!(super::record::unmoved(None, "v0.72.0-rc.1", "58d07bb1").is_ok());
    assert!(super::record::unmoved(Some(&held), "v0.72.0-rc.1", "88663ace").is_ok());
    let refused = super::record::unmoved(Some(&held), "v0.72.0-rc.1", "58d07bb1").unwrap_err();
    assert!(
        refused.contains("88663ace") && refused.contains("never moves"),
        "{refused}"
    );
}

#[test]
fn evolution() {
    use crate::shape::workflow::coordinate::Coordinate;
    use crate::shape::workflow::seal::Seal;
    let seal = |name: &str, api: char, abi: char| Seal {
        coordinate: Coordinate {
            scope: "perish".into(),
            name: name.into(),
            version: "0.1.0".into(),
            channel: "stable".into(),
        },
        source: "0".repeat(64),
        api: api.to_string().repeat(64),
        abi: abi.to_string().repeat(64),
        dependencies: Vec::new(),
    };
    let base = vec![seal("parcel", 'a', 'b')];
    assert!(Seal::evolution("v0.1.0", "v0.1.1-rc.1", &base, &base).is_ok());
    let api = vec![seal("parcel", 'c', 'b')];
    let error = Seal::evolution("v0.1.0", "v0.1.1", &base, &api).unwrap_err();
    assert!(
        error.contains("api fingerprint") && error.contains("[release.simplex-seal-boundary]"),
        "{error}"
    );
    assert!(Seal::evolution("v0.1.0", "v0.2.0-rc.1", &base, &api).is_ok());
    let abi = vec![seal("parcel", 'a', 'd')];
    assert!(
        Seal::evolution("v0.1.0", "v0.1.1", &base, &abi)
            .unwrap_err()
            .contains("abi fingerprint")
    );
    assert!(Seal::evolution("v0.1.0", "v0.2.0", &base, &abi).is_ok());
    let added = vec![seal("parcel", 'a', 'b'), seal("extra", 'e', 'f')];
    assert!(
        Seal::evolution("v0.1.0", "v0.1.1", &base, &added)
            .unwrap_err()
            .contains("adds lemma")
    );
    assert!(Seal::evolution("v0.1.0", "v0.2.0", &base, &added).is_ok());
    assert!(
        Seal::evolution("v0.1.0", "v0.1.1", &base, &[])
            .unwrap_err()
            .contains("removes lemma")
    );
    assert!(Seal::evolution("v0.1.0", "v1.0.0", &base, &[]).is_ok());
}

#[test]
fn stamped() {
    if !plumb::config::detached("simplex")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let git = |args: &[&str]| {
        let out = plumb::config::detached("git")
            .args([
                "-c",
                "user.name=Plumb",
                "-c",
                "user.email=plumb@example.invalid",
            ])
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::create_dir_all(root.join("lemmas/parcel")).unwrap();
    std::fs::write(
        root.join("simplex.toml"),
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\"]\n",
    )
    .unwrap();
    std::fs::write(
        root.join("lemmas/parcel/simplex.toml"),
        "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"parcel\"\nversion = \"0.1.0\"\nchannel = \"stable\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("lemmas/parcel/mark.sx"),
        "pub fn mark() -> i64 {\n    42\n}\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "v0.1.0"]);
    let first = git(&["rev-parse", "HEAD"]);
    std::fs::write(
        root.join("lemmas/parcel/mark.sx"),
        "pub fn mark() -> i64 {\n    40 + 2\n}\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "patch"]);
    let patch = git(&["rev-parse", "HEAD"]);
    let listing = format!("{first}\trefs/tags/v0.1.0\n{first}\trefs/tags/v0.1.0^{{}}\n");
    let check = |version, head| {
        super::simplex::Stamp {
            root,
            remote: "origin",
            listing: &listing,
            version,
            head,
        }
        .verify()
    };
    check("v0.1.1-rc.1", &patch).expect("unchanged api/abi admits Z patch");
    std::fs::write(
        root.join("lemmas/parcel/mark.sx"),
        "pub fn mark(n: i64) -> i64 {\n    n + 42\n}\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "breaking"]);
    let breaking = git(&["rev-parse", "HEAD"]);
    let refused = check("v0.1.1-rc.1", &breaking).unwrap_err();
    assert!(refused.contains("api fingerprint"), "{refused}");
    check("v0.2.0-rc.1", &breaking).expect("api change admitted on Y minor");
}
