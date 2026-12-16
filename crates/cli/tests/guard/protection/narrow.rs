use super::fixture::{Fixture, action, success};

#[test]
fn narrow() {
    let fixture = Fixture::new();
    fixture.policy(true, true);
    let base = success(fixture.run());
    let lock = action(&base, "guard/lock");
    let rust = action(&base, "guard/rust");

    fixture.put("AGENTS.md", "# Agent Charter\n");
    fixture.put("README.md", "# Readme\n");
    fixture.git(&["add", "."]);
    let docs = success(fixture.run());
    assert_eq!(action(&docs, "guard/lock"), lock);
    assert_eq!(action(&docs, "guard/rust"), rust);

    fixture.put("src/lib.rs", "pub fn answer() -> u8 {\n    43\n}\n");
    fixture.git(&["add", "."]);
    let source = success(fixture.run());
    assert_ne!(action(&source, "guard/lock")["input"], lock["input"]);

    let manifest = std::fs::read_to_string(fixture.root.path().join("Cargo.toml")).unwrap();
    fixture.put("Cargo.toml", &format!("{manifest}other=[]\n"));
    fixture.git(&["add", "."]);
    let cargo = success(fixture.run());
    assert_ne!(
        action(&cargo, "guard/lock")["input"],
        action(&source, "guard/lock")["input"]
    );

    let locks = std::fs::read_to_string(fixture.root.path().join("Cargo.lock")).unwrap();
    fixture.put(
        "Cargo.lock",
        &format!("{locks}\n[metadata]\nprobe = \"1\"\n"),
    );
    fixture.git(&["add", "."]);
    let locked = success(fixture.run());
    assert_ne!(
        action(&locked, "guard/lock")["input"],
        action(&cargo, "guard/lock")["input"]
    );

    fixture.put("notes/grant.txt", "initial grant\n");
    fixture.put(
        "ectropy.toml",
        "[[ban]]\nsyntax=\"lock\"\npaths=[\"src/**\"]\n[[grant]]\nsyntax=\"lock\"\npaths=[\"notes/grant.txt\"]\n",
    );
    fixture.git(&["add", "."]);
    let granted = success(fixture.run());
    assert_ne!(
        action(&granted, "guard/lock")["input"],
        action(&locked, "guard/lock")["input"]
    );

    fixture.put("notes/grant.txt", "edited grant\n");
    fixture.git(&["add", "."]);
    let edited = success(fixture.run());
    assert_ne!(
        action(&edited, "guard/lock")["input"],
        action(&granted, "guard/lock")["input"]
    );

    let plumb = std::fs::read_to_string(fixture.root.path().join("plumb.toml")).unwrap();
    fixture.put("plumb.toml", &format!("[identity]\nns=\"probe\"\n{plumb}"));
    fixture.git(&["add", "."]);
    let changed = success(fixture.run());
    assert_ne!(
        action(&changed, "guard/lock")["input"],
        action(&edited, "guard/lock")["input"]
    );
}
