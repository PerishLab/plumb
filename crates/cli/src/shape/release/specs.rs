use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Source {
    pub source: Option<String>,
    pub version: Option<String>,
    #[serde(default)]
    pub issues: BTreeMap<String, String>,
}

impl Source {
    pub(super) fn validate(&self, ns: &str) -> Result<(), String> {
        plumb::seat::specs::Declaration {
            source: self.source.clone(),
            version: self.version.clone(),
            issues: self.issues.clone(),
        }
        .validate(ns)
    }
}
