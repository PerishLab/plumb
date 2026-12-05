mod document;

#[path = "../support/mod.rs"]
mod support;

use std::process::Command;

pub(crate) fn fixture() -> tempfile::TempDir {
    let seat = tempfile::tempdir().expect("fixture");
    let root = seat.path();
    let status = Command::new("git")
        .args([
            "-C",
            root.to_str().expect("path should be utf8"),
            "init",
            "-q",
        ])
        .status()
        .expect("git should run");
    assert!(status.success(), "fixture should become a repository");
    support::hooks(root);
    let held = "[identity]\nns = \"plumb\"\n\n\
                [[layout.seat]]\npath = \"charts/*\"\nkind = \"retired\"\n\n\
                [[layout.seat]]\npath = \"skills/*\"\nkind = \"retired\"\n\n\
                [[layout.file]]\nname = [\"AGENTS.md\"]\n";
    std::fs::write(root.join("plumb.toml"), held).expect("fixture should declare itself");
    std::fs::write(root.join("AGENTS.md"), support::CHARTER).expect("fixture charter");
    let status = Command::new("git")
        .current_dir(root)
        .args(["add", "AGENTS.md"])
        .status()
        .expect("stage fixture charter");
    assert!(status.success());
    seat
}
