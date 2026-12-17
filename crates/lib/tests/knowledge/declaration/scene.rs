use super::{
    material::Codec,
    world::{Change, Fixture, SCENE},
};
use plumb::declaration::qualification::{Fault, Inspector, Read, Remote, Report, Result, State};
use plumb::depot::v3::{Entry, Manifest};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

const LIMIT: u64 = 4 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(10);

struct Request {
    url: String,
    limit: usize,
    reply: mpsc::SyncSender<Result<Vec<u8>>>,
}

struct Probe {
    fixture: Mutex<Fixture>,
    requests: mpsc::Sender<Request>,
}

impl Read for Probe {
    fn parallel(&self) -> Option<&(dyn Read + Sync)> {
        Some(self)
    }

    fn bytes(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        if !url.contains("/objects/keel/") {
            return (&*self.fixture.lock().unwrap()).bytes(url, limit);
        }
        let (reply, result) = mpsc::sync_channel(0);
        self.requests
            .send(Request {
                url: url.into(),
                limit,
                reply,
            })
            .unwrap();
        result.recv_timeout(WAIT).unwrap()
    }

    fn image(&self, reference: &str) -> Result<String> {
        (&*self.fixture.lock().unwrap()).image(reference)
    }
}

fn body(index: usize) -> Vec<u8> {
    vec![index as u8; index + 1]
}

fn sample(sizes: &[u64]) -> Fixture {
    let mut fixture = Fixture::new();
    let url = fixture.pins["scene"]["manifest"]["url"].as_str().unwrap();
    let original = Manifest::parse(&fixture.bodies[url]).unwrap();
    let entries = sizes
        .iter()
        .enumerate()
        .map(|(index, size)| Entry {
            path: format!("keel/{index:04}.toml"),
            size: *size,
            sha256: Codec::sha(&body(index)),
            executable: index % 2 == 1,
            media: "application/toml".into(),
        })
        .collect();
    let manifest = Manifest::new(original.identity(), entries).unwrap();
    fixture.bind(&manifest);
    fixture.pass["scene"] = fixture.pins["scene"].clone();
    fixture.publish();
    fixture
}

fn inspect(fixture: Fixture, replies: &[Result<Vec<u8>>]) -> Report {
    let url = fixture.pins["scene"]["manifest"]["url"].as_str().unwrap();
    let manifest = Manifest::parse(&fixture.bodies[url]).unwrap();
    let base = url.strip_suffix("manifest.json").unwrap().to_owned();
    let (requests, pending) = mpsc::channel();
    let probe = Probe {
        fixture: Mutex::new(fixture),
        requests,
    };
    let task =
        std::thread::spawn(move || Inspector::new(probe).inspect("PerishLab/keel", "v1.0.0-rc.1"));
    for (group, answers) in manifest.objects.chunks(3).zip(replies.chunks(3)) {
        assert_eq!(group.len(), answers.len());
        let mut calls: Vec<_> = group
            .iter()
            .map(|_| pending.recv_timeout(WAIT).unwrap())
            .collect();
        calls.sort_by(|a, b| a.url.cmp(&b.url));
        for ((call, entry), answer) in calls.into_iter().zip(group).zip(answers).rev() {
            assert_eq!(call.url, format!("{base}objects/{}", entry.path));
            assert_eq!(call.limit as u64, entry.size);
            assert!(pending.try_recv().is_err());
            call.reply.send(answer.clone()).unwrap();
        }
    }
    assert!(matches!(
        pending.recv_timeout(WAIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    task.join().unwrap()
}

#[test]
fn groups() {
    assert!(Remote::default().parallel().is_some());
    for count in [4, 5, 6] {
        let sizes: Vec<_> = (1..=count as u64).collect();
        let replies: Vec<_> = (0..count).map(|i| Ok(body(i))).collect();
        let report = inspect(sample(&sizes), &replies);
        assert_eq!(report.state, State::Qualified, "{:?}", report.reason);
        assert!(!report.promotion);
    }
}

#[test]
fn failures() {
    let timeout = Err(Fault::unknown("time budget exceeded"));
    let excess = Err(Fault::refused("output budget exceeded"));
    let report = inspect(
        sample(&[1, 2, 3, 4]),
        &[Ok(body(0)), timeout.clone(), excess],
    );
    assert_eq!(report.state, State::Unknown);
    assert_eq!(report.reason.as_deref(), Some("time budget exceeded"));
    assert!(!report.qualified);
    let report = inspect(sample(&[1, 2, 3, 4]), &[Ok(vec![8]), timeout, Ok(body(2))]);
    assert_eq!(report.state, State::Refused);
    assert_eq!(
        report.reason.as_deref(),
        Some("depot object drift: keel/0000.toml")
    );
    let report = inspect(
        sample(&[1, 2, 3, 4]),
        &[Ok(body(0)), Ok(body(1)), Ok(body(2)), Ok(vec![])],
    );
    assert_eq!(report.state, State::Refused);
    assert_eq!(
        report.reason.as_deref(),
        Some("depot object drift: keel/0003.toml")
    );
}

#[test]
fn capacity() {
    for sizes in [vec![1; 1025], vec![LIMIT; 17]] {
        let report = inspect(sample(&sizes), &[]);
        assert_eq!(report.state, State::Refused);
        assert_eq!(
            report.reason.as_deref(),
            Some("scene material exceeds bounds")
        );
    }
    let report = inspect(
        sample(&[1, 2, 3, 4, LIMIT + 1]),
        &[Ok(body(0)), Ok(body(1)), Ok(body(2))],
    );
    assert_eq!(report.state, State::Refused);
    assert_eq!(
        report.reason.as_deref(),
        Some("scene object exceeds bounds")
    );
    let mut sizes = vec![0; 1024];
    sizes[..16].fill(LIMIT);
    let report = inspect(
        sample(&sizes),
        &[Err(Fault::unknown("timeout")), Ok(vec![]), Ok(vec![])],
    );
    assert_eq!(report.state, State::Unknown);
    assert_eq!(report.reason.as_deref(), Some("timeout"));
}

#[test]
fn binding() {
    let mut fixture = sample(&[1, 2, 3]);
    let mut pointer = fixture.get(SCENE);
    pointer["marker"]["sha256"] = "0".repeat(64).into();
    fixture.set(SCENE, &pointer);
    let report = inspect(fixture, &[]);
    assert_eq!(report.state, State::Refused);
    assert!(
        report
            .reason
            .unwrap()
            .ends_with("does not bind its manifest")
    );
}

#[test]
fn movement() {
    let mut fixture = sample(&[1, 2, 3]);
    fixture.change = Some(Change {
        path: SCENE.into(),
        after: 2,
        body: Codec::bytes(&Fixture::new().pins["scene"]),
    });
    let report = inspect(fixture, &[Ok(body(0)), Ok(body(1)), Ok(body(2))]);
    assert_eq!(report.state, State::Refused);
    assert_eq!(
        report.reason.as_deref(),
        Some("current product, runner, scene or image moved")
    );
}
