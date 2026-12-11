use serde::Serialize;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Coordinate {
    pub scope: String,
    pub name: String,
    pub version: String,
    pub channel: String,
}

impl Coordinate {
    pub fn parse(entry: &toml::Table, seat: &str, label: &str) -> Result<Self, String> {
        let allowed: &[&str] = if label == "[lemma]" {
            &["scope", "name", "version", "channel", "terms"]
        } else {
            &["scope", "name", "version", "channel"]
        };
        for key in entry.keys() {
            if !allowed.contains(&key.as_str()) {
                return Err(format!(
                    "{seat} {label} carries unsupported key {key:?}; only exact 4-tuple (scope, name, version, channel) is admitted"
                ));
            }
        }
        let held = Self {
            scope: text(entry, "scope", seat, label)?,
            name: text(entry, "name", seat, label)?,
            version: text(entry, "version", seat, label)?,
            channel: text(entry, "channel", seat, label)?,
        };
        held.validate(seat, label)?;
        Ok(held)
    }

    pub fn validate(&self, seat: &str, label: &str) -> Result<(), String> {
        if !token(&self.scope) {
            return Err(format!("{seat} {label} scope {:?} is invalid", self.scope));
        }
        if !dotted(&self.name) {
            return Err(format!("{seat} {label} name {:?} is invalid", self.name));
        }
        if !exact(&self.version) {
            return Err(format!(
                "{seat} {label} version {:?} must be an exact x.y.z version without ranges or prerelease tags",
                self.version
            ));
        }
        if !token(&self.channel) {
            return Err(format!(
                "{seat} {label} channel {:?} is invalid",
                self.channel
            ));
        }
        Ok(())
    }

    pub fn display(&self) -> String {
        format!(
            "{}/{}/{}/{}",
            self.scope, self.name, self.version, self.channel
        )
    }

    pub fn key(&self) -> (String, String) {
        (self.scope.clone(), self.name.clone())
    }

    pub fn compatible(&self, other: &Self) -> Result<bool, String> {
        let (left, right) = (self.parsed()?, other.parsed()?);
        Ok(
            (&self.scope, &self.name, &self.channel) == (&other.scope, &other.name, &other.channel)
                && (left.major, left.minor) == (right.major, right.minor),
        )
    }

    pub fn latest(&self, other: &Self) -> Result<Self, String> {
        if !self.compatible(other)? {
            return Err(format!(
                "incompatible Simplex coordinates {} and {}",
                self.display(),
                other.display()
            ));
        }
        Ok(if self.parsed()? < other.parsed()? {
            other
        } else {
            self
        }
        .clone())
    }

    fn parsed(&self) -> Result<semver::Version, String> {
        semver::Version::parse(&self.version)
            .map_err(|error| format!("invalid Simplex coordinate {}: {error}", self.display()))
    }
}

pub fn text(entry: &toml::Table, key: &str, seat: &str, label: &str) -> Result<String, String> {
    entry
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("{seat} {label} requires text field {key}"))
}

pub fn digest(entry: &toml::Table, key: &str, seat: &str) -> Result<String, String> {
    let value = text(entry, key, seat, "seal")?;
    if value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        Ok(value)
    } else {
        Err(format!("{seat} {key} must be 64 lowercase hex characters"))
    }
}

pub fn token(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|head| head.is_ascii_lowercase())
        && chars.all(|held| held.is_ascii_lowercase() || held.is_ascii_digit())
}

pub fn dotted(text: &str) -> bool {
    let mut parts = text.split('.');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(first), None, None) => token(first),
        (Some(first), Some(second), None) => token(first) && token(second),
        _ => false,
    }
}

pub fn exact(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    let valid = |part: &str| {
        part == "0"
            || (part.starts_with(|head: char| ('1'..='9').contains(&head))
                && part.bytes().all(|byte| byte.is_ascii_digit()))
    };
    matches!(parts.as_slice(), [major, minor, patch] if valid(major) && valid(minor) && valid(patch))
}

pub fn workspace(entry: &toml::Table, seat: &str, alias: &str) -> Result<(), String> {
    if entry.len() != 1 {
        return Err(format!(
            "{seat} dependency {alias} cannot mix workspace with other keys"
        ));
    }
    let Some(value) = entry.get("workspace").and_then(toml::Value::as_str) else {
        return Err(format!("{seat} dependency {alias} workspace must be text"));
    };
    if value == "*" || dotted(value) {
        Ok(())
    } else {
        Err(format!(
            "{seat} dependency {alias} workspace value {value:?} is invalid"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> toml::Table {
        text.parse().expect("toml")
    }

    #[test]
    fn coordinates() {
        let valid = table(
            "scope = \"perish\"\nname = \"pack.sub\"\nversion = \"0.1.2\"\nchannel = \"stable\"\n",
        );
        let parsed = Coordinate::parse(&valid, "lemmas/a/simplex.toml", "dep").unwrap();
        assert_eq!(parsed.display(), "perish/pack.sub/0.1.2/stable");

        for bad in [
            "scope = \"Perish\"\nname = \"a\"\nversion = \"0.1.0\"\nchannel = \"stable\"\n",
            "scope = \"perish\"\nname = \"a.b.c\"\nversion = \"0.1.0\"\nchannel = \"stable\"\n",
            "scope = \"perish\"\nname = \"a\"\nversion = \"^0.1.0\"\nchannel = \"stable\"\n",
            "scope = \"perish\"\nname = \"a\"\nversion = \"0.1.0-rc.1\"\nchannel = \"stable\"\n",
            "scope = \"perish\"\nname = \"a\"\nversion = \"v0.1.0\"\nchannel = \"stable\"\n",
            "scope = \"perish\"\nname = \"a\"\nversion = \"01.0.0\"\nchannel = \"stable\"\n",
            "scope = \"perish\"\nname = \"a\"\nversion = \"0.1.0\"\nchannel = \"stable\"\npath = \"../a\"\n",
        ] {
            assert!(
                Coordinate::parse(&table(bad), "lemmas/a/simplex.toml", "dep").is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn members() {
        assert!(workspace(&table("workspace = \"*\"\n"), "seat", "a").is_ok());
        assert!(workspace(&table("workspace = \"pkg.sub\"\n"), "seat", "a").is_ok());
        assert!(
            workspace(
                &table("workspace = \"*\"\nchannel = \"stable\"\n"),
                "seat",
                "a"
            )
            .is_err()
        );
        assert!(workspace(&table("workspace = \"../bad\"\n"), "seat", "a").is_err());
    }
}
