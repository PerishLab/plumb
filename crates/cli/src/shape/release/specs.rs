use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Source {
    pub source: Option<String>,
    pub version: Option<String>,
    pub issue: Option<u64>,
    pub generation: Option<String>,
}

impl Source {
    pub(super) fn validate(&self, ns: &str) -> Result<(), String> {
        plumb::seat::specs::Declaration {
            source: self.source.clone(),
            version: self.version.clone(),
            issue: self.issue,
            generation: self.generation.clone(),
        }
        .validate(ns)
    }
}
