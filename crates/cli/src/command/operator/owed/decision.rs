use base64::{Engine, engine::general_purpose::STANDARD};
use plumb::declaration::qualification::Read;
use semver::Version;
use serde::Deserialize;
use serde_json::Value;
use sha1::{Digest as Finger, Sha1};
use sha2::Sha256;

pub(super) type Result<T> = std::result::Result<T, String>;

pub(super) fn require(ok: bool, reason: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(format!("specified successor: {reason}"))
    }
}

pub(super) fn hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    schema: String,
    pub repository: String,
    #[serde(rename = "repository_id")]
    pub identity: u64,
    pub authority: String,
    pub predecessor: Previous,
    pub successor: Next,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Previous {
    pub marker: String,
    pub tag: String,
    pub commit: String,
    pub tree: String,
    #[serde(rename = "distribution_sha256")]
    pub receipt: String,
    #[serde(rename = "channel_sha256")]
    pub channel: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Next {
    pub marker: String,
    pub rc: String,
    pub commit: String,
    pub tree: String,
}

pub(super) fn stable(marker: &str) -> Result<Version> {
    let parsed = marker
        .strip_prefix('v')
        .and_then(|v| Version::parse(v).ok())
        .ok_or_else(|| "specified successor: invalid stable version".to_string())?;
    require(
        parsed.pre.is_empty() && parsed.build.is_empty() && format!("v{parsed}") == marker,
        "expected canonical stable version",
    )?;
    Ok(parsed)
}

fn allowed(before: &Version, after: &Version) -> bool {
    let patch = (before.major, before.minor) == (after.major, after.minor)
        && before.patch.checked_add(1) == Some(after.patch);
    let minor = (before.major, after.major, after.patch) == (0, 0, 0)
        && before.minor.checked_add(1) == Some(after.minor);
    patch || minor
}

impl Decision {
    pub fn check(&self, repo: &str, id: u64) -> Result<()> {
        let old = &self.predecessor;
        let next = &self.successor;
        require(
            self.schema == "plumb.release.successor/v1"
                && self.repository == repo
                && self.identity == id,
            "record schema or repository identity differs",
        )?;
        let before = stable(&old.marker)?;
        let after = stable(&next.marker)?;
        require(
            allowed(&before, &after) && next.rc == format!("{}-rc.1", next.marker),
            "expected the immediate higher patch (or immediate 0.x minor) and its first RC",
        )?;
        require(
            [&old.tag, &old.commit, &old.tree, &next.commit, &next.tree]
                .into_iter()
                .all(|s| hex(s, 40))
                && [&old.receipt, &old.channel].into_iter().all(|s| hex(s, 64)),
            "record contains a malformed object identity",
        )?;
        let host = self.authority.strip_prefix("https://").unwrap_or("");
        require(
            !host.is_empty()
                && host.split('.').all(|p| {
                    !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                }),
            "invalid approved release authority",
        )
    }

    pub fn receipt(&self, raw: &[u8]) -> Result<()> {
        let old = &self.predecessor;
        require(
            format!("{:x}", Sha256::digest(raw)) == old.receipt,
            "original distribution bytes differ",
        )?;
        let v: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
        require(
            v["schema"] == 1 && v["repository"] == self.repository,
            "original distribution repository differs",
        )?;
        require(
            v["marker"] == old.marker && v["commit"] == old.commit && v["tree"] == old.tree,
            "original distribution source differs",
        )?;
        let media = v["media"]
            .as_object()
            .ok_or("specified successor: original distribution has no media")?;
        require(
            v["state"] == "incomplete"
                && v["media"]["channel"] == "unreached"
                && media.values().any(|m| m == "published"),
            "predecessor is not a partially published incomplete stable",
        )
    }

    pub fn channel(&self, raw: &[u8], product: &str) -> Result<()> {
        require(
            format!("{:x}", Sha256::digest(raw)) == self.predecessor.channel,
            "stable channel changed",
        )?;
        let v: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
        let marker = v["releaseVersion"].as_str().unwrap_or("");
        require(
            v["schema"] == 1 && v["product"] == product && v["channel"] == "stable",
            "stable channel identity differs",
        )?;
        require(
            hex(v["commit"].as_str().unwrap_or(""), 40)
                && stable(marker)? < stable(&self.predecessor.marker)?,
            "stable channel source or order differs",
        )
    }
}

const ORGANIZATION: u64 = 1_388_431_417;
const ORG: &str = "PerishLab/.github";
const LIMIT: usize = 1024 * 1024;

pub(super) struct Native<'a, R>(pub &'a R);

