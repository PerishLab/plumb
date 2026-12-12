use super::stamp::Stamp;
use std::path::Path;

#[test]
fn bootstrap() {
    let fixture = Fixture::new();
    fixture.write(
        "plumb.toml",
        "[release]\nbinaries = ['simplex']\n[release.simplex]\nbootstrap = true\n",
    );
    fixture.write(
        "simplex.toml",
        "schema = 'simplex.workspace/v1'\nlemmas = ['parcel']\n",
    );
    fixture.write("lemmas/parcel/simplex.toml", "unreadable by simplex");
    let first = fixture.commit("baseline");
    fixture.write("lemmas/parcel/mark.sx", "stage-one syntax");
    let head = fixture.commit("candidate");
    fixture
        .stamp(&first, "v0.1.1-rc.1", &head)
        .expect("binary-only trees skip sealing");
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
    let fixture = Fixture::new();
    fixture.write("plumb.toml", "[release.simplex]\nlemmas = ['parcel']\n");
    fixture.write(
        "simplex.toml",
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\", \"inside\", \"unused\"]\n",
    );
    for name in ["parcel", "inside", "unused"] {
        fixture.write(
            &format!("lemmas/{name}/simplex.toml"),
            &format!(
                "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"{name}\"\nversion = \"0.1.0\"\nchannel = \"stable\"\n{}",
                if name == "parcel" {
                    "\n[dependencies]\ninside = { workspace = \"*\" }\n"
                } else {
                    ""
                }
            ),
        );
        fixture.write(
            &format!("lemmas/{name}/mark.sx"),
            "pub fn mark(n: i64) -> i64 {\n    n + 1\n}\n",
        );
    }
    let first = fixture.commit("v0.1.0");
    fixture.write(
        "lemmas/inside/mark.sx",
        "pub fn mark(n: i64, m: i64) -> i64 {\n    n + m\n}\n",
    );
    fixture.write("lemmas/unused/mark.sx", "unbuildable");
    let patch = fixture.commit("private changes");
    fixture
        .stamp(&first, "v0.1.1-rc.1", &patch)
        .expect("private changes admit Z patch");

    fixture.write(
        "lemmas/parcel/mark.sx",
        "pub fn mark(n: i64, m: i64) -> i64 {\n    n + m\n}\n",
    );
    let breaking = fixture.commit("public change");
    let refused = fixture.stamp(&first, "v0.1.1-rc.1", &breaking).unwrap_err();
    assert!(refused.contains("api fingerprint"), "{refused}");
    fixture
        .stamp(&first, "v0.2.0-rc.1", &breaking)
        .expect("api change admitted on Y minor");

    fixture.write("plumb.toml", "[release.simplex]\nlemmas = []\n");
    let removed = fixture.commit("remove registry publication");
    let refused = fixture.stamp(&first, "v0.1.1-rc.1", &removed).unwrap_err();
    assert!(refused.contains("removes lemma perish/parcel"), "{refused}");
    fixture
        .stamp(&first, "v0.2.0-rc.1", &removed)
        .expect("removal admitted on Y minor");
}

struct Fixture(tempfile::TempDir);

impl Fixture {
    fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        fixture.git(&["init", "-q", "-b", "main"]);
        fixture
    }

    fn root(&self) -> &Path {
        self.0.path()
    }

    fn stamp(&self, first: &str, version: &str, head: &str) -> Result<(), String> {
        let listing = format!("{first}\trefs/tags/v0.1.0\n{first}\trefs/tags/v0.1.0^{{}}\n");
        Stamp {
            root: self.root(),
            remote: "origin",
            listing: &listing,
            version,
            head,
        }
        .verify()
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.root().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn commit(&self, message: &str) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn git(&self, args: &[&str]) -> String {
        let out = plumb::config::detached("git")
            .args([
                "-c",
                "user.name=Plumb",
                "-c",
                "user.email=plumb@example.invalid",
            ])
            .args(args)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
}
