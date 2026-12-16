use super::{Error, Grant, Wanted, belongs, query, read, valid};
use serde::Deserialize;
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::Path;

pub struct Foreign<'a> {
    pub source: &'a str,
    pub releases: &'a str,
    pub product: &'a str,
    pub binary: Option<&'a Path>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Channel {
    schema: u32,
    #[serde(default)]
    product: Option<String>,
    channel: String,
    #[serde(rename = "releaseVersion")]
    version: String,
}

pub fn foreign(target: Foreign<'_>, wanted: Wanted<'_>) -> Result<Grant, Error> {
    if !valid(target.product) {
        return Err(Error::Product(target.product.to_string()));
    }
    let channel = wanted.channel.trim();
    if !valid(channel) {
        return Err(Error::Channel(channel.to_string()));
    }
    let selected = match wanted.version.map(str::trim) {
        Some(marker) => {
            if !belongs(channel, marker) {
                return Err(Error::Version(marker.to_string()));
            }
            marker.to_string()
        }
        None => {
            if channel != "stable" {
                return Err(Error::Floating(channel.to_string()));
            }
            match probe(target.product, target.binary, channel)? {
                Some(marker) => marker,
                None => pointer(target.releases, target.product, channel)?,
            }
        }
    };
    query(target.source, target.product, channel, &selected)
}

fn probe(product: &str, binary: Option<&Path>, channel: &str) -> Result<Option<String>, Error> {
    let program = binary
        .map(Path::as_os_str)
        .unwrap_or_else(|| OsStr::new(product));
    let output = match crate::config::detached(program).arg("--version").output() {
        Ok(output) => output,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Error::Probe(product.to_string(), error.to_string())),
    };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let reason = if stderr.is_empty() {
            format!("exited with {}", output.status)
        } else {
            stderr
        };
        return Err(Error::Probe(product.to_string(), reason));
    }
    let text = std::str::from_utf8(&output.stdout)
        .map_err(|error| Error::Probe(product.to_string(), error.to_string()))?;
    let line = text.lines().next().unwrap_or("").trim();
    let marker = parse(product, line)?;
    if !belongs(channel, &marker) {
        return Err(Error::Probe(
            product.to_string(),
            format!("{marker} does not belong to channel {channel}"),
        ));
    }
    Ok(Some(marker))
}

fn parse(product: &str, line: &str) -> Result<String, Error> {
    let mut parts = line.split_whitespace();
    let head = parts.next();
    let raw = parts.next();
    if head != Some(product) || parts.next().is_some() {
        return Err(Error::Probe(
            product.to_string(),
            format!("unexpected --version output: {line}"),
        ));
    }
    let raw = raw.ok_or_else(|| {
        Error::Probe(
            product.to_string(),
            format!("unexpected --version output: {line}"),
        )
    })?;
    let stripped = raw.strip_prefix('v').unwrap_or(raw);
    let parsed = semver::Version::parse(stripped).map_err(|_| {
        Error::Probe(
            product.to_string(),
            format!("unparseable version in --version output: {line}"),
        )
    })?;
    Ok(format!("v{parsed}"))
}

fn pointer(base: &str, product: &str, channel: &str) -> Result<String, Error> {
    let url = crate::seat::release::Authority::at(base).pointer(channel);
    let held: Channel = read(&url)?;
    if held.schema != 1 {
        return Err(Error::Schema(held.schema));
    }
    if let Some(named) = &held.product
        && named != product
    {
        return Err(Error::Product(named.clone()));
    }
    if held.channel != channel {
        return Err(Error::Channel(held.channel));
    }
    if !belongs(channel, &held.version) {
        return Err(Error::Version(held.version));
    }
    Ok(held.version)
}
