use flate2::{Compression, write::GzEncoder};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread::JoinHandle;

pub struct Wharf {
    pub base: String,
    address: SocketAddr,
    server: Option<JoinHandle<()>>,
}

impl Wharf {
    pub fn serve(
        tools: &[(&str, &[u8])],
        mut edit: impl FnMut(&str, &mut Vec<u8>) + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let base = format!("http://{address}");
        let mut files = BTreeMap::new();
        for (name, body) in tools.iter().copied().chain([("plumb", &[][..])]) {
            let version = match name {
                "ectropy" => "v0.23.0",
                _ => "v0.5.0",
            };
            let mut pointer = json!({
                "schema":1, "product":name, "channel":"stable",
                "releaseVersion":version, "commit":"1".repeat(40)
            });
            if name != "plumb" {
                let bytes = archive(name, body);
                let path = format!("/{name}/archive.tar.gz");
                let artifact = json!({
                    "name":format!("{name}-target.tar.gz"), "url":format!("{base}{path}"),
                    "sha256":plumb::depot::sha(&bytes), "size":bytes.len()
                });
                files.insert(path, bytes);
                let mut seal = pointer.clone();
                seal["artifacts"] = json!({"linux-x64":artifact, "darwin-arm64":artifact});
                let bytes = serde_json::to_vec(&seal).unwrap();
                let path = format!("/{name}/v1/releases/stable/{version}/seal.json");
                pointer["seal"] = json!({
                    "name":"seal.json", "url":format!("{base}{path}"),
                    "sha256":plumb::depot::sha(&bytes)
                });
                files.insert(path, bytes);
            }
            files.insert(
                format!("/{name}/v1/channels/stable.json"),
                serde_json::to_vec(&pointer).unwrap(),
            );
        }
        let server = std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut input = BufReader::new(&stream).lines();
                let Some(line) = input.next() else { break };
                let line = line.unwrap();
                let path = line.split_whitespace().nth(1).unwrap();
                input
                    .take_while(|line| !line.as_ref().unwrap().is_empty())
                    .for_each(drop);
                let Some(mut bytes) = files.get(path).cloned() else {
                    write!(
                        stream,
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
                    )
                    .unwrap();
                    continue;
                };
                edit(path, &mut bytes);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                )
                .unwrap();
                stream.write_all(&bytes).unwrap();
            }
        });
        Self {
            base,
            address,
            server: Some(server),
        }
    }
}

impl Drop for Wharf {
    fn drop(&mut self) {
        drop(TcpStream::connect(self.address));
        self.server.take().unwrap().join().unwrap();
    }
}

fn archive(name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o755);
    header.set_size(bytes.len() as u64);
    tar.append_data(&mut header, name, bytes).unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}
