use super::*;
use crate::declaration::qualification::State;
use std::io::{BufRead, BufReader, Error, ErrorKind, Write};
use std::net::TcpListener;

fn serve(script: &'static [&'static str]) -> (String, std::thread::JoinHandle<usize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/object", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for reply in script {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            let mut stream = stream;
            let bytes: &[u8] = match *reply {
                "cut" => b"",
                "reset" => {
                    drop(reader);
                    drop(stream);
                    continue;
                }
                "short" => b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\nok",
                "missing" => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
                "denied" => b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
                "bad" => b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n",
                "busy" => b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n",
                "fail" => b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n",
                _ => b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
            };
            stream.write_all(bytes).unwrap();
        }
        script.len()
    });
    (url, server)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(2)))
        .max_idle_connections(0)
        .build()
        .into()
}

fn draw(script: &'static [&'static str]) -> (super::Result<Option<Vec<u8>>>, usize) {
    let (url, server) = serve(script);
    let result = Material::new(&url).optional(&agent(), 32);
    (result, server.join().unwrap())
}

#[test]
fn retried() {
    let (result, count) = draw(&["cut", "short", "ok"]);
    assert_eq!(result.unwrap(), Some(b"ok".to_vec()));
    assert_eq!(count, 3);
}

#[test]
fn reset() {
    let (result, count) = draw(&["reset", "ok"]);
    assert_eq!(result.unwrap(), Some(b"ok".to_vec()));
    assert_eq!(count, 2);
}

#[test]
fn busy() {
    let (result, count) = draw(&["busy", "fail", "ok"]);
    assert_eq!(result.unwrap(), Some(b"ok".to_vec()));
    assert_eq!(count, 3);
}

#[test]
fn bounded() {
    let (result, count) = draw(&["busy", "busy", "busy"]);
    let fault = result.unwrap_err();
    assert_eq!(fault.state, State::Unknown);
    assert!(fault.reason.contains("HTTP 503"), "{}", fault.reason);
    assert_eq!(count, 3);
}

#[test]
fn definite() {
    for script in [&["missing"][..], &["denied"], &["bad"]] {
        let (result, count) = draw(script);
        assert_eq!(count, 1, "{script:?}");
        match script[0] {
            "missing" => assert!(result.unwrap().is_none()),
            _ => assert_eq!(result.unwrap_err().state, State::Unknown),
        }
    }
}

#[test]
fn staged() {
    let material = Material::new("https://example.com/v1/objects/sha256/ab/cd");
    let mut count = 0;
    let result = material.recover(|| {
        count += 1;
        if count < 2 {
            Stage::Transient(Some(503), material.failure(ureq::Error::StatusCode(503)))
        } else {
            Stage::Held(b"ok".to_vec())
        }
    });
    assert_eq!(result.unwrap(), Some(b"ok".to_vec()));
    assert_eq!(count, 2);
}

#[test]
fn transient() {
    assert!(super::transient(&ureq::Error::Io(Error::new(
        ErrorKind::UnexpectedEof,
        "cut"
    ))));
    assert!(super::transient(&ureq::Error::Io(Error::new(
        ErrorKind::ConnectionReset,
        "reset"
    ))));
    assert!(super::transient(&ureq::Error::ConnectionFailed));
    assert!(super::transient(&ureq::Error::BodyStalled));
    assert!(super::transient(&ureq::Error::Timeout(
        ureq::Timeout::Connect
    )));
    assert!(super::transient(&ureq::Error::StatusCode(408)));
    assert!(super::transient(&ureq::Error::StatusCode(429)));
    assert!(super::transient(&ureq::Error::StatusCode(502)));
    assert!(super::transient(&ureq::Error::StatusCode(503)));
    assert!(!super::transient(&ureq::Error::StatusCode(404)));
    assert!(!super::transient(&ureq::Error::StatusCode(400)));
    assert!(!super::transient(&ureq::Error::StatusCode(403)));
    assert!(!super::transient(&ureq::Error::BadUri("https://x".into())));
    assert!(!super::transient(&ureq::Error::Timeout(
        ureq::Timeout::Global
    )));
}
