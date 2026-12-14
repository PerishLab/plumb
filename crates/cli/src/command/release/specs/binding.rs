use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use toml_edit::{DocumentMut, InlineTable, Item, Table, TableLike, Value};

pub(super) fn install(
    root: &Path,
    text: &str,
    number: u64,
    generation: &str,
) -> Result<(), String> {
    let next = issue(text, number, generation)?;
    commit(root, text, &next)
}

pub(super) fn fold(root: &Path, text: &str, version: &str) -> Result<(), String> {
    let next = rolled(text, version)?;
    commit(root, text, &next)
}

fn commit(root: &Path, text: &str, next: &str) -> Result<(), String> {
    if next == text {
        return Ok(());
    }
    let target = root.join("plumb.toml");
    replace(&target, text, next)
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
        return Err(std::io::Error::other("manifest changed during operation"));
    }
    draft.persist(target)?;
    Ok(())
}

fn issue(text: &str, number: u64, generation: &str) -> Result<String, String> {
    if number == 0 {
        return Err("spec issue number must be positive".into());
    }
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|error| format!("cannot parse plumb.toml: {error}"))?;
    let (specs, inline) = locate(&mut doc, true)?;
    forbid(specs)?;
    let mut held = entries(specs)?;
    let entry = match held.map.get(&number) {
        Some(old) => styled(generation, old),
        None => Value::from(generation),
    };
    held.map.insert(number, entry);
    if inline || held.inline {
        let mut table = InlineTable::new();
        for (key, value) in held.map {
            table.insert(key.to_string(), value);
        }
        specs.insert("issues", Item::Value(Value::InlineTable(table)));
    } else {
        let mut table = Table::new();
        table.set_implicit(false);
        table.set_dotted(false);
        if let Some(decor) = held.header {
            *table.decor_mut() = decor;
        }
        for (key, value) in held.map {
            table.insert(&key.to_string(), Item::Value(value));
        }
        specs.insert("issues", Item::Table(table));
    }
    Ok(doc.to_string())
}

fn rolled(text: &str, version: &str) -> Result<String, String> {
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|error| format!("cannot parse plumb.toml: {error}"))?;
    let (specs, _) = locate(&mut doc, false)?;
    forbid(specs)?;
    specs.remove("issues");
    let value = match specs.get("version").and_then(Item::as_value) {
        Some(old) => styled(version, old),
        None => Value::from(version),
    };
    specs.insert("version", Item::Value(value));
    Ok(doc.to_string())
}

fn locate(doc: &mut DocumentMut, implicit: bool) -> Result<(&mut dyn TableLike, bool), String> {
    if !doc.contains_key("release") {
        let mut table = Table::new();
        table.set_implicit(true);
        doc.insert("release", Item::Table(table));
    }
    let inline = doc["release"].is_inline_table();
    let release = doc
        .get_mut("release")
        .and_then(Item::as_table_like_mut)
        .ok_or("[release] must be a table")?;
    if !release.contains_key("specs") {
        if inline {
            release.insert("specs", Item::Value(Value::InlineTable(InlineTable::new())));
        } else {
            let mut table = Table::new();
            table.set_implicit(implicit);
            release.insert("specs", Item::Table(table));
        }
    }
    let item = release
        .get_mut("specs")
        .ok_or("[release.specs] must be a table")?;
    let nested = inline || item.is_inline_table();
    if !implicit && let Some(table) = item.as_table_mut() {
        table.set_implicit(false);
    }
    let specs = item
        .as_table_like_mut()
        .ok_or("[release.specs] must be a table")?;
    Ok((specs, nested))
}

fn forbid(specs: &dyn TableLike) -> Result<(), String> {
    if specs.contains_key("issue") || specs.contains_key("generation") {
        return Err(
            "[release.specs] legacy scalar issue/generation is forbidden; use [release.specs.issues]"
                .into(),
        );
    }
    Ok(())
}

struct Issues {
    map: BTreeMap<u64, Value>,
    inline: bool,
    header: Option<toml_edit::Decor>,
}

fn entries(specs: &dyn TableLike) -> Result<Issues, String> {
    let mut map = BTreeMap::new();
    let Some(item) = specs.get("issues") else {
        return Ok(Issues {
            map,
            inline: false,
            header: None,
        });
    };
    let inline = item.is_inline_table();
    let header = item.as_table().map(|table| table.decor().clone());
    let table = item
        .as_table_like()
        .ok_or("[release.specs.issues] must be a table")?;
    for (key, value) in table.iter() {
        let number = key.parse::<u64>().map_err(|_| {
            format!("[release.specs.issues] key must be a positive decimal integer: {key}")
        })?;
        if number == 0 || number.to_string() != key {
            return Err(format!(
                "[release.specs.issues] key must be a positive decimal integer: {key}"
            ));
        }
        let held = value
            .as_value()
            .filter(|held| held.as_str().is_some())
            .ok_or_else(|| format!("[release.specs.issues] entry {key} must be a string"))?;
        map.insert(number, held.clone());
    }
    Ok(Issues {
        map,
        inline,
        header,
    })
}

fn styled(raw: &str, old: &Value) -> Value {
    let mut next = Value::from(raw);
    *next.decor_mut() = old.decor().clone();
    next
}
