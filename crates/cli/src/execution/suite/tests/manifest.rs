use super::{Fixture, write};
use serde_json::json;

fn aux(fixture: &mut Fixture, path: &str, src: &str) {
    write(
        fixture.root.path(),
        "member/Cargo.toml",
        &format!(
            "[package]\nname='sample'\nversion='0.1.0'\n[[bin]]\nname='keel'\npath='{path}'\n"
        ),
    );
    write(fixture.root.path(), src, "");
    write(fixture.root.path(), "target/debug/deps/keel", "");
    let target = json!({"name":"keel","kind":["bin"],"src_path":fixture.root.path().join(src),"test":true,"doctest":false});
    fixture.metadata["packages"][0]["manifest_path"] =
        json!(fixture.root.path().join("member/Cargo.toml"));
    fixture.metadata["packages"][0]["targets"] = json!([target.clone()]);
    fixture.artifacts.clear();
    fixture.artifacts.push(json!({"reason":"compiler-artifact","package_id":"sample","target":target,"profile":{"test":true},"executable":fixture.root.path().join("target/debug/deps/keel"),"features":[]}));
}

#[test]
fn auxiliary() {
    let mut fixture = Fixture::new();
    aux(&mut fixture, "../scenes/keel.rs", "scenes/keel.rs");
    let plan = fixture.plan().unwrap();
    assert!(plan.fallback.is_empty(), "{:?}", plan.fallback);
    assert_eq!(plan.programs.len(), 1);
    assert_eq!(
        plan.programs[0].directory,
        fixture.root.path().join("member")
    );
}

#[test]
fn escape() {
    let mut fixture = Fixture::new();
    let outside = tempfile::tempdir().unwrap();
    let name = outside.path().file_name().unwrap().to_str().unwrap();
    write(outside.path(), "keel.rs", "");
    aux(&mut fixture, &format!("../../{name}/keel.rs"), "keel.rs");
    let plan = fixture.plan().unwrap();
    assert!(plan.programs.is_empty());
    assert!(
        plan.fallback
            .iter()
            .any(|reason| reason.contains("cannot establish harness"))
    );
}

#[test]
fn unresolved() {
    let mut fixture = Fixture::new();
    aux(&mut fixture, "../scenes/missing.rs", "scenes/keel.rs");
    let plan = fixture.plan().unwrap();
    assert!(plan.programs.is_empty());
    assert!(
        plan.fallback
            .iter()
            .any(|reason| reason.contains("cannot resolve target path"))
    );
}
