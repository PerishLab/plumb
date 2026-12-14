use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Message {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn intake(stream: &mut TcpStream) -> Option<Message> {
    let mut bytes = Vec::new();
    let mut part = [0u8; 2048];
    let split = loop {
        let count = stream.read(&mut part).ok()?;
        if count == 0 {
            return None;
        }
        bytes.extend_from_slice(&part[..count]);
        if let Some(index) = bytes.windows(4).position(|held| held == b"\r\n\r\n") {
            break index;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..split]);
    let mut lines = head.lines();
    let mut parts = lines.next()?.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
    }
    let length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    while bytes.len() < split + 4 + length {
        let count = stream.read(&mut part).ok()?;
        if count == 0 {
            return None;
        }
        bytes.extend_from_slice(&part[..count]);
    }
    let body = bytes[split + 4..split + 4 + length].to_vec();
    Some(Message {
        method,
        path,
        headers,
        body,
    })
}

fn reply(stream: &mut TcpStream, status: u16, reason: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn locate(path: &str) -> String {
    let path = path.split('?').next().unwrap_or(path);
    let path = path.trim_start_matches('/');
    path.strip_prefix("specs/")
        .or_else(|| path.strip_prefix("perish-plumb-specs/"))
        .unwrap_or(path)
        .to_string()
}

fn authentic(headers: &BTreeMap<String, String>) -> bool {
    headers
        .get("authorization")
        .is_some_and(|value| value.contains("AWS4-HMAC-SHA256"))
}

fn precondition(headers: &BTreeMap<String, String>) -> bool {
    headers
        .get("if-none-match")
        .is_some_and(|value| value == "*")
}

pub(super) struct Host {
    objects: BTreeMap<String, Vec<u8>>,
    gets: Arc<AtomicUsize>,
    mark: Arc<AtomicBool>,
    race: Option<String>,
    corrupt: Option<String>,
}

impl Host {
    fn flip(body: &mut [u8]) {
        if let Some(first) = body.first_mut() {
            *first ^= 0xff;
        }
    }

    fn spoil(&mut self, body: &[u8]) {
        let key = String::from_utf8_lossy(body).into_owned();
        if let Some(held) = self.objects.get_mut(&key) {
            Self::flip(held);
        }
    }

    fn store(&mut self, stream: &mut TcpStream, message: &Message, key: &str) {
        if !authentic(&message.headers) || !precondition(&message.headers) {
            reply(stream, 400, "Bad Request", b"signature");
            return;
        }
        self.mark.store(true, Ordering::Relaxed);
        if self.race.as_deref() == Some(key) {
            self.race = None;
            let mut seal = plumb::specs::Seal::parse(&message.body).expect("overlay");
            seal.issue = Some(999);
            self.objects
                .insert(key.to_string(), seal.encode().expect("race"));
        }
        if self.objects.contains_key(key) {
            reply(stream, 412, "Precondition Failed", b"");
            return;
        }
        self.objects.insert(key.to_string(), message.body.clone());
        if self.corrupt.as_deref() == Some(key) {
            self.corrupt = None;
            self.spoil(key.as_bytes());
        }
        reply(stream, 200, "OK", b"");
    }

    fn load(&self, stream: &mut TcpStream, path: &str, key: &str) {
        if path.starts_with("/v1/") {
            self.gets.fetch_add(1, Ordering::Relaxed);
        }
        match self.objects.get(key) {
            Some(body) => reply(stream, 200, "OK", body),
            None => reply(stream, 404, "Not Found", b""),
        }
    }

    fn route(&mut self, stream: &mut TcpStream, message: Message) -> bool {
        match message.path.as_str() {
            "/stop" => {
                reply(stream, 200, "OK", b"stopped");
                false
            }
            "/mutate" => {
                self.spoil(&message.body);
                reply(stream, 200, "OK", b"mutated");
                true
            }
            "/race" => {
                self.race = Some(String::from_utf8(message.body).expect("key"));
                reply(stream, 200, "OK", b"armed");
                true
            }
            "/corrupt" => {
                self.corrupt = Some(String::from_utf8(message.body).expect("key"));
                reply(stream, 200, "OK", b"armed");
                true
            }
            path => {
                let key = locate(path);
                match message.method.as_str() {
                    "PUT" => self.store(stream, &message, &key),
                    "GET" => self.load(stream, path, &key),
                    _ => reply(stream, 405, "Method Not Allowed", b""),
                }
                true
            }
        }
    }

    pub(super) fn serve(listener: TcpListener, gets: Arc<AtomicUsize>, mark: Arc<AtomicBool>) {
        let mut host = Self {
            objects: BTreeMap::new(),
            gets,
            mark,
            race: None,
            corrupt: None,
        };
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let Some(message) = intake(&mut stream) else {
                continue;
            };
            if !host.route(&mut stream, message) {
                break;
            }
        }
    }
}

pub(super) struct Server {
    pub(super) address: SocketAddr,
    pub(super) endpoint: String,
    pub(super) gets: Arc<AtomicUsize>,
    pub(super) mark: Arc<AtomicBool>,
}

impl Server {
    pub(super) fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        let endpoint = format!("http://{address}");
        let gets = Arc::new(AtomicUsize::new(0));
        let mark = Arc::new(AtomicBool::new(false));
        std::thread::spawn({
            let gets = gets.clone();
            let mark = mark.clone();
            move || Host::serve(listener, gets, mark)
        });
        Self {
            address,
            endpoint,
            gets,
            mark,
        }
    }

    pub(super) fn routed(&self, origin: &str, url: &str) -> Result<Option<Vec<u8>>, String> {
        let prefix = format!("{origin}/");
        let key = url
            .strip_prefix(&prefix)
            .ok_or_else(|| format!("unexpected spec url: {url}"))?;
        plumb::bucket::fetch(&format!("{}/{key}", self.endpoint))
    }

    pub(super) fn control(&self) -> plumb::bucket::Control {
        plumb::bucket::Control::new(
            "access".into(),
            "secret".into(),
            "specs".into(),
            self.endpoint.clone(),
        )
        .expect("control")
    }

    pub(super) fn publish(&self, version: &str, files: &BTreeMap<String, Vec<u8>>) -> String {
        let control = self.control();
        let packed = plumb::specs::pack(files).expect("pack");
        let snapshot = plumb::specs::Snapshot {
            version: version.into(),
            files: files.clone(),
            bundle: packed,
            retired: Vec::new(),
        };
        plumb::specs::Writer::new(&control)
            .publish("plumb", "v0.0.0", &snapshot, None)
            .expect("publish")
            .digest
    }

    pub(super) fn mutate(&self, key: &str) {
        poke(self.address, "/mutate", key.as_bytes());
    }

    pub(super) fn stop(&self) {
        poke(self.address, "/stop", b"");
    }
}

pub(super) fn poke(address: SocketAddr, path: &str, body: &[u8]) {
    let mut stream = TcpStream::connect(address).expect("poke");
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).expect("head");
    stream.write_all(body).expect("body");
    let mut held = Vec::new();
    stream.read_to_end(&mut held).expect("reply");
}
