use super::{Home, ORIGIN, Server};
use plumb::specs::Seal;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn write(dir: &Path, path: &str, body: &[u8]) {
    let target = dir.join(path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(target, body).unwrap();
}

#[test]
fn replacement() {
    let server = Server::open();
    let initial = BTreeMap::from([("unit/mark.sx".into(), b"old\n".to_vec())]);
    server.publish("v1.0.0", &initial);

    let dir = tempfile::tempdir().unwrap();
    let home = Home(dir.path());
    let root = tempfile::tempdir().unwrap();
    let manifest = root.path().join("plumb.toml");
    fs::write(
        &manifest,
        format!("[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"{ORIGIN}\"\nversion = \"v1.0.0\"\n"),
    )
    .unwrap();
    let seat = root.path().to_str().unwrap();

    home.invoke(
        &server.endpoint,
        &[
            "specs",
            "lodge",
            seat,
            "--issue",
            "9",
            "--retire",
            "unit/mark.sx",
            "--bind",
        ],
    );
    let before = fs::read_to_string(&manifest).unwrap();
    let empty = home.raw(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--version",
            "v1.1.0",
            "--audit",
            "replace",
            "--publish",
            "--bind",
        ],
    );
    assert!(!empty.status.success());
    assert_eq!(fs::read_to_string(&manifest).unwrap(), before);

    let extra = tempfile::tempdir().unwrap();
    write(extra.path(), "replacement.sx", b"new\n");
    let folded = home.invoke(
        &server.endpoint,
        &[
            "specs",
            "fold",
            seat,
            "--version",
            "v1.1.0",
            "--audit",
            "replace",
            "--overlay",
            extra.path().to_str().unwrap(),
            "--publish",
            "--bind",
            "--json",
        ],
    );
    assert!(folded.contains("v1.1.0"), "{folded}");
    assert!(folded.contains("replacement.sx"), "{folded}");
    assert!(folded.contains("unit/mark.sx"), "{folded}");

    let after = fs::read_to_string(&manifest).unwrap();
    assert!(!after.contains("[release.specs.issues]"), "{after}");
    let target = plumb::specs::declare(&after).unwrap().unwrap();
    assert_eq!(target.version.as_deref(), Some("v1.1.0"));
    assert!(target.issues.is_empty());

    let bytes = server
        .routed(ORIGIN, &format!("{ORIGIN}/v1/plumb/baselines/v1.1.0.json"))
        .unwrap()
        .unwrap();
    let seal = Seal::parse(&bytes).unwrap();
    assert_eq!(seal.members.len(), 1);
    assert_eq!(seal.members[0].path, "replacement.sx");
    assert_eq!(seal.folded.unwrap().retired, vec!["unit/mark.sx"]);
    server.stop();
}

struct Clash<'a> {
    name: &'a str,
    left: Option<(&'a str, &'a [u8])>,
    drop: Option<&'a str>,
    right: Option<(&'a str, &'a [u8])>,
    gone: Option<&'a str>,
    path: &'a str,
}

struct Lodge<'a> {
    endpoint: &'a str,
    seat: &'a str,
    issue: u64,
    unit: Option<(&'a str, &'a [u8])>,
    retire: Option<&'a str>,
}

fn lodge(home: &Home<'_>, input: &Lodge<'_>) {
    let scratch = tempfile::tempdir().unwrap();
    let number = input.issue.to_string();
    let mut args = vec!["specs", "lodge", input.seat, "--issue", &number, "--bind"];
    let folder = scratch.path().to_str().unwrap();
    if let Some((path, body)) = input.unit {
        write(scratch.path(), path, body);
        args.extend(["--dir", folder]);
    }
    if let Some(path) = input.retire {
        args.extend(["--retire", path]);
    }
    home.invoke(input.endpoint, &args);
}

#[test]
fn conflicts() {
    let cases = [
        Clash {
            name: "modify+modify",
            left: Some(("unit/shared.sx", b"one\n")),
            drop: None,
            right: Some(("unit/shared.sx", b"two\n")),
            gone: None,
            path: "unit/shared.sx",
        },
        Clash {
            name: "add+add",
            left: Some(("unit/fresh.sx", b"one\n")),
            drop: None,
            right: Some(("unit/fresh.sx", b"two\n")),
            gone: None,
            path: "unit/fresh.sx",
        },
        Clash {
            name: "modify+retire",
            left: Some(("unit/shared.sx", b"one\n")),
            drop: None,
            right: None,
            gone: Some("unit/shared.sx"),
            path: "unit/shared.sx",
        },
        Clash {
            name: "retire+retire",
            left: None,
            drop: Some("unit/shared.sx"),
            right: None,
            gone: Some("unit/shared.sx"),
            path: "unit/shared.sx",
        },
    ];

    for case in cases {
        let server = Server::open();
        let files = BTreeMap::from([
            ("unit/keep.sx".into(), b"keep\n".to_vec()),
            ("unit/shared.sx".into(), b"shared\n".to_vec()),
        ]);
        server.publish("v1.0.0", &files);

        let dir = tempfile::tempdir().unwrap();
        let home = Home(dir.path());
        let root = tempfile::tempdir().unwrap();
        let manifest = root.path().join("plumb.toml");
        fs::write(
            &manifest,
            format!("[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"{ORIGIN}\"\nversion = \"v1.0.0\"\n"),
        )
        .unwrap();
        let seat = root.path().to_str().unwrap();

        lodge(
            &home,
            &Lodge {
                endpoint: &server.endpoint,
                seat,
                issue: 12,
                unit: case.left,
                retire: case.drop,
            },
        );
        lodge(
            &home,
            &Lodge {
                endpoint: &server.endpoint,
                seat,
                issue: 25,
                unit: case.right,
                retire: case.gone,
            },
        );
        let before = fs::read_to_string(&manifest).unwrap();
        let output = home.raw(
            &server.endpoint,
            &[
                "specs",
                "fold",
                seat,
                "--version",
                "v1.1.0",
                "--audit",
                "conflict",
                "--publish",
                "--bind",
            ],
        );
        assert!(!output.status.success(), "{}", case.name);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("#12") && stderr.contains("#25") && stderr.contains(case.path),
            "{}: {stderr}",
            case.name
        );
        assert_eq!(fs::read_to_string(&manifest).unwrap(), before);
        server.stop();
    }
}
