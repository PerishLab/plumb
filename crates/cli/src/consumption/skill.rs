pub use command::Deed;
use plumb::rig::{Rig, Rules};
use plumb::seat::release::Authority;
use plumb::skill::{Kit, command};
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Request {
    #[arg(long, global = true, default_value = "plumb")]
    pub product: String,
    #[command(subcommand)]
    pub deed: Deed,
}

pub fn run(request: Request) -> i32 {
    if !plumb::skill::valid(&request.product) {
        return sour(&format!("invalid product namespace: {}", request.product));
    }
    let rig = match Rig::resolve(None, &Rig::prefix(), &plumb::config::value) {
        Ok(rig) => rig,
        Err(error) => return sour(&error.to_string()),
    };
    if rig.home.is_empty() {
        return sour("no data home; set PLUMB_HOME");
    }
    let home = plumb::config::home().unwrap_or_else(|| PathBuf::from("."));
    if request.product == "plumb" {
        let kit = Kit {
            name: "plumb".to_string(),
            home,
            state: PathBuf::from(&rig.home).join("state").join("skills.json"),
            url: rig.releases.clone(),
        };
        let depot = kit.depot(&rig.rules.source, "plumb", plumb::version!("PLUMB"));
        return command::Command("plumb").run(&depot, request.deed);
    }
    let kit = Kit {
        name: request.product.clone(),
        home,
        state: PathBuf::from(&rig.home)
            .join("state")
            .join("skills")
            .join(format!("{}.json", request.product)),
        url: releases(&rig, &request.product),
    };
    let source = origin(&rig, &request.product);
    let depot = kit.foreign(&source, &request.product);
    command::Command("plumb").run(&depot, request.deed)
}

fn releases(rig: &Rig, product: &str) -> String {
    if rig.releases != Rig::default().releases {
        rig.releases.clone()
    } else {
        Authority::product(product).base().to_string()
    }
}

fn origin(rig: &Rig, product: &str) -> String {
    if rig.rules.source != Rules::default().source {
        rig.rules.source.clone()
    } else {
        format!("https://depot.{product}.perish.uk")
    }
}

fn sour(note: &str) -> i32 {
    eprintln!("plumb skill: {note}");
    1
}
