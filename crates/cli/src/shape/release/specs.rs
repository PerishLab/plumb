use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub source: String,
}

impl Source {
    pub(super) fn validate(&self, ns: &str) -> Result<(), String> {
        plumb::seat::specs::check(&self.source, ns)
    }
}
