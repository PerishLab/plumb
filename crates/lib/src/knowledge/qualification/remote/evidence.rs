use crate::lane::evidence::public::{self, Stage, once, recover};
use std::io::{BufRead, BufReader, Error, ErrorKind, Write};
use std::net::TcpListener;

fn serve(script: &'static [&'static str]) -> (String, std::thread::JoinHandle<usize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/lane/v1/evidence/ab.json",
        listener.local_addr().unwrap()
    );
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
                "short" => b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n{}",
                "missing" => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
                "denied" => b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n",
                "bad" => b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n",
                "busy" => b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n",
                "fail" => b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n",
                _ => b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
            };
            stream.write_all(bytes).unwrap();
        }
        script.len()
    });
    (url, server)
}

fn open() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(false)
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(2)))
        .max_idle_connections(0)
        .build()
        .into()
}

fn draw(script: &'static [&'static str]) -> (Result<Vec<u8>, String>, usize) {
    let (url, server) = serve(script);
    let result = recover(|| once(&open(), &url));
    (result, server.join().unwrap())
}

#[test]
fn retried() {
    let (result, count) = draw(&["cut", "short", "ok"]);
    assert_eq!(result.unwrap(), b"{}");
    assert_eq!(count, 3);
}

#[test]
fn reset() {
    let (result, count) = draw(&["reset", "ok"]);
    assert_eq!(result.unwrap(), b"{}");
    assert_eq!(count, 2);
}

#[test]
fn busy() {
    let (result, count) = draw(&["busy", "fail", "ok"]);
    assert_eq!(result.unwrap(), b"{}");
    assert_eq!(count, 3);
}

#[test]
fn bounded() {
    let (result, count) = draw(&["busy", "busy", "busy"]);
    assert_eq!(result.unwrap_err(), "lane public evidence is unavailable");
    assert_eq!(count, 3);
}

#[test]
fn definite() {
    for script in [&["missing"][..], &["denied"], &["bad"]] {
        let (result, count) = draw(script);
        assert_eq!(count, 1, "{script:?}");
        assert_eq!(
            result.unwrap_err(),
            "lane public evidence response is unverified"
        );
    }
}

#[test]
fn staged() {
    let mut count = 0;
    let result = recover(|| {
        count += 1;
        if count < 2 {
            Err(Stage::Transient(
                Some(503),
                "lane public evidence is unavailable".into(),
            ))
        } else {
            Ok(b"{}".to_vec())
        }
    });
    assert_eq!(result.unwrap(), b"{}");
    assert_eq!(count, 2);
}

#[test]
fn transient() {
    assert!(public::transient(&ureq::Error::Io(Error::new(
        ErrorKind::UnexpectedEof,
        "cut"
    ))));
    assert!(public::transient(&ureq::Error::Io(Error::new(
        ErrorKind::ConnectionReset,
        "reset"
    ))));
    assert!(public::transient(&ureq::Error::ConnectionFailed));
    assert!(public::transient(&ureq::Error::BodyStalled));
    assert!(public::transient(&ureq::Error::Timeout(
        ureq::Timeout::Connect
    )));
    assert!(public::transient(&ureq::Error::StatusCode(408)));
    assert!(public::transient(&ureq::Error::StatusCode(429)));
    assert!(public::transient(&ureq::Error::StatusCode(502)));
    assert!(public::transient(&ureq::Error::StatusCode(503)));
    assert!(!public::transient(&ureq::Error::StatusCode(404)));
    assert!(!public::transient(&ureq::Error::StatusCode(400)));
    assert!(!public::transient(&ureq::Error::StatusCode(403)));
    assert!(!public::transient(&ureq::Error::BadUri("https://x".into())));
    assert!(!public::transient(&ureq::Error::Timeout(
        ureq::Timeout::Global
    )));
}
