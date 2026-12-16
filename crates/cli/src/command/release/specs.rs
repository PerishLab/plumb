mod binding;
pub(super) mod harvest;
mod seat;

use clap::Subcommand;
use plumb::cli::Root;
use plumb::specs::{Bound, Next, Snapshot, World};
use seat::{Fold, Lodged, Seat};
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum Deed {
    #[command(about = "Print the resolved specs authority")]
    Authority {
        #[command(flatten)]
        target: Root,
    },
    #[command(about = "Lodge an issue generation with a create-only put")]
    Lodge {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        issue: u64,
        #[arg(
            long,
            help = "Directory of .sx unit specs (optional when --retire is given)"
        )]
        dir: Option<PathBuf>,
        #[arg(long, help = "Relative .sx spec path to retire")]
        retire: Vec<String>,
        #[arg(long)]
        generation: Option<String>,
        #[arg(
            long,
            help = "Bind the verified issue and generation in [release.specs.issues] in plumb.toml"
        )]
        bind: bool,
    },
    #[command(about = "Record a merged issue generation in the overlay sequence")]
    Merge {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        issue: u64,
        #[arg(long)]
        generation: String,
        #[arg(
            long,
            help = "Overlay sequence (defaults to the next contiguous sequence)"
        )]
        sequence: Option<u64>,
        #[arg(long, help = "Baseline version (defaults to [release.specs] version)")]
        version: Option<String>,
    },
    #[command(about = "Fetch a baseline, its overlays, and optional issue generations")]
    Pull {
        #[command(flatten)]
        target: Root,
        #[arg(long, help = "Baseline version (defaults to [release.specs])")]
        version: Option<String>,
        #[arg(long)]
        issue: Vec<u64>,
        #[arg(long)]
        generation: Vec<String>,
        #[arg(long)]
        refresh: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Fold overlays and in-flight issues into the next baseline snapshot")]
    Fold {
        #[command(flatten)]
        target: Root,
        #[arg(
            long,
            help = "Prior baseline version (defaults to [release.specs] version)"
        )]
        from: Option<String>,
        #[arg(long, alias = "version", help = "Next baseline version")]
        to: String,
        #[arg(long)]
        audit: Option<String>,
        #[arg(long)]
        retire: Vec<String>,
        #[arg(long, help = "Additional local .sx overlay directory to fold")]
        overlay: Vec<PathBuf>,
        #[arg(long)]
        publish: bool,
        #[arg(
            long,
            help = "Update [release.specs] version and clear [release.specs.issues] in plumb.toml"
        )]
        bind: bool,
        #[arg(long)]
        json: bool,
    },
}

struct Shown<'a> {
    root: &'a str,
    version: Option<&'a str>,
    numbers: Vec<u64>,
    generations: Vec<String>,
    refresh: bool,
    json: bool,
}

struct Rollover<'a> {
    root: &'a str,
    from: Option<&'a str>,
    to: &'a str,
    audit: Option<String>,
    retire: Vec<String>,
    overlay: Vec<PathBuf>,
    publish: bool,
    bind: bool,
    json: bool,
}

pub fn run(deed: Deed) -> i32 {
    match deed {
        Deed::Authority { target } => report(&Seat::new(Path::new(&target.root)).authority()),
        Deed::Lodge {
            target,
            issue,
            dir,
            retire,
            generation,
            bind,
        } => {
            let seat = Seat::new(Path::new(&target.root));
            let input = Lodged {
                dir: dir.as_deref(),
                issue,
                retire: &retire,
                generation: generation.as_deref(),
                bind,
            };
            report(&seat.lodge(&input).map(|held| held.key))
        }
        Deed::Merge {
            target,
            issue,
            generation,
            sequence,
            version,
        } => {
            let seat = Seat::new(Path::new(&target.root));
            report(
                &seat
                    .merge(issue, &generation, sequence, version.as_deref())
                    .map(|held| held.key),
            )
        }
        Deed::Pull {
            target,
            version,
            issue,
            generation,
            refresh,
            json,
        } => Shown {
            root: &target.root,
            version: version.as_deref(),
            numbers: issue,
            generations: generation,
            refresh,
            json,
        }
        .render(),
        Deed::Fold {
            target,
            from,
            to,
            audit,
            retire,
            overlay,
            publish,
            bind,
            json,
        } => Rollover {
            root: &target.root,
            from: from.as_deref(),
            to: &to,
            audit,
            retire,
            overlay,
            publish,
            bind,
            json,
        }
        .render(),
    }
}

impl Shown<'_> {
    fn render(&self) -> i32 {
        let issues = match bounds(&self.numbers, &self.generations) {
            Ok(issues) => issues,
            Err(error) => return fail(&error),
        };
        match Seat::new(Path::new(self.root)).pull(self.version, &issues, self.refresh) {
            Ok(world) => emit(self.json, &listed(&world), &world.digest),
            Err(error) => fail(&error),
        }
    }
}

impl Rollover<'_> {
    fn render(&self) -> i32 {
        let next = Next {
            version: self.to,
            audit: self.audit.as_deref(),
            retire: &self.retire,
        };
        let input = Fold {
            from: self.from,
            overlay: &self.overlay,
            next: &next,
            publish: self.publish,
            bind: self.bind,
        };
        match Seat::new(Path::new(self.root)).fold(&input) {
            Ok(snapshot) => emit(self.json, &folded(&snapshot), &snapshot.bundle.digest),
            Err(error) => fail(&error),
        }
    }
}

fn bounds(numbers: &[u64], generations: &[String]) -> Result<Vec<Bound>, String> {
    if numbers.len() > generations.len() {
        return Err("spec issue generation is missing".into());
    }
    if generations.len() > numbers.len() {
        return Err("spec issue number is missing".into());
    }
    let mut issues: Vec<Bound> = numbers
        .iter()
        .zip(generations.iter())
        .map(|(&number, generation)| Bound {
            number,
            generation: generation.clone(),
        })
        .collect();
    issues.sort_by_key(|bound| bound.number);
    for pair in issues.windows(2) {
        if pair[0].number == pair[1].number {
            return Err(format!("duplicate spec issue #{}", pair[0].number));
        }
    }
    Ok(issues)
}

fn listed(world: &World) -> serde_json::Value {
    serde_json::json!({
        "schema": "specs.world/v1",
        "digest": world.digest,
        "version": world.version,
        "overlays": world.overlays,
        "files": world.files.keys().collect::<Vec<_>>(),
    })
}

fn folded(snapshot: &Snapshot) -> serde_json::Value {
    serde_json::json!({
        "schema": "specs.fold/v1",
        "digest": snapshot.bundle.digest,
        "version": snapshot.version,
        "files": snapshot.files.keys().collect::<Vec<_>>(),
        "retired": snapshot.retired,
    })
}

fn emit(json: bool, report: &serde_json::Value, plain: &str) -> i32 {
    if json {
        match serde_json::to_string(report) {
            Ok(text) => {
                println!("{text}");
                0
            }
            Err(error) => fail(&error.to_string()),
        }
    } else {
        println!("{plain}");
        0
    }
}

fn report(result: &Result<String, String>) -> i32 {
    match result {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(error) => fail(error),
    }
}

fn fail(error: &str) -> i32 {
    eprintln!("plumb specs: {error}");
    1
}
