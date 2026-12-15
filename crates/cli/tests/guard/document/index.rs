use super::{INDEXED, NOTED, Repository, WRONG, home, transitional};

#[test]
fn index() {
    let repo = Repository::new();
    let transitional = transitional();
    let strict = home();
    repo.git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/PerishLab/plumb.git",
    ]);
    for (name, wanted) in [
        ("plumb", &[][..]),
        ("simplex", &[][..]),
        ("rogue", &[(INDEXED, WRONG)][..]),
        ("actions", &[(INDEXED, WRONG)][..]),
        ("shumi", &[(INDEXED, WRONG)][..]),
    ] {
        repo.git(&[
            "remote",
            "set-url",
            "origin",
            &format!("git@github.com:PerishLab/{name}.git"),
        ]);
        repo.write("plumb.toml", &format!("[identity]\nns = \"{name}\"\n"));
        repo.expect(transitional.path(), wanted);
        repo.expect(strict.path(), wanted);
    }
    for name in ["enigma", "wangluo", "wenzi"] {
        repo.git(&[
            "remote",
            "set-url",
            "origin",
            &format!("git@github.com:PerishLab/{name}.git"),
        ]);
        repo.write("plumb.toml", &format!("[identity]\nns = \"{name}\"\n"));
        repo.expect(transitional.path(), &[(INDEXED, WRONG)]);
        repo.expect(strict.path(), &[]);
    }
    repo.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/PerishLab/plumb",
    ]);
    repo.write("plumb.toml", "");
    repo.expect(transitional.path(), &[(INDEXED, NOTED)]);
    repo.expect(strict.path(), &[(INDEXED, WRONG)]);
    repo.git(&[
        "remote",
        "set-url",
        "origin",
        "https://github.com/PerishLab/.github",
    ]);
    repo.expect(strict.path(), &[]);
}

#[test]
fn outside() {
    let repo = Repository::new();
    let transitional = transitional();
    let strict = home();
    repo.git(&[
        "remote",
        "add",
        "origin",
        "https://github.com/other/PerishLab",
    ]);
    repo.write("plumb.toml", "[identity]\nns = \"specimen\"\n");
    repo.expect(transitional.path(), &[]);
    repo.expect(strict.path(), &[(INDEXED, WRONG)]);
    repo.write("plumb.toml", "[identity]\nns = \"actions\"\n");
    repo.expect(transitional.path(), &[(INDEXED, WRONG)]);
}
