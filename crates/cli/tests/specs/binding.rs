use super::{Home, ORIGIN, Server, host, manifest};
use std::fs;

#[test]
fn lossless() {
    let server = Server::open();
    let root = tempfile::tempdir().unwrap();
    let units = tempfile::tempdir().unwrap();
    fs::write(units.path().join("unit.sx"), "unit\n").unwrap();
    let home = Home(root.path());
    let target = root.path().join("plumb.toml");
    let old = "a".repeat(64);
    let text = format!(
        "# opening\r\n[identity]\r\nns='plumb'\r\n\r\n[release . 'specs'] # keep\r\nsource  = '{ORIGIN}'\r\n\r\n[release.specs.issues]\r\n100 = '{old}' # hundred\r\n42 = '{old}' # pin\r\n\r\n[other]\nflag = true # end"
    );
    fs::write(&target, &text).unwrap();
    let args = [
        "specs",
        "lodge",
        root.path().to_str().unwrap(),
        "--issue",
        "42",
        "--dir",
        units.path().to_str().unwrap(),
    ];
    let first = home.command(&server.endpoint, &args).output().unwrap();
    assert!(first.status.success(), "{first:?}");
    assert_eq!(fs::read_to_string(&target).unwrap(), text);
    let key = String::from_utf8(first.stdout).unwrap();
    let generation = key
        .trim()
        .rsplit('/')
        .next()
        .unwrap()
        .trim_end_matches(".json");
    let bound = home
        .command(&server.endpoint, &args)
        .arg("--bind")
        .output()
        .unwrap();
    assert!(bound.status.success(), "{bound:?}");
    assert_eq!(bound.stdout, key.as_bytes());
    let updated = fs::read_to_string(&target).unwrap();
    assert!(updated.contains("# opening"), "{updated}");
    assert!(updated.contains("# keep"), "{updated}");
    assert!(updated.contains("[other]\nflag = true # end"), "{updated}");
    let pos42 = updated.find(&format!("42 = \"{generation}\"")).unwrap();
    let pos100 = updated.find(&format!("100 = '{old}'")).unwrap();
    assert!(pos42 < pos100, "{updated}");
    server.stop();
}

#[test]
fn ordered() {
    let server = Server::open();
    let root = tempfile::tempdir().unwrap();
    let units = tempfile::tempdir().unwrap();
    fs::write(units.path().join("unit.sx"), "unit\n").unwrap();
    let home = Home(root.path());
    let target = root.path().join("plumb.toml");

    let legacy = format!(
        "[identity]\nns = 'plumb'\n[release.specs]\nsource = '{ORIGIN}'\nissue = 1\ngeneration = '{}'\n",
        "a".repeat(64)
    );
    fs::write(&target, &legacy).unwrap();
    let refused = home.raw(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            root.path().to_str().unwrap(),
            "--issue",
            "9",
            "--dir",
            units.path().to_str().unwrap(),
            "--bind",
        ],
    );
    assert!(!refused.status.success());

    manifest(root.path(), ORIGIN);
    for (number, ch) in [("100", "a"), ("9", "b"), ("42", "c")] {
        let generation = ch.repeat(64);
        home.invoke(
            &server.endpoint,
            &[
                "specs",
                "lodge",
                root.path().to_str().unwrap(),
                "--issue",
                number,
                "--dir",
                units.path().to_str().unwrap(),
                "--generation",
                &generation,
                "--bind",
            ],
        );
    }
    let text = fs::read_to_string(&target).unwrap();
    let p9 = text.find("9 = ").expect("9");
    let p42 = text.find("42 = ").expect("42");
    let p100 = text.find("100 = ").expect("100");
    assert!(p9 < p42 && p42 < p100, "{text}");
    let declared = plumb::specs::declare(&text).unwrap().unwrap();
    let numbers: Vec<u64> = declared.issues.iter().map(|bound| bound.number).collect();
    assert_eq!(numbers, vec![9, 42, 100]);
    server.stop();
}

