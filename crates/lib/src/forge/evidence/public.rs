use super::{Reference, Verified};

pub const LIMIT: usize = 65536;

#[derive(Clone, Debug)]
pub struct Reader {
    origin: Origin,
    reference: Reference,
}

impl Reader {
    pub fn new(origin: &str, reference: Reference) -> Result<Self, String> {
        Ok(Self {
            origin: Origin::read(origin)?,
            reference,
        })
    }

    pub fn url(&self) -> String {
        format!(
            "{}/lane/v1/evidence/{}.json",
            self.origin.0,
            self.reference.digest().value()
        )
    }

    pub fn verify(&self, bytes: &[u8]) -> Result<Verified, String> {
        if bytes.len() > LIMIT {
            return Err("lane public evidence exceeds its document budget".into());
        }
        self.reference
            .verify(&self.reference, bytes)
            .map_err(|_| "lane public evidence is unverified".into())
    }

    #[cfg(feature = "depot")]
    pub fn read(&self) -> Result<Verified, String> {
        self.verify(&pull(&self.url())?)
    }
}

#[cfg(feature = "depot")]
const ATTEMPTS: u32 = 3;

#[cfg(feature = "depot")]
pub(crate) enum Stage {
    Transient(Option<u16>, String),
    Final(Option<u16>, &'static str, String),
}

#[cfg(feature = "depot")]
fn pull(url: &str) -> Result<Vec<u8>, String> {
    recover(|| once(&secure(), url))
}

#[cfg(feature = "depot")]
pub(crate) fn recover(
    mut probe: impl FnMut() -> Result<Vec<u8>, Stage>,
) -> Result<Vec<u8>, String> {
    let started = std::time::Instant::now();
    for attempt in 1..=ATTEMPTS {
        let count = attempt as u8;
        match probe() {
            Ok(bytes) => {
                crate::runtime::exchange::attempt(
                    "evidence.fetch",
                    "ok",
                    Some(200),
                    (count, started.elapsed()),
                );
                return Ok(bytes);
            }
            Err(Stage::Final(code, outcome, error)) => {
                crate::runtime::exchange::attempt(
                    "evidence.fetch",
                    outcome,
                    code,
                    (count, started.elapsed()),
                );
                return Err(error);
            }
            Err(Stage::Transient(code, error)) if attempt == ATTEMPTS => {
                crate::runtime::exchange::attempt(
                    "evidence.fetch",
                    "error",
                    code,
                    (count, started.elapsed()),
                );
                return Err(error);
            }
            Err(Stage::Transient(_, _)) => {
                std::thread::sleep(std::time::Duration::from_millis(200 * u64::from(attempt)));
            }
        }
    }
    unreachable!()
}

#[cfg(feature = "depot")]
pub(crate) fn once(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, Stage> {
    use std::io::Read;
    let mut response = match agent
        .get(url)
        .header("Accept", "application/json")
        .header("Accept-Encoding", "identity")
        .call()
    {
        Ok(response) => response,
        Err(error) => return fail(error),
    };
    let status = response.status().as_u16();
    if status != 200 {
        return reject(status);
    }
    if mismatched(&response, url) {
        return Err(Stage::Final(
            Some(status),
            "error",
            "lane public evidence response is unverified".into(),
        ));
    }
    let mut bytes = Vec::new();
    match response
        .body_mut()
        .as_reader()
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
    {
        Ok(_) => Ok(bytes),
        Err(error) => dropped(error),
    }
}

#[cfg(feature = "depot")]
fn mismatched(response: &ureq::http::Response<ureq::Body>, url: &str) -> bool {
    use ureq::ResponseExt;
    response.get_uri() != url || response.headers().contains_key("Content-Range")
}

#[cfg(feature = "depot")]
fn fail(error: ureq::Error) -> Result<Vec<u8>, Stage> {
    let code = code(&error);
    let text = "lane public evidence is unavailable".into();
    if transient(&error) {
        Err(Stage::Transient(code, text))
    } else {
        Err(Stage::Final(code, "error", text))
    }
}

#[cfg(feature = "depot")]
fn reject(status: u16) -> Result<Vec<u8>, Stage> {
    if retryable(status) {
        return Err(Stage::Transient(
            Some(status),
            "lane public evidence is unavailable".into(),
        ));
    }
    let outcome = if status == 404 { "missing" } else { "error" };
    Err(Stage::Final(
        Some(status),
        outcome,
        "lane public evidence response is unverified".into(),
    ))
}

#[cfg(feature = "depot")]
fn dropped(error: std::io::Error) -> Result<Vec<u8>, Stage> {
    let retry = match error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ureq::Error>())
    {
        Some(inner) => transient(inner),
        None => true,
    };
    let text = "lane public evidence is unavailable".into();
    if retry {
        Err(Stage::Transient(None, text))
    } else {
        Err(Stage::Final(None, "error", text))
    }
}

#[cfg(feature = "depot")]
fn secure() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .into()
}

#[cfg(feature = "depot")]
pub(crate) fn transient(error: &ureq::Error) -> bool {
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

#[cfg(feature = "depot")]
fn retryable(code: u16) -> bool {
    matches!(code, 408 | 429 | 500..=599)
}

#[cfg(feature = "depot")]
fn delayed(limit: ureq::Timeout) -> bool {
    !matches!(limit, ureq::Timeout::Global | ureq::Timeout::PerCall)
}

#[cfg(feature = "depot")]
fn code(error: &ureq::Error) -> Option<u16> {
    match error {
        ureq::Error::StatusCode(code) => Some(*code),
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct Origin(String);

impl Origin {
    fn read(value: &str) -> Result<Self, String> {
        let host = value
            .strip_prefix("https://")
            .ok_or("lane public evidence requires a bare HTTPS origin")?;
        let domain = Domain::read(host)?;
        Ok(Self(format!("https://{}", domain.name())))
    }
}

struct Domain(Vec<Label>);

impl Domain {
    fn read(value: &str) -> Result<Self, String> {
        let labels = value
            .split('.')
            .map(Label::read)
            .collect::<Result<Vec<_>, _>>()?;
        if value.len() > 253 || labels.len() < 2 {
            return Err("lane public evidence requires a bounded DNS origin".into());
        }
        if !labels.last().is_some_and(Label::public) {
            return Err("lane public evidence requires a public DNS suffix".into());
        }
        Ok(Self(labels))
    }

    fn name(&self) -> String {
        self.0
            .iter()
            .map(|label| label.0.as_str())
            .collect::<Vec<_>>()
            .join(".")
    }
}

struct Label(String);

impl Label {
    fn read(value: &str) -> Result<Self, String> {
        if value.is_empty() || value.len() > 63 {
            return Err("lane public evidence requires a bounded DNS label".into());
        }
        if !value.starts_with(|value: char| value.is_ascii_alphanumeric())
            || !value.ends_with(|value: char| value.is_ascii_alphanumeric())
        {
            return Err("lane public evidence requires alphanumeric DNS label edges".into());
        }
        if !value
            .bytes()
            .all(|value| value.is_ascii_lowercase() || value.is_ascii_digit() || value == b'-')
        {
            return Err("lane public evidence requires normalized DNS labels".into());
        }
        Ok(Self(value.into()))
    }

    fn public(&self) -> bool {
        self.0.len() >= 2
            && self.0.bytes().all(|value| value.is_ascii_lowercase())
            && !matches!(self.0.as_str(), "local" | "localhost")
    }
}
