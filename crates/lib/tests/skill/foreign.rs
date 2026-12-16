#[cfg(unix)]
use super::fixture::script;
use super::fixture::{depot, kit, releases, seed, stable};
use plumb::skill::{Action, Ask, Error, Standing};
use std::fs;

#[test]
fn namespace() {
    for good in ["plumb", "simplex", "a", "my-tool-2"] {
        assert!(plumb::skill::valid(good), "{good}");
    }
    for bad in [
        "", "Foo", "../x", "a_b", "a/b", " simplex", "simplex ", "-a", "1a",
    ] {
        assert!(!plumb::skill::valid(bad), "{bad}");
    }
    let dir = tempfile::tempdir().expect("dir");
    let kit = kit(dir.path(), "Foo", "http://127.0.0.1:1");
    let foreign = kit.foreign("http://127.0.0.1:1", "Foo");
    assert!(matches!(
        foreign.status(&stable(Some("v0.9.0"))),
        Err(Error::Product(_))
    ));
}

#[test]
fn explicit() {
    let dir = tempfile::tempdir().expect("dir");
    let source = depot(&[
        seed("simplex", "stable", "v0.9.0", b"# simplex 0.9\n"),
        seed("simplex", "stable", "v0.10.0", b"# simplex 0.10\n"),
        seed("simplex", "rc", "v0.11.0-rc.1", b"# simplex rc\n"),
    ]);
    let kit = kit(dir.path(), "simplex", "http://127.0.0.1:1");
    let foreign = kit.foreign(&source, "simplex");

    let done = foreign
        .install(&stable(Some("v0.9.0")))
        .expect("install explicit");
    assert_eq!(done.kept.len(), 1);
    assert!(dir.path().join("state/skills/simplex.json").is_file());
    assert!(!dir.path().join("state/skills.json").exists());

    let report = foreign.status(&stable(Some("v0.9.0"))).expect("status");
    assert_eq!(report.target.version, "v0.9.0");
    assert_eq!(report.seats[0].state, Standing::Current);
    assert_eq!(report.seats[0].action, Action::None);

    let upgraded = foreign
        .upgrade(&stable(Some("v0.10.0")))
        .expect("upgrade explicit");
    assert_eq!(upgraded.kept.len(), 1);
    assert_eq!(foreign.list().expect("list")[0].version, "v0.10.0");

    let staged = dir.path().join("stage/simplex");
    let rc = foreign
        .stage(&Ask {
            channel: "rc".to_string(),
            version: Some("v0.11.0-rc.1".to_string()),
            path: Some(staged.clone()),
            force: false,
        })
        .expect("stage rc");
    assert_eq!(rc.kept.len(), 1);
    assert!(staged.join("SKILL.md").is_file());
    let mark = fs::read_to_string(staged.join("metadata.json")).expect("marker");
    assert!(mark.contains(r#""keeper": "simplex-stage""#));

    assert!(matches!(
        foreign.status(&stable(Some("v0.11.0-rc.1"))),
        Err(Error::Version(_))
    ));
    assert!(matches!(
        foreign.status(&stable(Some("v9.9.9"))),
        Err(Error::Absent)
    ));
}

#[cfg(unix)]
#[test]
fn probed() {
    let dir = tempfile::tempdir().expect("dir");
    let source = depot(&[seed("simplex", "stable", "v0.9.0", b"# simplex\n")]);
    let authority = releases(
        r#"{"schema":1,"product":"simplex","channel":"stable","releaseVersion":"v0.9.0"}"#,
    );
    let kit = kit(dir.path(), "simplex", &authority);

    for (name, body) in [
        ("tagged", "printf 'simplex v0.9.0\\n'"),
        ("bare", "printf 'simplex 0.9.0\\n'"),
    ] {
        let bin = script(dir.path(), name, body);
        let foreign = kit.foreign(&source, "simplex").binary(&bin);
        let report = foreign.status(&stable(None)).expect("probed status");
        assert_eq!(report.target.version, "v0.9.0");
    }

    for (name, body) in [
        ("fail", "echo broken >&2; exit 2"),
        ("unbound", "printf 'simplex unbound\\n'"),
        ("prerelease", "printf 'simplex v0.9.0-rc.1\\n'"),
        ("wrong", "printf 'other v0.9.0\\n'"),
    ] {
        let bin = script(dir.path(), name, body);
        let foreign = kit.foreign(&source, "simplex").binary(&bin);
        assert!(
            matches!(foreign.status(&stable(None)), Err(Error::Probe(..))),
            "{name} must fail closed"
        );
    }
}

#[test]
fn fallback() {
    let dir = tempfile::tempdir().expect("dir");
    let source = depot(&[seed("simplex", "stable", "v0.9.0", b"# simplex\n")]);
    let missing = dir.path().join("absent-binary");

    let good = releases(
        r#"{"schema":1,"product":"simplex","channel":"stable","releaseVersion":"v0.9.0"}"#,
    );
    let held = kit(dir.path(), "simplex", &good);
    let foreign = held.foreign(&source, "simplex").binary(&missing);
    let done = foreign.install(&stable(None)).expect("fallback install");
    assert_eq!(done.kept.len(), 1);
    assert_eq!(foreign.list().expect("list")[0].version, "v0.9.0");

    let bad = releases(r#"{"schema":2,"channel":"stable","releaseVersion":"v0.9.0"}"#);
    assert!(matches!(
        kit(dir.path(), "simplex", &bad)
            .foreign(&source, "simplex")
            .binary(&missing)
            .status(&stable(None)),
        Err(Error::Schema(2))
    ));

    let channel = releases(r#"{"schema":1,"channel":"beta","releaseVersion":"v0.9.0-beta.1"}"#);
    assert!(matches!(
        kit(dir.path(), "simplex", &channel)
            .foreign(&source, "simplex")
            .binary(&missing)
            .status(&stable(None)),
        Err(Error::Channel(_))
    ));

    let pre = releases(r#"{"schema":1,"channel":"stable","releaseVersion":"v0.9.0-rc.1"}"#);
    assert!(matches!(
        kit(dir.path(), "simplex", &pre)
            .foreign(&source, "simplex")
            .binary(&missing)
            .status(&stable(None)),
        Err(Error::Version(_))
    ));
}

#[test]
fn offline() {
    let dir = tempfile::tempdir().expect("dir");
    let source = depot(&[
        seed("plumb", "stable", "v1.2.3", b"# plumb\n"),
        seed("simplex", "stable", "v0.9.0", b"# simplex\n"),
    ]);
    let plumb = kit(dir.path(), "plumb", "http://127.0.0.1:1");
    plumb
        .depot(&source, "plumb", "v1.2.3")
        .install(&stable(None))
        .expect("plumb install");

    let simplex = kit(dir.path(), "simplex", "http://127.0.0.1:1");
    simplex
        .foreign(&source, "simplex")
        .install(&stable(Some("v0.9.0")))
        .expect("simplex install");

    let missing = dir.path().join("absent-binary");
    let detached = simplex
        .foreign("http://127.0.0.1:1", "simplex")
        .binary(&missing);
    let listed = detached.list().expect("offline list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version, "v0.9.0");

    let removed = detached.uninstall().expect("offline uninstall");
    assert_eq!(removed.kept.len(), 1);
    assert!(detached.list().expect("empty list").is_empty());
    assert!(!dir.path().join("home/.claude/skills/simplex").exists());
    assert!(
        dir.path()
            .join("home/.claude/skills/plumb/SKILL.md")
            .is_file()
    );
    assert_eq!(plumb.list().expect("plumb kept").len(), 1);
}
