use super::{Ask, Done, Error, Kit, Record, Report, fetch};
use std::path::Path;

pub struct Depot<'a> {
    kit: &'a Kit,
    source: &'a str,
    product: &'a str,
    version: Option<&'a str>,
    binary: Option<&'a Path>,
}

pub(super) trait Source {
    fn resolve(&self, ask: &Ask) -> Result<fetch::Grant, Error>;
    fn admits(&self, channel: &str) -> bool;
}

pub(super) struct Release<'a>(pub &'a str);

impl Kit {
    pub fn depot<'a>(&'a self, source: &'a str, product: &'a str, version: &'a str) -> Depot<'a> {
        Depot {
            kit: self,
            source,
            product,
            version: Some(version),
            binary: None,
        }
    }

    pub fn foreign<'a>(&'a self, source: &'a str, product: &'a str) -> Depot<'a> {
        Depot {
            kit: self,
            source,
            product,
            version: None,
            binary: None,
        }
    }
}

impl<'a> Depot<'a> {
    pub fn binary(mut self, path: &'a Path) -> Self {
        self.binary = Some(path);
        self
    }

    pub fn channel(&self) -> String {
        self.version
            .map(fetch::channel)
            .unwrap_or_else(|| "stable".to_string())
    }

    pub fn install(&self, ask: &Ask) -> Result<Done, Error> {
        self.kit.installing(self, ask)
    }

    pub fn upgrade(&self, ask: &Ask) -> Result<Done, Error> {
        self.kit.upgrading(self, ask)
    }

    pub fn status(&self, ask: &Ask) -> Result<Report, Error> {
        self.kit.inspecting(self, ask)
    }

    pub fn stage(&self, ask: &Ask) -> Result<Done, Error> {
        self.kit.staging(self, ask)
    }

    pub fn list(&self) -> Result<Vec<Record>, Error> {
        self.kit.list()
    }

    pub fn uninstall(&self) -> Result<Done, Error> {
        self.kit.uninstall()
    }
}

impl Source for Release<'_> {
    fn resolve(&self, ask: &Ask) -> Result<fetch::Grant, Error> {
        fetch::resolve(self.0, &ask.channel, ask.version.as_deref())
    }

    fn admits(&self, channel: &str) -> bool {
        channel == "stable"
    }
}

impl Source for Depot<'_> {
    fn resolve(&self, ask: &Ask) -> Result<fetch::Grant, Error> {
        let wanted = fetch::Wanted {
            channel: &ask.channel,
            version: ask.version.as_deref(),
        };
        let Some(running) = self.version else {
            return fetch::foreign(
                fetch::Foreign {
                    source: self.source,
                    releases: &self.kit.url,
                    product: self.product,
                    binary: self.binary,
                },
                wanted,
            );
        };
        if ask.channel.trim() == "stable" && !fetch::belongs("stable", running) {
            return Err(Error::Staged(running.to_string()));
        }
        fetch::depot(self.source, self.product, running, wanted)
    }

    fn admits(&self, channel: &str) -> bool {
        channel == "stable"
    }
}
