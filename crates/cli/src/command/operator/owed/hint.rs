use crate::shape::release::Spec;
use std::path::{Path, PathBuf};

pub fn observed(spec: &Spec, marker: &str, home: Option<&Path>) -> Option<String> {
    let home = home.filter(|_| spec.skill)?;
    let product = &spec.product;
    let advice = remedy(spec, marker, home);
    let lagging = plumb::skill::briefs(home, product)
        .into_iter()
        .filter(|brief| brief.below(marker))
        .map(|brief| {
            let held = brief.version.as_deref().map_or_else(
                || "no brief".to_string(),
                |version| format!("the {version} brief, below {marker}"),
            );
            format!(
                "  {} seat {} holds {held}: {advice}",
                brief.seat.agent,
                brief.seat.path.display()
            )
        })
        .collect::<Vec<_>>();
    if lagging.is_empty() {
        return None;
    }
    Some(format!(
        "observed on this machine, not owed:\n{}",
        lagging.join("\n")
    ))
}

fn remedy(spec: &Spec, marker: &str, home: &Path) -> String {
    let product = &spec.product;
    let base = spec.authority.trim_end_matches('/');
    if base.is_empty() {
        return format!("install {product} {marker}, then run {product} skill upgrade");
    }
    let action = if seated(home, product).exists() {
        "update"
    } else {
        "install"
    };
    let command = if cfg!(windows) {
        format!(
            r#"powershell -NoProfile -Command "& ([scriptblock]::Create((irm '{base}/manage.ps1'))) {action}""#
        )
    } else {
        format!("curl -fsSL {base}/manage.sh | sh -s -- {action}")
    };
    format!("{command}, then run {product} skill upgrade")
}

fn seated(home: &Path, product: &str) -> PathBuf {
    let share = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("share"))
    } else {
        home.join(".local").join("share")
    };
    share.join(product).join(format!(".{product}-manager"))
}
