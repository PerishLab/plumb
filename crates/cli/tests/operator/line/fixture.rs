use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(super) struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    pub(super) fn new() -> Self {
        let rig = Self {
            dir: tempfile::tempdir().expect("rig"),
        };
        std::fs::create_dir_all(rig.bare()).expect("bare");
        std::fs::create_dir_all(rig.work()).expect("work");
        std::fs::create_dir_all(rig.peer()).expect("peer");
        std::fs::create_dir_all(rig.home()).expect("home");
        git(&rig.bare(), &["init", "-q", "--bare"]);
        let url = rig.url();
        for seat in [rig.work(), rig.peer()] {
            git(&seat, &["init", "-q", "-b", "main"]);
            git(&seat, &["remote", "add", "origin", &url]);
        }
        rig
    }

    pub(super) fn bare(&self) -> PathBuf {
        self.dir.path().join("remote.git")
    }

    pub(super) fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    pub(super) fn peer(&self) -> PathBuf {
        self.dir.path().join("peer")
    }

    pub(super) fn home(&self) -> PathBuf {
        self.dir.path().join("simplex")
    }

    pub(super) fn url(&self) -> String {
        format!("file://{}", self.bare().display())
    }

    pub(super) fn write(&self, seat: &Path, path: &str, text: &str) {
        let full = seat.join(path);
        std::fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
        std::fs::write(full, text).expect("write");
    }

    pub(super) fn commit(&self, seat: &Path, message: &str) -> String {
        git(seat, &["add", "."]);
        git(seat, &["commit", "-q", "-m", message]);
        git(seat, &["rev-parse", "HEAD"])
    }

    pub(super) fn push(&self, seat: &Path, reference: &str) {
        git(seat, &["push", "-q", "origin", reference]);
    }

    pub(super) fn tag(&self, seat: &Path, marker: &str) {
        git(seat, &["tag", "-a", marker, "-m", marker]);
        self.push(seat, &format!("refs/tags/{marker}"));
    }

    pub(super) fn snapshot(&self) -> State {
        State {
            status: git(&self.work(), &["status", "--porcelain"]),
            refs: walk(&self.work().join(".git/refs")),
            objects: walk(&self.work().join(".git/objects")),
            home: walk(&self.home()),
        }
    }

    pub(super) fn preflight(&self, args: &[&str]) -> Output {
        let mut full = vec!["release", "preflight"];
        full.extend_from_slice(args);
        super::command::plumb(&self.work(), &full)
            .env("SIMPLEX_HOME", self.home())
            .output()
            .expect("plumb")
    }

    pub(super) fn json(&self, args: &[&str]) -> (bool, serde_json::Value) {
        let mut full = args.to_vec();
        full.push("--json");
        let output = self.preflight(&full);
        let text = String::from_utf8_lossy(&output.stdout);
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!(
                "invalid json ({error}): stdout={text:?} stderr={:?}",
                String::from_utf8_lossy(&output.stderr)
            )
        });
        (output.status.success(), parsed)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct State {
    pub status: String,
    pub refs: BTreeMap<String, Vec<u8>>,
    pub objects: BTreeMap<String, Vec<u8>>,
    pub home: BTreeMap<String, Vec<u8>>,
}

pub(super) fn workspace(rig: &Rig, seat: &Path) {
    rig.write(
        seat,
        "plumb.toml",
        "[identity]\nns = \"probe\"\n[release]\nauthority = \"https://releases.test\"\n[release.simplex]\nlemmas = [\"parcel\"]\n",
    );
    rig.write(
        seat,
        "simplex.toml",
        "schema = \"simplex.workspace/v1\"\nlemmas = [\"parcel\", \"inside\", \"unused\"]\n",
    );
    for name in ["parcel", "inside", "unused"] {
        let dep = if name == "parcel" {
            "\n[dependencies]\ninside = { workspace = \"*\" }\n"
        } else {
            ""
        };
        rig.write(
            seat,
            &format!("lemmas/{name}/simplex.toml"),
            &format!(
                "schema = \"simplex.lemma/v1\"\n\n[lemma]\nscope = \"perish\"\nname = \"{name}\"\nversion = \"0.0.0\"\nchannel = \"stable\"\n{dep}"
            ),
        );
        rig.write(
            seat,
            &format!("lemmas/{name}/mark.sx"),
            "pub fn mark(n: i64) -> i64 {\n    n + 1\n}\n",
        );
    }
}

pub(super) fn installed() -> bool {
    Command::new("simplex")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
}

pub(super) fn git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=Plumb",
            "-c",
            "user.email=plumb@example.invalid",
        ])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn walk(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut held = BTreeMap::new();
    collect(root, root, &mut held);
    held
}

fn collect(base: &Path, dir: &Path, held: &mut BTreeMap<String, Vec<u8>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(base, &path, held);
        } else if path.is_file() {
            let key = path
                .strip_prefix(base)
                .expect("relative")
                .to_string_lossy()
                .into_owned();
            held.insert(key, std::fs::read(&path).expect("read"));
        }
    }
}
