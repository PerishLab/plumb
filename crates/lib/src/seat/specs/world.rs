use std::collections::{BTreeMap, BTreeSet};

use super::archive;
use super::digest;
use super::session::Query;

pub(super) struct Canon<'a> {
    pub(super) ns: &'a str,
    pub(super) version: &'a str,
    pub(super) baseline: &'a str,
    pub(super) chain: &'a [(u64, String)],
    pub(super) issues: &'a [(u64, String)],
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
        for (number, generation) in self.issues {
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
    retire: &[String],
    label: &str,
) -> Result<(), String> {
    for path in retire {
        archive::admit(path)?;
        if files.remove(path).is_none() {
            return Err(format!("{label} cannot retire missing path {path}"));
        }
    }
    for (path, body) in overlay {
        archive::admit(path)?;
        files.insert(path.clone(), body.clone());
    }
    Ok(())
}

pub(super) fn touch(
    touched: &mut BTreeMap<String, u64>,
    number: u64,
    files: &BTreeMap<String, Vec<u8>>,
    retire: &[String],
) -> Result<(), String> {
    for path in retire.iter().chain(files.keys()) {
        archive::admit(path)?;
        if let Some(&prev) = touched.get(path) {
            return Err(format!(
                "spec conflict on {path}: issues #{prev} and #{number} both touch this path"
            ));
        }
    }
    for path in retire.iter().chain(files.keys()) {
        touched.insert(path.clone(), number);
    }
    Ok(())
}

pub(super) fn check(files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    if files.is_empty() {
        return Err("spec world has no remaining unit source".into());
    }
    let mut seen = BTreeSet::new();
    for path in files.keys() {
        if !seen.insert(path.to_lowercase()) {
            return Err(format!("spec world collides on case: {path}"));
        }
    }
    Ok(())
}

pub(super) fn slot(origin: &str, ns: &str, query: &Query) -> String {
    match query.issues.as_slice() {
        [] => format!("{origin}/{ns}/{}/standing.json", query.version),
        [issue] => format!(
            "{origin}/{ns}/{}/issues/{}/{}.json",
            query.version, issue.number, issue.generation
        ),
        many => {
            let mut key = String::new();
            for issue in many {
                key.push_str(&format!("{} {}\n", issue.number, issue.generation));
            }
            format!(
                "{origin}/{ns}/{}/issues/set/{}.json",
                query.version,
                digest(key.as_bytes())
            )
        }
    }
}
