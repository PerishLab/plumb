use serde::Deserialize;

#[derive(Deserialize)]
struct File {
    identity: Identity,
    #[serde(default)]
    release: Release,
}

#[derive(Deserialize)]
struct Identity {
    ns: String,
}

#[derive(Default, Deserialize)]
struct Release {
    #[serde(default)]
    authority: String,
    #[serde(default)]
    specs: Option<Declared>,
}

#[derive(Deserialize)]
struct Declared {
    source: String,
}

pub fn namespace(text: &str) -> Result<String, String> {
    Ok(parts(text)?.0)
}

pub fn source(text: &str) -> Result<String, String> {
    let (ns, authority, declared) = parts(text)?;
    Name::new(&ns)?.resolve(&authority, declared.as_deref())
}

pub fn check(source: &str, ns: &str) -> Result<(), String> {
    Name::new(ns)?.check(source)
}

struct Name<'a>(&'a str);

impl<'a> Name<'a> {
    fn new(ns: &'a str) -> Result<Self, String> {
        let mut chars = ns.chars();
        let Some(first) = chars.next() else {
            return Err("spec namespace is empty".into());
        };
        let tail = |held: char| held.is_ascii_lowercase() || held.is_ascii_digit() || held == '-';
        if !first.is_ascii_lowercase() || !chars.all(tail) {
            return Err(format!("invalid spec namespace: {ns}"));
        }
        Ok(Self(ns))
    }

    fn resolve(&self, authority: &str, declared: Option<&str>) -> Result<String, String> {
        if let Some(declared) = declared {
            self.check(declared)?;
            return Ok(declared.to_string());
        }
        let derived = match self.domain(authority) {
            Some(domain) => format!("https://specs.{}.{domain}", self.0),
            None => format!("https://specs.{}.perish.uk", self.0),
        };
        self.check(&derived)?;
        Ok(derived)
    }

    fn check(&self, source: &str) -> Result<(), String> {
        if source.ends_with('/') || source.contains(['?', '#', ' ']) {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        }
        if source.chars().any(char::is_whitespace) {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        }
        let Some(host) = source.strip_prefix("https://") else {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        };
        if host.is_empty() || host.contains(['/', ':', '@']) {
            return Err(format!(
                "spec authority is not a normalized origin: {source}"
            ));
        }
        let prefix = format!("specs.{}.", self.0);
        let Some(domain) = host.strip_prefix(&prefix) else {
            return Err(format!(
                "spec authority must name specs.{}: {source}",
                self.0
            ));
        };
        if !domain.contains('.') || !domain.split('.').all(label) {
            return Err(format!("spec authority must name a domain: {source}"));
        }
        Ok(())
    }

    fn domain<'b>(&self, authority: &'b str) -> Option<&'b str> {
        let host = authority.strip_prefix("https://")?;
        if host.is_empty() || host.contains(['/', ':', '@', '?', '#']) {
            return None;
        }
        let prefix = format!("releases.{}.", self.0);
        let domain = host.strip_prefix(&prefix)?;
        if !domain.contains('.') || !domain.split('.').all(label) {
            return None;
        }
        Some(domain)
    }
}

fn label(part: &str) -> bool {
    if part.is_empty() || part.starts_with('-') || part.ends_with('-') {
        return false;
    }
    part.chars()
        .all(|held| held.is_ascii_lowercase() || held.is_ascii_digit() || held == '-')
}

fn parts(text: &str) -> Result<(String, String, Option<String>), String> {
    let held: File =
        toml::from_str(text).map_err(|error| format!("cannot parse plumb.toml: {error}"))?;
    let declared = held.release.specs.map(|specs| specs.source);
    Ok((held.identity.ns, held.release.authority, declared))
}

#[cfg(feature = "depot")]
pub(super) fn ident(ns: &str) -> Result<(), String> {
    Name::new(ns).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{check, source};

    #[test]
    fn derived() {
        let text = "[identity]\nns = \"plumb\"\n[release]\nauthority = \"https://releases.plumb.perish.uk\"\n";
        assert_eq!(
            source(text).expect("source"),
            "https://specs.plumb.perish.uk"
        );
        let plain = "[identity]\nns = \"plumb\"\n";
        assert_eq!(
            source(plain).expect("default"),
            "https://specs.plumb.perish.uk"
        );
        let shifted = "[identity]\nns = \"plumb\"\n[release]\nauthority = \"https://releases.plumb.example.com\"\n";
        assert_eq!(
            source(shifted).expect("domain"),
            "https://specs.plumb.example.com"
        );
    }

    #[test]
    fn declared() {
        let text = "[identity]\nns = \"plumb\"\n[release]\nauthority = \"https://releases.plumb.perish.uk\"\n[release.specs]\nsource = \"https://specs.plumb.example.com\"\n";
        assert_eq!(
            source(text).expect("declared"),
            "https://specs.plumb.example.com"
        );
        assert!(check("http://127.0.0.1:9", "plumb").is_err());
        assert!(check("http://localhost:8080", "plumb").is_err());
        assert!(check("http://specs.plumb.perish.uk", "plumb").is_err());
        assert!(check("https://specs.other.perish.uk", "plumb").is_err());
        assert!(check("https://specs.plumb.EXAMPLE.COM", "plumb").is_err());
        assert!(check("http://10.0.0.1:9", "plumb").is_err());
        let loopback =
            "[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"http://127.0.0.1:9\"\n";
        assert!(source(loopback).is_err());
        let path = "[identity]\nns = \"plumb\"\n[release.specs]\nsource = \"https://specs.plumb.perish.uk/path\"\n";
        assert!(source(path).is_err());
    }
}
