use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

pub struct Rules {
    pub dirs: BTreeSet<String>,
    pub lanes: BTreeSet<String>,
    pub retired: Vec<(String, String)>,
    pub blacklist: BTreeSet<String>,
    pub refused: BTreeSet<String>,
    pub simplex: Simplex,
    pub minimum: BTreeMap<String, semver::Version>,
    pub release: Release,
}

pub struct Simplex {
    pub scopes: BTreeSet<String>,
    pub channel: String,
    pub locks: BTreeSet<String>,
}

pub struct Cargo {
    pub registry: &'static str,
    pub index: &'static str,
}

pub const CARGO: Cargo = Cargo {
    registry: "perish",
    index: "sparse+https://cargo.perish.uk/",
};

pub struct Release {
    pub ceiling: usize,
    pub permitted: BTreeMap<String, usize>,
    pub products: BTreeMap<(String, String), usize>,
}

const SETS: [&str; 7] = [
    "deps",
    "document",
    "limit",
    "release",
    "scan",
    "seat",
    "structure",
];

static POLICY: LazyLock<Result<toml::Table, String>> =
    LazyLock::new(|| table("rules/suites/shape.toml").and_then(shaped));

static LIMIT: LazyLock<Result<toml::Table, String>> =
    LazyLock::new(|| table("rules/atoms/limit.toml"));

static RULES: LazyLock<Result<Rules, String>> = LazyLock::new(build);
pub fn prepare() -> Result<(), String> {
    policy()?;
    LIMIT.as_ref().map_err(Clone::clone)?;
    rules()?;
    Ok(())
}

pub fn policy() -> Result<&'static toml::Table, String> {
    POLICY.as_ref().map_err(Clone::clone)
}

pub fn rules() -> Result<&'static Rules, String> {
    RULES.as_ref().map_err(Clone::clone)
}

fn measures() -> &'static toml::Table {
    LIMIT
        .as_ref()
        .expect("limit access must follow depot preparation")
}

fn carried() -> &'static Rules {
    rules().expect("rule access must follow depot preparation")
}

fn shaped(table: toml::Table) -> Result<toml::Table, String> {
    for name in ["shape", "web"] {
        if table
            .get(name)
            .and_then(toml::Value::as_array)
            .is_none_or(Vec::is_empty)
        {
            return Err(format!("rules/suites/shape.toml must hold {name} rows"));
        }
    }
    Ok(table)
}

pub fn limits() -> BTreeMap<String, i64> {
    measured(measures())
}

fn measured(policy: &toml::Table) -> BTreeMap<String, i64> {
    policy
        .get("limit")
        .and_then(toml::Value::as_table)
        .map(|table| {
            table
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_integer()?)))
                .collect()
        })
        .unwrap_or_else(|| panic!("rules/atoms/limit.toml must hold a limit table"))
}

pub fn setting(section: &str, key: &str) -> bool {
    measures()
        .get(section)
        .and_then(|table| table.get(key))
        .and_then(toml::Value::as_bool)
        .unwrap_or_else(|| panic!("rules/atoms/limit.toml must hold {section}.{key}"))
}

pub fn read(name: &str) -> Result<toml::Table, String> {
    if !SETS.contains(&name) {
        return Err(format!("rule://{name} names no released set"));
    }
    table(&format!("rules/atoms/{name}.toml"))
}

pub fn current() -> &'static Rules {
    carried()
}

fn table(path: &str) -> Result<toml::Table, String> {
    let text = plumb::depot::rules()?.read(path)?;
    text.parse()
        .map_err(|error| format!("{path} does not parse: {error}"))
}

