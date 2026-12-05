use crate::catalog::rules::release;

use crate::catalog::rules::structure as rule;
use crate::judge::finding::{Found, Seed};
use crate::shape;
use crate::shape::pair::Release;

use super::family::{Widths, observed};
use std::collections::BTreeMap;

pub fn judge(held: &shape::Shape) -> Found {
    Judge(held).run()
}

struct Judge<'a>(&'a shape::Shape);

impl Judge<'_> {
    fn run(&self) -> Found {
        let held = self.0;
        let mut found = Found::new();
        if held.rust && !held.ignore.lines().any(|line| line.trim() == "target/") {
            found.push(Seed::wrong(
                &rule::CARGO_TARGET_IGNORED,
                "Cargo.toml without target/ in .gitignore".to_string(),
            ));
        }
        for unbound in &held.identity.unbound {
            found.push(Seed::wrong(&release::IDENTITY_BOUND, unbound.clone()));
        }
        for error in &held.identity.blind {
            found.push(Seed::blind(&release::IDENTITY_BOUND, error.clone()));
        }
        spec(&held.release, &mut found);
        if !held.release.widths.is_empty() {
            measured(&held.release, &mut found, &observed());
        }
        found
    }
}

fn spec(release: &Release, found: &mut Found) {
    if let Some(refusal) = &release.refusal {
        found.push(Seed::wrong(
            &release::SPEC_DECLARED,
            format!("plumb.toml declares a release the current Plumb refuses: {refusal}"),
        ));
    }
    if let Some(misnamed) = &release.misnamed {
        found.push(Seed::wrong(&release::SPEC_DECLARED, misnamed.clone()));
    }
    if let Some(blind) = &release.blind {
        found.push(Seed::blind(&release::SPEC_DECLARED, blind));
    }
    if let Some(evidence) = &release.unsettled {
        found.push(Seed::noted(&release::STABLE_REJOIN, evidence));
    }
}

fn measured(release: &Release, found: &mut Found, widths: &Widths) {
    let rules = &crate::catalog::set::current().release;
    for (attachment, held) in &release.widths {
        let permitted = rules
            .products
            .get(&(release.product.clone(), attachment.clone()))
            .or_else(|| rules.permitted.get(attachment))
            .copied()
            .unwrap_or(rules.ceiling);
        if *held > permitted {
            found.push(Seed::wrong(
                &release::ATTACHMENT_PERMITTED,
                format!(
                    "the {attachment} attachment declares {held} packages and Plumb permits {permitted}; widening it is a change to Plumb"
                ),
            ));
            continue;
        }
        if let Some(seed) = gap(attachment, *held, widths) {
            found.push(seed);
        }
    }
}

fn gap(attachment: &str, held: usize, widths: &Widths) -> Option<Seed> {
    match widths {
        Widths::Blind(error) => Some(Seed::unknown(
            &release::ATTACHMENT_EXERCISED,
            format!(
                "the {attachment} attachment declares {held} packages and the family's released width could not be read: {error}"
            ),
        )),
        Widths::Known(widths) => wider(attachment, held, widths),
    }
}

fn wider(attachment: &str, held: usize, widths: &BTreeMap<String, usize>) -> Option<Seed> {
    let exercised = widths.get(attachment).copied().unwrap_or(0);
    (held > exercised).then(|| {
        Seed::noted(
            &release::ATTACHMENT_EXERCISED,
            format!(
                "the {attachment} attachment declares {held} packages and the family has released {exercised}; this width has never run"
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use crate::judge::finding::Found;
    use crate::shape::pair::Release;
    use std::collections::BTreeSet;

    #[test]
    fn simplex() {
        let release = Release {
            product: "simplex".into(),
            attachments: BTreeSet::from(["binary".into(), "simplex".into()]),
            ..Release::default()
        };
        let mut found = Found::new();
        super::spec(&release, &mut found);
        let wrong: Vec<&str> = found
            .iter()
            .filter(|seed| seed.grade == "out of true")
            .map(|seed| seed.evidence.as_str())
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
        assert!(release.widths.is_empty());
    }
}
