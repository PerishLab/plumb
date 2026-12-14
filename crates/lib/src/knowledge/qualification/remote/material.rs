use super::super::{Fault, Result};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::time::{Duration, Instant};

const ATTEMPTS: u32 = 3;

enum Stage {
    Held(Vec<u8>),
    Gone,
    Transient(Option<u16>, Fault),
    Final(Option<u16>, Fault),
}

pub(super) struct Material<'a> {
    url: &'a str,
    purpose: &'static str,
    identity: String,
}

impl<'a> Material<'a> {
    pub(super) fn new(url: &'a str) -> Self {
        let route = url.split(['?', '#']).next().unwrap_or_default();
        let parts = route.split('/').take(14).collect::<Vec<_>>();
        let purpose = match parts.as_slice() {
            ["https:", "", _, "v1", "channels", _] => "channel pointer",
            ["https:", "", _, "v1", "releases", _, _, "seal.json"] => "release seal",
            ["https:", "", _, "v1", "releases", _, _, "distribution.json"] => "distribution",
            ["https:", "", _, "v1", "objects", "sha256", _, _] => "content object",
            [
                "https:",
                "",
                _,
                "v1",
                "releases",
                _,
                _,
                "windtun",
                "latest.json",
            ] => "latest attempt",
            [
                "https:",
                "",
                _,
                "v1",
                "releases",
                _,
                _,
                "windtun",
                "attempts",
                _,
                _,
            ] => "trial record",
            ["https:", "", _, "channels", _, "scenes", "latest.json"] => "scene pointer",
            [
                "https:",
                "",
                _,
                "channels",
                _,
                "scenes",
                "versions",
                _,
                "latest.json",
            ] => "scene standing",
            [
                "https:",
                "",
                _,
                "channels",
                _,
                "scenes",
                "versions",
                _,
                "generations",
                _,
                "manifest.json",
            ] => "scene manifest",
            [
                "https:",
                "",
                _,
                "channels",
                _,
                "scenes",
                "versions",
                _,
                "generations",
                _,
                "objects",
                ..,
            ] => "scene object",
            _ => "request",
        };
        Self {
            url,
            purpose,
            identity: format!("{:x}", Sha256::digest(url.as_bytes())),
        }
    }

    pub(super) fn read(&self, agent: &ureq::Agent, limit: usize) -> Result<Vec<u8>> {
        self.optional(agent, limit)?
            .ok_or_else(|| self.failure(ureq::Error::StatusCode(404)))
    }

    pub(super) fn optional(&self, agent: &ureq::Agent, limit: usize) -> Result<Option<Vec<u8>>> {
        self.recover(|| self.once(agent, limit))
    }

    fn recover(&self, mut probe: impl FnMut() -> Stage) -> Result<Option<Vec<u8>>> {
        let started = Instant::now();
        for attempt in 1..=ATTEMPTS {
            let count = attempt as u8;
            match probe() {
                Stage::Held(bytes) => {
                    self.note("ok", Some(200), (count, started));
                    return Ok(Some(bytes));
                }
                Stage::Gone => {
                    self.note("missing", Some(404), (count, started));
                    return Ok(None);
                }
                Stage::Final(code, fault) => {
                    self.note("error", code, (count, started));
                    return Err(fault);
                }
                Stage::Transient(code, fault) if attempt == ATTEMPTS => {
                    self.note("error", code, (count, started));
                    return Err(fault);
                }
                Stage::Transient(_, _) => {
                    std::thread::sleep(Duration::from_millis(200 * u64::from(attempt)));
                }
            }
        }
        unreachable!()
    }

    fn once(&self, agent: &ureq::Agent, limit: usize) -> Stage {
        match agent.get(self.url).header("User-Agent", "plumb").call() {
            Ok(response) => self.complete(response.into_body().as_reader(), limit),
            Err(ureq::Error::StatusCode(404)) => Stage::Gone,
            Err(error) => self.classify(error),
        }
    }

    fn complete(&self, reader: impl Read, limit: usize) -> Stage {
        let mut bytes = Vec::new();
        if let Err(error) = reader.take(limit as u64 + 1).read_to_end(&mut bytes) {
            return self.broken(error);
        }
        if bytes.len() > limit {
            return Stage::Final(
                Some(200),
                Fault::refused(self.reason("output budget exceeded")),
            );
        }
        Stage::Held(bytes)
    }

    fn broken(&self, error: std::io::Error) -> Stage {
        let retry = match error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<ureq::Error>())
        {
            Some(inner) => transient(inner),
            None => true,
        };
        let fault = self.interruption(error);
        if retry {
            Stage::Transient(None, fault)
        } else {
            Stage::Final(None, fault)
        }
    }

    fn classify(&self, error: ureq::Error) -> Stage {
        let retry = transient(&error);
        let code = match &error {
            ureq::Error::StatusCode(code) => Some(*code),
            _ => None,
        };
        let fault = self.failure(error);
        if retry {
            Stage::Transient(code, fault)
        } else {
            Stage::Final(code, fault)
        }
    }

    fn note(&self, outcome: &'static str, status: Option<u16>, timing: (u8, Instant)) {
        crate::runtime::exchange::attempt(
            "qualification.fetch",
            outcome,
            status,
            (timing.0, timing.1.elapsed()),
        );
    }

    fn failure(&self, error: ureq::Error) -> Fault {
        let cause = match error {
            ureq::Error::StatusCode(code) => format!("HTTP {code}"),
            ureq::Error::Timeout(_) => "time budget exceeded".into(),
            _ => "cause unknown".into(),
        };
        self.unknown(&format!("request failed ({cause})"))
    }

    #[cfg(test)]
    fn body(&self, reader: impl Read, limit: usize) -> Result<Vec<u8>> {
        match self.complete(reader, limit) {
            Stage::Held(bytes) => Ok(bytes),
            Stage::Final(_, fault) | Stage::Transient(_, fault) => Err(fault),
            Stage::Gone => Err(self.failure(ureq::Error::StatusCode(404))),
        }
    }

    fn interruption(&self, error: std::io::Error) -> Fault {
        let cause = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<ureq::Error>());
        if matches!(cause, Some(ureq::Error::Timeout(_))) {
            return self.unknown("body read failed (time budget exceeded)");
        }
        self.unknown(&format!(
            "body read failed ({:?}; cause unknown)",
            error.kind()
        ))
    }

    fn reason(&self, reason: &str) -> String {
        format!(
            "public material {} [request sha256:{}]: {reason}",
            self.purpose, self.identity
        )
    }

    fn unknown(&self, reason: &str) -> Fault {
        Fault::unknown(self.reason(reason))
    }
}

fn transient(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::StatusCode(code) => retryable(*code),
        ureq::Error::Io(_)
        | ureq::Error::ConnectionFailed
        | ureq::Error::BodyStalled
        | ureq::Error::Protocol(_) => true,
        ureq::Error::Timeout(limit) => delayed(*limit),
        _ => false,
    }
}

fn retryable(code: u16) -> bool {
    matches!(code, 408 | 429 | 500..=599)
}

fn delayed(limit: ureq::Timeout) -> bool {
    !matches!(limit, ureq::Timeout::Global | ureq::Timeout::PerCall)
}

#[cfg(test)]
#[path = "testing.rs"]
mod tests;

#[cfg(test)]
#[path = "recovery.rs"]
mod recovery;
