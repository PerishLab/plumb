use std::fs;
use std::io::Write;
use std::path::Path;
use toml_edit::{Document, Item, TableLike};

pub(super) fn install(root: &Path, text: &str, issue: u64, generation: &str) -> Result<(), String> {
    let next = render(text, issue, generation)?;
    if next == text {
        return Ok(());
    }
    let target = root.join("plumb.toml");
    replace(&target, text, &next)
        .map_err(|error| format!("cannot bind {}: {error}", target.display()))
}

fn replace(target: &Path, text: &str, next: &str) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(target)?;
    if !metadata.is_file() {
        return Err(std::io::Error::other("manifest must be a regular file"));
    }
    let mut draft = tempfile::NamedTempFile::new_in(target.parent().unwrap_or(Path::new(".")))?;
    draft.write_all(next.as_bytes())?;
    draft.as_file().set_permissions(metadata.permissions())?;
    if fs::read_to_string(target)? != text {
        return Err(std::io::Error::other("manifest changed during lodge"));
    }
    draft.persist(target)?;
    Ok(())
}

fn render(text: &str, issue: u64, generation: &str) -> Result<String, String> {
    let document =
        Document::parse(text).map_err(|error| format!("cannot parse plumb.toml: {error}"))?;
    let release = document.get("release");
    let specs = release
        .and_then(Item::as_table_like)
        .and_then(|held| held.get("specs"));
    let mut next = text.to_string();
    let mut edits = Vec::new();
    let mut missing = Vec::new();
    let table = specs.and_then(Item::as_table_like);
    let number =
        i64::try_from(issue).map_err(|_| "spec issue number exceeds TOML integer range")?;
    for (key, value) in [
        ("issue", toml_edit::Value::from(number)),
        ("generation", generation.into()),
    ] {
        if let Some(held) = table.and_then(|table| table.get(key)) {
            let span = held.span().ok_or("spec binding has no source span")?;
            let equal = match &value {
                toml_edit::Value::Integer(_) => held.as_integer() == value.as_integer(),
                _ => held.as_str() == value.as_str(),
            };
            if equal {
                continue;
            }
            let value = spelling(&text[span.clone()], value);
            edits.push((span, value));
        } else {
            missing.push((key, value));
        }
    }
    if !missing.is_empty() {
        let (offset, addition) = Layout(text).insert(release, specs, &missing)?;
        edits.push((offset..offset, addition));
    }
    edits.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
    for (span, value) in edits {
        next.replace_range(span, &value);
    }
    Ok(next)
}

fn spelling(prior: &str, value: toml_edit::Value) -> String {
    if let Some(value) = value.as_str() {
        for quote in ["'''", "\"\"\"", "'"] {
            if prior.starts_with(quote) {
                return format!("{quote}{value}{quote}");
            }
        }
    }
    value.to_string()
}

struct Layout<'a>(&'a str);

impl Layout<'_> {
    fn insert(
        &self,
        release: Option<&Item>,
        specs: Option<&Item>,
        missing: &[(&str, toml_edit::Value)],
    ) -> Result<(usize, String), String> {
        if let Some(held) = specs.filter(|held| !dotted(held)) {
            return self.inside(held, "", missing);
        }
        let enclosing =
            release.filter(|held| !dotted(held) && (specs.is_some() || held.is_inline_table()));
        if let Some(held) = enclosing {
            return self.inside(held, "specs.", missing);
        }
        let ending = self.ending();
        if specs.is_some() {
            return Ok((0, lines("release.specs.", missing, ending)));
        }
        let prefix = if self.0.ends_with('\n') { "" } else { ending };
        let addition = format!(
            "{prefix}{ending}[release.specs]{ending}{}",
            lines("", missing, ending)
        );
        Ok((self.0.len(), addition))
    }

    fn inside(
        &self,
        held: &Item,
        prefix: &str,
        missing: &[(&str, toml_edit::Value)],
    ) -> Result<(usize, String), String> {
        let span = held.span().ok_or("spec table has no source span")?;
        if let Some(table) = held.as_inline_table() {
            let mut addition = missing
                .iter()
                .map(|(key, value)| format!(" {prefix}{key} = {value}"))
                .collect::<Vec<_>>()
                .join(",");
            if !table.is_empty() {
                addition.push(',');
            }
            return Ok((span.start + 1, addition));
        }
        let ending = self.ending();
        let addition = lines(prefix, missing, ending);
        match self.0[span.end..].find('\n') {
            Some(offset) => Ok((span.end + offset + 1, addition)),
            None => Ok((self.0.len(), format!("{ending}{addition}"))),
        }
    }

    fn ending(&self) -> &str {
        if self
            .0
            .split_once('\n')
            .is_some_and(|(line, _)| line.ends_with('\r'))
        {
            "\r\n"
        } else {
            "\n"
        }
    }
}

fn dotted(held: &Item) -> bool {
    held.as_table_like().is_some_and(TableLike::is_dotted)
}

fn lines(prefix: &str, missing: &[(&str, toml_edit::Value)], ending: &str) -> String {
    missing
        .iter()
        .map(|(key, value)| format!("{prefix}{key} = {value}{ending}"))
        .collect()
}
