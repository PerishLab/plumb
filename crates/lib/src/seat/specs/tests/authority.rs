use super::super::{check, declare, source};

#[test]
fn derived() {
    let text =
        "[identity]\nns = \"plumb\"\n[release]\nauthority = \"https://releases.plumb.perish.uk\"\n";
    assert_eq!(
        source(text).expect("source"),
        "https://specs.plumb.perish.uk"
    );
    let plain = "[identity]\nns = \"plumb\"\n";
    assert_eq!(
        source(plain).expect("default"),
        "https://specs.plumb.perish.uk"
    );
    let shifted = "[identity]\nns = \"plumb\"\n[release]\nauthority = \"https://releases.plumb.example.com\"\n";
    assert_eq!(
        source(shifted).expect("domain"),
        "https://specs.plumb.example.com"
    );
}

#[test]
fn declared() {
    let text = "[identity]\nns = \"plumb\"\n[release]\nauthority = \"https://releases.plumb.perish.uk\"\n[release.specs]\nsource = \"https://specs.plumb.example.com\"\n";
    assert_eq!(
        source(text).expect("declared"),
        "https://specs.plumb.example.com"
    );
    assert!(check("http://127.0.0.1:9", "plumb").is_err());
    assert!(check("http://localhost:8080", "plumb").is_err());
    assert!(check("http://specs.plumb.perish.uk", "plumb").is_err());
    assert!(check("https://specs.other.perish.uk", "plumb").is_err());
    assert!(check("https://specs.plumb.EXAMPLE.COM", "plumb").is_err());
    assert!(check("http://10.0.0.1:9", "plumb").is_err());
    let loopback = "[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"http://127.0.0.1:9\"\n";
    assert!(source(loopback).is_err());
    let path = "[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"https://specs.plumb.perish.uk/path\"\n";
    assert!(source(path).is_err());
}

#[test]
fn query() {
    let absent = "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\n";
    assert!(declare(absent).expect("absent").is_none());

    let first = "a".repeat(64);
    let second = "b".repeat(64);
    let third = "c".repeat(64);
    let pinned = format!(
        "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\n[release.specs]\nversion = \"v1.2.3\"\n[release.specs.issues]\n100 = \"{third}\"\n9 = \"{first}\"\n42 = \"{second}\"\n"
    );
    let target = declare(&pinned).expect("pinned").expect("some");
    assert_eq!(target.origin, "https://specs.simplex.perish.uk");
    let query = target.query(&|_| Ok(None)).expect("explicit");
    assert_eq!(query.version, "v1.2.3");
    assert_eq!(
        query
            .issues
            .iter()
            .map(|issue| (issue.number, issue.generation.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (9, first.as_str()),
            (42, second.as_str()),
            (100, third.as_str()),
        ]
    );

    let floating = "[identity]\nns = \"simplex\"\n[release]\nauthority = \"https://releases.simplex.perish.uk\"\n[release.specs]\n";
    let target = declare(floating).expect("floating").expect("some");
    let fetch = |url: &str| {
        if url == "https://releases.simplex.perish.uk/v1/channels/stable.json" {
            Ok(Some(
                br#"{"schema":1,"channel":"stable","releaseVersion":"v0.2.0"}"#.to_vec(),
            ))
        } else {
            Ok(None)
        }
    };
    let resolved = target.query(&fetch).expect("stable");
    assert_eq!(resolved.version, "v0.2.0");
    assert!(resolved.issues.is_empty());

    assert!(target.query(&|_| Ok(None)).is_err());
    assert!(
        target
            .query(&|_| Ok(Some(
                br#"{"channel":"stable","releaseVersion":"v0.2.0-rc.1"}"#.to_vec()
            )))
            .is_err()
    );
    assert!(
        target
            .query(&|_| Ok(Some(
                br#"{"channel":"beta","releaseVersion":"v0.2.0"}"#.to_vec()
            )))
            .is_err()
    );

    let orphan = "[identity]\nns = \"simplex\"\n[release.specs]\n";
    assert!(
        declare(orphan)
            .expect("orphan")
            .expect("some")
            .query(&|_| Ok(None))
            .is_err()
    );
    for bad in [
        "[identity]\nns = \"simplex\"\n[release.specs]\nissue = 7\n".to_string(),
        format!("[identity]\nns = \"simplex\"\n[release.specs]\ngeneration = \"{first}\"\n"),
        format!(
            "[identity]\nns = \"simplex\"\n[release.specs]\nissue = 7\ngeneration = \"{first}\"\n"
        ),
        format!("[identity]\nns = \"simplex\"\n[release.specs.issues]\n0 = \"{first}\"\n"),
        format!("[identity]\nns = \"simplex\"\n[release.specs.issues]\n01 = \"{first}\"\n"),
        format!("[identity]\nns = \"simplex\"\n[release.specs.issues]\n\"+1\" = \"{first}\"\n"),
        format!("[identity]\nns = \"simplex\"\n[release.specs.issues]\n\"-1\" = \"{first}\"\n"),
        format!("[identity]\nns = \"simplex\"\n[release.specs.issues]\nabc = \"{first}\"\n"),
        "[identity]\nns = \"simplex\"\n[release.specs.issues]\n7 = \"deadbeef\"\n".to_string(),
        "[identity]\nns = \"simplex\"\n[release.specs]\nversion = \"1.0.0\"\n".to_string(),
        "[identity]\nns = \"simplex\"\n[release.specs]\nversion = \"v1.0.0-rc.1\"\n".to_string(),
    ] {
        assert!(declare(&bad).is_err(), "{bad}");
    }
}

#[test]
fn bucket() {
    use super::super::Manifest;

    let identity = "[identity]\nns = 'unit-lab'\n";
    let declared = |origin| format!("{identity}[release.specs]\nsource = '{origin}'\n");
    let canonical = declared("https://specs.unit-lab.perish.uk");
    assert_eq!(
        Manifest::parse(&canonical).unwrap().bucket(None).unwrap(),
        "perish-unit-lab-specs"
    );
    for text in [
        identity.to_string(),
        declared("https://specs.unit-lab.example.org"),
        declared("https://specs.other.perish.uk"),
        declared("https://specs.unit-lab.perish.uk/"),
        declared("http://specs.unit-lab.perish.uk"),
    ] {
        let held = Manifest::parse(&text).unwrap();
        assert!(
            held.bucket(None)
                .unwrap_err()
                .contains("PLUMB_SPECS_BUCKET")
        );
        assert_eq!(held.bucket(Some("custom".into())).unwrap(), "custom");
    }
}