impl<R: Read> Native<'_, R> {
    pub fn bytes(&self, url: &str) -> Result<Vec<u8>> {
        self.0
            .bytes(url, LIMIT)
            .map_err(|e| format!("specified successor: {e}"))
    }

    pub fn api(&self, path: &str) -> Result<Value> {
        let raw = self.bytes(&format!("https://api.github.com/{path}"))?;
        serde_json::from_slice(&raw)
            .map_err(|e| format!("specified successor: invalid native response: {e}"))
    }

    pub fn product(&self, repo: &str) -> Result<u64> {
        let v = self.api(&format!("repos/{repo}"))?;
        require(
            v["full_name"] == repo,
            "native product repository name differs",
        )?;
        v["id"]
            .as_u64()
            .filter(|id| *id > 0)
            .ok_or_else(|| "specified successor: missing native repository identity".into())
    }

    pub fn main(&self) -> Result<String> {
        let repo = self.api(&format!("repos/{ORG}"))?;
        require(
            repo["id"] == ORGANIZATION
                && repo["full_name"] == ORG
                && repo["default_branch"] == "main",
            "organization repository identity differs",
        )?;
        require(
            repo["node_id"] == "R_kgDOUsHIOQ",
            "organization repository node differs",
        )?;
        let branch = self.api(&format!("repos/{ORG}/branches/main"))?;
        let head = branch["commit"]["sha"].as_str().unwrap_or("");
        require(
            branch["name"] == "main" && branch["protected"] == true && hex(head, 40),
            "organization main is missing or unprotected",
        )?;
        Ok(head.to_string())
    }

    pub fn decision(&self, id: u64, version: &str, blob: &str) -> Result<(String, Decision)> {
        require(hex(blob, 40), "expected exact lowercase Git blob id")?;
        let head = self.main()?;
        let path = format!("governance/release-successors/{id}/{version}.json");
        let value = self.api(&format!("repos/{ORG}/contents/{path}?ref={head}"))?;
        let bytes = content(&value, &path, blob)?;
        let decision = serde_json::from_slice(&bytes)
            .map_err(|e| format!("specified successor: invalid decision: {e}"))?;
        Ok((head, decision))
    }

    pub fn immutable(&self, repo: &str, name: &str) -> Result<Value> {
        let reference = format!("refs/tags/{name}");
        let value = self.api(&format!("repos/{repo}/git/ref/tags/{name}"))?;
        let object = value["object"]["sha"].as_str().unwrap_or("");
        require(
            value["ref"] == reference && value["object"]["type"] == "tag" && hex(object, 40),
            "native marker must be an annotated tag",
        )?;
        let tag = self.api(&format!("repos/{repo}/git/tags/{object}"))?;
        require(
            tag["sha"] == object && tag["tag"] == name && tag["object"]["type"] == "commit",
            "native tag object or target type differs",
        )?;
        Ok(tag)
    }

    pub fn branch(&self, repo: &str, branch: &str, commit: &str) -> Result<()> {
        let v = self.api(&format!("repos/{repo}/git/ref/heads/{branch}"))?;
        require(
            v["ref"] == format!("refs/heads/{branch}")
                && v["object"]["type"] == "commit"
                && v["object"]["sha"] == commit,
            "native branch differs from the approved source",
        )
    }
}

pub(super) fn content(value: &Value, path: &str, blob: &str) -> Result<Vec<u8>> {
    require(
        value["type"] == "file" && value["path"] == path,
        "organization record path or file type differs",
    )?;
    require(
        value["sha"] == blob && value["encoding"] == "base64",
        "organization record blob or encoding differs",
    )?;
    let encoded = value["content"].as_str().unwrap_or("");
    require(
        !encoded.is_empty() && encoded.len() <= 32 * 1024,
        "organization record exceeds bounds",
    )?;
    let raw = STANDARD
        .decode(encoded.lines().collect::<String>())
        .map_err(|e| e.to_string())?;
    let mut git = Sha1::new();
    git.update(format!("blob {}\0", raw.len()));
    git.update(&raw);
    require(
        value["size"].as_u64() == Some(raw.len() as u64) && format!("{:x}", git.finalize()) == blob,
        "organization Git blob bytes differ",
    )?;
    Ok(raw)
}
