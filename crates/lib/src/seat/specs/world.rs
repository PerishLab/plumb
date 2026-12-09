use std::collections::BTreeMap;

use super::archive;
use super::digest;
use super::session::Query;

pub(super) struct Canon<'a> {
    pub(super) ns: &'a str,
    pub(super) version: &'a str,
    pub(super) baseline: &'a str,
    pub(super) chain: &'a [(u64, String)],
    pub(super) issue: Option<&'a (u64, String)>,
    pub(super) files: &'a BTreeMap<String, Vec<u8>>,
}

impl Canon<'_> {
    pub(super) fn digest(&self) -> String {
        let mut text = format!(
            "schema specs.world/v1\nns {}\nbaseline {} {}\n",
            self.ns, self.version, self.baseline
        );
        for (sequence, generation) in self.chain {
            text.push_str(&format!("overlay {sequence} {generation}\n"));
        }
        if let Some((number, generation)) = self.issue {
            text.push_str(&format!("issue {number} {generation}\n"));
        }
        for (path, body) in self.files {
            text.push_str(&format!("file {path} {}\n", digest(body)));
        }
        digest(text.as_bytes())
    }
}

pub(super) fn matched(bytes: &[u8], expect: Option<&str>, key: &str) -> Result<(), String> {
    if let Some(expect) = expect
        && digest(bytes) != expect
    {
        return Err(format!("spec digest mismatch at {key}"));
    }
    Ok(())
}

pub(super) fn apply(
    files: &mut BTreeMap<String, Vec<u8>>,
    overlay: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    for (path, body) in overlay {
        archive::admit(path)?;
        files.insert(path.clone(), body.clone());
    }
    Ok(())
}

pub(super) fn slot(origin: &str, ns: &str, query: &Query) -> String {
    match &query.issue {
        None => format!("{origin}/{ns}/{}/standing.json", query.version),
        Some(issue) => format!(
            "{origin}/{ns}/{}/issues/{}/{}.json",
            query.version, issue.number, issue.generation
        ),
    }
}