fn build() -> Result<Rules, String> {
    let structure = table("rules/atoms/structure.toml")?;
    let deps = table("rules/atoms/deps.toml")?;
    let release = table("rules/atoms/release.toml")?;
    let retired = deps
        .get("retired")
        .and_then(toml::Value::as_array)
        .map(|list| {
            list.iter()
                .map(|entry| {
                    let name = required(entry, "name", "rules/atoms/deps.toml retired entry")?;
                    let held = required(entry, "use", "rules/atoms/deps.toml retired entry")?;
                    Ok((name, held))
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .transpose()?
        .unwrap_or_default();
    let blacklist = listed(deps.get("blacklist"), "blacklist")?;
    let refused = listed(
        deps.get("loader").and_then(|held| held.get("refused")),
        "loader.refused",
    )?;
    let simplex = simplex(deps.get("simplex"))?;
    Ok(Rules {
        dirs: members(&structure, "dir"),
        lanes: members(&structure, "lane"),
        retired,
        blacklist,
        refused,
        simplex,
        minimum: Rules::minimum(deps.get("minimum"))?,
        release: Release {
            ceiling: ceiling(&release)?,
            permitted: counted(&release, "permitted"),
            products: products(release.get("product")),
        },
    })
}

fn listed(value: Option<&toml::Value>, key: &str) -> Result<BTreeSet<String>, String> {
    value
        .and_then(toml::Value::as_array)
        .map(|list| {
            list.iter()
                .map(|value| {
                    value
                        .as_str()
                        .map(str::to_string)
                        .ok_or_else(|| format!("rules/atoms/deps.toml {key} must hold strings"))
                })
                .collect::<Result<BTreeSet<_>, _>>()
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

fn members(doc: &toml::Table, key: &str) -> BTreeSet<String> {
    doc.get(key)
        .and_then(|value| value.get("member"))
        .and_then(toml::Value::as_array)
        .map(|list| list.iter().filter_map(permitted).collect())
        .unwrap_or_default()
}

fn permitted(value: &toml::Value) -> Option<String> {
    if value.get("kind").and_then(toml::Value::as_str) == Some("retired") {
        return None;
    }
    value
        .get("name")
        .and_then(toml::Value::as_str)
        .map(str::to_string)
}

fn ceiling(doc: &toml::Table) -> Result<usize, String> {
    doc.get("ceiling")
        .and_then(toml::Value::as_integer)
        .and_then(|held| usize::try_from(held).ok())
        .ok_or_else(|| "rules/atoms/release.toml must name ceiling".to_string())
}

fn counted(doc: &toml::Table, key: &str) -> BTreeMap<String, usize> {
    doc.get(key)
        .and_then(toml::Value::as_table)
        .map(tallied)
        .unwrap_or_default()
}

fn products(value: Option<&toml::Value>) -> BTreeMap<(String, String), usize> {
    let mut found = BTreeMap::new();
    let Some(table) = value.and_then(toml::Value::as_table) else {
        return found;
    };
    for (product, widths) in table {
        let Some(widths) = widths.as_table() else {
            continue;
        };
        for (attachment, held) in tallied(widths) {
            found.insert((product.clone(), attachment), held);
        }
    }
    found
}

fn tallied(table: &toml::Table) -> BTreeMap<String, usize> {
    table
        .iter()
        .filter_map(|(name, value)| {
            let held = value.as_integer()?;
            usize::try_from(held).ok().map(|held| (name.clone(), held))
        })
        .collect()
}

fn simplex(value: Option<&toml::Value>) -> Result<Simplex, String> {
    let Some(table) = value else {
        return Ok(Simplex {
            scopes: BTreeSet::from(["perish".to_string()]),
            channel: "stable".to_string(),
            locks: BTreeSet::from(["simplex.lock".to_string()]),
        });
    };
    let scopes = listed(table.get("scopes"), "simplex.scopes")?;
    let locks = listed(table.get("lockfiles"), "simplex.lockfiles")?;
    let channel = required(table, "channel", "rules/atoms/deps.toml simplex")?;
    Ok(Simplex {
        scopes,
        channel,
        locks,
    })
}

fn required(value: &toml::Value, key: &str, place: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(toml::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("{place} must name {key}"))
}

pub(crate) fn stable(raw: &str) -> Option<semver::Version> {
    let version = semver::Version::parse(raw.strip_prefix('v')?).ok()?;
    let zero = version.major == 0 && version.minor == 0 && version.patch == 0;
    (version.pre.is_empty() && version.build.is_empty() && !zero).then_some(version)
}

impl Rules {
    pub(crate) fn minimum(
        value: Option<&toml::Value>,
    ) -> Result<BTreeMap<String, semver::Version>, String> {
        let Some(value) = value else {
            return Ok(BTreeMap::new());
        };
        let table = value
            .as_table()
            .ok_or_else(|| "rules/atoms/deps.toml minimum must be a table".to_string())?;
        let mut found = BTreeMap::new();
        for (tool, item) in table {
            let raw = item
                .as_str()
                .ok_or_else(|| format!("rules/atoms/deps.toml minimum.{tool} must be a string"))?;
            let version = stable(raw).ok_or_else(|| {
                format!("rules/atoms/deps.toml minimum.{tool} must be a stable vX.Y.Z version")
            })?;
            found.insert(tool.clone(), version);
        }
        Ok(found)
    }
}
