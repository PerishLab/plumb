use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread::JoinHandle;

fn read(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let mut bytes = Vec::new();
    let mut buf = [0u8; 2048];
    let split = loop {
        let count = stream.read(&mut buf).ok()?;
        if count == 0 {
            return None;
        }
        bytes.extend_from_slice(&buf[..count]);
        if let Some(index) = bytes.windows(4).position(|held| held == b"\r\n\r\n") {
            break index;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..split]);
    let mut lines = head.lines();
    let mut parts = lines.next()?.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    while bytes.len() < split + 4 + length {
        let count = stream.read(&mut buf).ok()?;
        if count == 0 {
            return None;
        }
        bytes.extend_from_slice(part(&buf, count));
    }
    Some((method, path, bytes[split + 4..split + 4 + length].to_vec()))
}

fn part(buf: &[u8], count: usize) -> &[u8] {
    &buf[..count]
}

fn send(stream: &mut TcpStream, status: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn route(objects: &mut BTreeMap<String, Vec<u8>>, stream: &mut TcpStream) -> bool {
    let Some((method, path, body)) = read(stream) else {
        return true;
    };
    if path == "/stop" {
        send(stream, "200 OK", b"");
        return false;
    }
    let key = path
        .split('?')
        .next()
        .unwrap_or(&path)
        .trim_start_matches('/');
    let key = key.strip_prefix("specs/").unwrap_or(key).to_string();
    match (method.as_str(), objects.get(&key)) {
        ("PUT", Some(_)) => send(stream, "412 Precondition Failed", b""),
        ("PUT", None) => {
            objects.insert(key, body);
            send(stream, "200 OK", b"");
        }
        ("GET", Some(held)) => send(stream, "200 OK", held),
        ("GET", None) => send(stream, "404 Not Found", b""),
        _ => send(stream, "405 Method Not Allowed", b""),
    }
    true
}

pub(super) fn spawn() -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("addr");
    let worker = std::thread::spawn(move || {
        let mut objects = BTreeMap::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            if !route(&mut objects, &mut stream) {
                break;
            }
        }
    });
    (address, worker)
}

pub(super) fn stop(address: SocketAddr, worker: JoinHandle<()>) {
    let mut stream = TcpStream::connect(address).expect("stop");
    let _ = stream.write_all(
        b"POST /stop HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    );
    worker.join().expect("server");
}
