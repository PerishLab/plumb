mod harvest;

use clap::Subcommand;
use plumb::cli::Root;
use plumb::specs::{Bound, Next, Receipt, Snapshot, World};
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
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        generation: Option<String>,
    },
    #[command(about = "Record a merged issue generation in the overlay sequence")]
    Merge {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        issue: u64,
        #[arg(long)]
        generation: String,
        #[arg(long)]
        sequence: u64,
        #[arg(long)]
        version: String,
    },
    #[command(about = "Fetch a baseline, its overlays, and an optional issue generation")]
    Pull {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        version: String,
        #[arg(long)]
        issue: Option<u64>,
        #[arg(long, requires = "issue")]
        generation: Option<String>,
        #[arg(long)]
        refresh: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Fold merged overlays into the next baseline snapshot")]
    Fold {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        audit: Option<String>,
        #[arg(long)]
        retire: Vec<String>,
        #[arg(long)]
        publish: bool,
        #[arg(long)]
        json: bool,
    },
}

pub struct Seat<'a> {
    root: &'a Path,
}

impl<'a> Seat<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self { root }
    }

    pub fn authority(&self) -> Result<String, String> {
        plumb::specs::source(&document(self.root)?)
    }

    pub fn lodge(
        &self,
        dir: &Path,
        issue: u64,
        generation: Option<&str>,
    ) -> Result<Receipt, String> {
        let text = document(self.root)?;
        let ns = plumb::specs::namespace(&text)?;
        let files = harvest::units(dir)?;
        let control = plumb::specs::Writer::open()?;
        plumb::specs::Writer::new(&control).lodge(&ns, issue, &files, generation)
    }

    pub fn merge(
        &self,
        issue: u64,
        generation: &str,
        sequence: u64,
        version: &str,
    ) -> Result<Receipt, String> {
        let text = document(self.root)?;
        let ns = plumb::specs::namespace(&text)?;
        let control = plumb::specs::Writer::open()?;
        let binding = plumb::specs::Binding {
            number: issue,
            generation,
            sequence,
            version,
        };
        plumb::specs::Writer::new(&control).merge(&ns, &binding)
    }

    pub fn pull(
        &self,
        version: &str,
        issue: Option<Bound>,
        refresh: bool,
    ) -> Result<World, String> {
        let text = document(self.root)?;
        let ns = plumb::specs::namespace(&text)?;
        let origin = plumb::specs::source(&text)?;
        let query = plumb::specs::Query {
            version: version.to_string(),
            issue,
        };
        plumb::specs::pull(&origin, &ns, &query, refresh)
    }

    pub fn fold(&self, from: &str, next: &Next<'_>, publish: bool) -> Result<Snapshot, String> {
        let text = document(self.root)?;
        let ns = plumb::specs::namespace(&text)?;
        let origin = plumb::specs::source(&text)?;
        plumb::specs::Request {
            ns: &ns,
            authority: &origin,
            from,
            next,
        }
        .ratchet(publish)
    }
}

struct Shown<'a> {
    root: &'a str,
    version: &'a str,
    number: Option<u64>,
    generation: Option<String>,
    refresh: bool,
    json: bool,
}

struct Rollover<'a> {
    root: &'a str,
    from: &'a str,
    to: &'a str,
    audit: Option<String>,
    retire: Vec<String>,
    publish: bool,
    json: bool,
}

pub fn run(deed: Deed) -> i32 {
    match deed {
        Deed::Authority { target } => report(&Seat::new(Path::new(&target.root)).authority()),
        Deed::Lodge {
            target,
            issue,
            dir,
            generation,
        } => {
            let seat = Seat::new(Path::new(&target.root));
            report(
                &seat
                    .lodge(&dir, issue, generation.as_deref())
                    .map(|held| held.key),
            )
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
                    .merge(issue, &generation, sequence, &version)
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
            version: &version,
            number: issue,
            generation,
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
            publish,
            json,
        } => Rollover {
            root: &target.root,
            from: &from,
            to: &to,
            audit,
            retire,
            publish,
            json,
        }
        .render(),
    }
}

impl Shown<'_> {
    fn render(&self) -> i32 {
        let issue = match bound(self.number, self.generation.clone()) {
            Ok(issue) => issue,
            Err(error) => return fail(&error),
        };
        match Seat::new(Path::new(self.root)).pull(self.version, issue, self.refresh) {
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
        match Seat::new(Path::new(self.root)).fold(self.from, &next, self.publish) {
            Ok(snapshot) => emit(self.json, &folded(&snapshot), &snapshot.bundle.digest),
            Err(error) => fail(&error),
        }
    }
}

fn bound(number: Option<u64>, generation: Option<String>) -> Result<Option<Bound>, String> {
    match (number, generation) {
        (None, None) => Ok(None),
        (Some(number), Some(generation)) => Ok(Some(Bound { number, generation })),
        (Some(_), None) => Err("spec issue generation is missing".into()),
        (None, Some(_)) => Err("spec issue number is missing".into()),
    }
}

fn document(root: &Path) -> Result<String, String> {
    let path = root.join("plumb.toml");
    std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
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
