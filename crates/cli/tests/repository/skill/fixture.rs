use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};

pub struct Seed<'a> {
    pub product: &'a str,
    pub channel: &'a str,
    pub version: &'a str,
    pub body: &'a [u8],
}

pub struct Harness<'a> {
    pub data: &'a Path,
    pub user: &'a Path,
    pub source: &'a str,
    pub releases: &'a str,
    pub path: Option<&'a Path>,
}

impl Harness<'_> {
    pub fn run(&self, arguments: &[&str]) -> Output {
        crate::support::widths(self.data);
        let mut command = Command::new(env!("CARGO_BIN_EXE_plumb"));
        command
            .env("PLUMB_HOME", self.data)
            .env("HOME", self.user)
            .env("USERPROFILE", self.user)
            .env("PLUMB_RULES_SOURCE", self.source)
            .env("PLUMB_RELEASES", self.releases)
            .args(arguments);
        if let Some(dir) = self.path {
            command.env("PATH", dir);
        }
        command.output().expect("plumb")
    }
}

pub fn seed<'a>(product: &'a str, channel: &'a str, version: &'a str, body: &'a [u8]) -> Seed<'a> {
    Seed {
        product,
        channel,
        version,
        body,
    }
}

pub fn depot(entries: &[Seed<'_>]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let source = format!("http://127.0.0.1:{port}");
    let mut routes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for entry in entries {
        let manifest = plumb::depot::v3::Manifest::new(
            plumb::depot::v3::Identity {
                product: entry.product.into(),
                channel: entry.channel.into(),
                version: entry.version.into(),
                marker: plumb::depot::v3::Marker {
                    name: entry.version.into(),
                    sha256: "a".repeat(64),
                },
                kind: plumb::depot::v3::Kind::Skill,
            },
            vec![plumb::depot::v3::Entry {
                path: "SKILL.md".into(),
                sha256: plumb::depot::sha(entry.body),
                size: entry.body.len() as u64,
                media: "text/plain".into(),
                executable: false,
            }],
        )
        .expect("manifest");
        let pointer = plumb::depot::v3::Pointer::new(
            &manifest,
            plumb::depot::v3::Publication {
                source: &source,
                prior: None,
                created: "2026-09-01T01:02:03Z".into(),
            },
        )
        .expect("pointer");
        let route = plumb::depot::v3::Route::new(
            entry.channel,
            plumb::depot::v3::Kind::Skill,
            entry.version,
        );
        let latest = plumb::depot::v3::latest(route).expect("latest");
        let leaf = plumb::depot::v3::manifest(&source, route, &pointer.generation)
            .expect("manifest url")
            .strip_prefix(&source)
            .expect("prefix")
            .to_string();
        let object = leaf.replace(plumb::depot::v3::LEAF, "objects/SKILL.md");
        routes.insert(format!("/{latest}"), pointer.encode().expect("pointer"));
        routes.insert(leaf, manifest.encode().expect("manifest"));
        routes.insert(object, entry.body.to_vec());
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = [0u8; 2048];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let head = String::from_utf8_lossy(&buffer[..read]);
            let path = head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("");
            let response = match routes.get(path) {
                Some(body) => {
                    let mut out = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    out.extend_from_slice(body);
                    out
                }
                None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_vec(),
            };
            let _ = stream.write_all(&response);
        }
    });
    source
}

pub fn authority(body: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let payload = body.as_bytes().to_vec();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            let mut out = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            )
            .into_bytes();
            out.extend_from_slice(&payload);
            let _ = stream.write_all(&out);
        }
    });
    format!("http://127.0.0.1:{port}")
}