#[test]
fn corruption() {
    let server = Server::open();
    let root = tempfile::tempdir().unwrap();
    manifest(root.path(), ORIGIN);
    let target = root.path().join("plumb.toml");
    let original = fs::read(&target).unwrap();
    let units = tempfile::tempdir().unwrap();
    fs::write(units.path().join("unit.sx"), "unit\n").unwrap();
    let home = Home(root.path());
    let generation = "b".repeat(64);
    let key = format!("v1/plumb/issues/7/{generation}.json");
    host::poke(server.address, "/corrupt", key.as_bytes());
    let result = home.raw(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            root.path().to_str().unwrap(),
            "--issue",
            "7",
            "--dir",
            units.path().to_str().unwrap(),
            "--generation",
            &generation,
            "--bind",
        ],
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("readback verification"));
    assert_eq!(fs::read(&target).unwrap(), original);
    server.stop();
}

#[test]
fn refusal() {
    let server = Server::open();
    let root = tempfile::tempdir().unwrap();
    manifest(root.path(), "https://specs.other.perish.uk");
    let units = tempfile::tempdir().unwrap();
    fs::write(units.path().join("unit.sx"), "unit\n").unwrap();
    let home = Home(root.path());
    let args = [
        "specs",
        "lodge",
        root.path().to_str().unwrap(),
        "--issue",
        "7",
        "--dir",
        units.path().to_str().unwrap(),
        "--bind",
    ];
    let result = home.command(&server.endpoint, &args).output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("PLUMB_SPECS_BUCKET is unset"));
    assert!(!server.mark.load(std::sync::atomic::Ordering::Relaxed));
    let key = home.invoke(&server.endpoint, &args);
    let generation = key
        .trim()
        .split('/')
        .next_back()
        .unwrap()
        .trim_end_matches(".json");
    let text = fs::read_to_string(root.path().join("plumb.toml")).unwrap();
    assert!(
        text.contains(&format!("[release.specs.issues]\n7 = \"{generation}\"")),
        "{text}"
    );
    server.stop();
}

#[test]
fn shapes() {
    let server = Server::open();
    let root = tempfile::tempdir().unwrap();
    let units = tempfile::tempdir().unwrap();
    fs::write(units.path().join("unit.sx"), "unit\n").unwrap();
    let target = root.path().join("plumb.toml");
    let home = Home(root.path());
    let generation = "c".repeat(64);
    let args = [
        "specs",
        "lodge",
        root.path().to_str().unwrap(),
        "--issue",
        "19",
        "--dir",
        units.path().to_str().unwrap(),
        "--generation",
        &generation,
        "--bind",
    ];
    let identity = "[identity]\nns = 'plumb'\n";
    for text in [
        identity.to_string(),
        format!("{identity}[release.specs] # header"),
        format!("{identity}[release] # table\nspecs.source = '{ORIGIN}' # origin"),
        format!("release.specs.source = '{ORIGIN}' # origin\n{identity}"),
        format!("release = {{ specs = {{ source = '{ORIGIN}' }} }} # inline\n{identity}"),
        format!("release = {{ specs.source = '{ORIGIN}' }} # inline dotted\n{identity}"),
    ] {
        fs::write(&target, &text).unwrap();
        home.invoke(&server.endpoint, &args);
        let bound = fs::read_to_string(&target).unwrap();
        let manifest = plumb::specs::declare(&bound).unwrap().unwrap();
        assert_eq!(manifest.issues.len(), 1, "{bound}");
        assert_eq!(manifest.issues[0].number, 19, "{bound}");
        assert_eq!(manifest.issues[0].generation, generation, "{bound}");
        for line in text.lines().filter(|line| !line.starts_with("release =")) {
            assert!(bound.lines().any(|held| held == line), "{bound}");
        }
    }
    server.stop();
}
