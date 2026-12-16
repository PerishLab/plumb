mod anchor;
mod catalog;
mod command;
mod consumption;
mod execution;
use execution::{cargo, diagnostic, observation};
mod judge;
mod shape;

use clap::{Parser, Subcommand};
use plumb::cli::Root;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "plumb",
    version = plumb::version!("PLUMB"),
    long_about = "Judge, prove, and deliver repositories.\n\nOptional Locus observation is disabled by default. Configure [locus] enabled = true in PLUMB_HOME/plumb.toml (default data home: .plumb under your home; LOCALAPPDATA/plumb on Windows). Set endpoint and key_file together for authenticated HTTPS. On Unix an optional absolute sender path to the locus executable lets the command exit while delivery continues. With no local endpoint, key_file or sender, LOCUS_API, LOCUS_API_KEY_FILE and optional LOCUS_SENDER supply the configuration. A local HTTP endpoint uses the original spool. The default is http://127.0.0.1:43308. Drain the HTTPS queue with locus deliver --buffer <PLUMB_HOME>/state/locus.https/plumb. Observation failures produce diagnostics and leave command results intact."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(about = "Identify the current instance from an explicit declaration or its public host key", long_about = plumb::seat::resource!("help/instance.txt"))]
    Instance {
        #[command(flatten)]
        declared: plumb::instance::Arguments,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Verify declared brand consumption against formal package origins and built outputs", long_about = plumb::seat::resource!("help/brand.txt"))]
    Brand {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        json: bool,
    },
    #[command(hide = true, about = "Capture one admitted Cargo test launch", long_about = plumb::seat::resource!("help/runner.txt"))]
    Runner {
        session: PathBuf,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        arguments: Vec<std::ffi::OsString>,
    },
    #[command(about = "Inspect Windtun declarations and current public qualification", long_about = plumb::seat::resource!("help/windtun.txt"))]
    Windtun {
        #[command(subcommand)]
        deed: consumption::qualify::Deed,
    },
    #[command(about = "Inspect source locks and resolve staged Rust file-lock references", long_about = plumb::seat::resource!("help/lock.txt"))]
    Lock {
        #[command(subcommand)]
        deed: consumption::lock::Deed,
    },
    #[command(about = "Read exact lane declarations and immutable public evidence",
        long_about = plumb::seat::resource!("help/lane.txt"))]
    Lane {
        #[command(subcommand)]
        deed: consumption::lane::Deed,
    },
    #[command(about = "Judge this repository against the skeleton and report every finding",
        long_about = plumb::seat::resource!("help/doctor.txt"))]
    Doctor {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        locked: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = "Project a clean topic branch onto its base and wait for its guard",
        long_about = plumb::seat::resource!("help/land.txt")
    )]
    Land {
        #[command(flatten)]
        target: Root,
        #[arg(long, default_value = "main")]
        base: String,
        #[arg(long, default_value = "")]
        title: String,
        #[arg(long, default_value = "")]
        body: String,
        #[arg(long = "no-watch", action = clap::ArgAction::SetFalse)]
        watch: bool,
        #[arg(long = "dry-run")]
        dry: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = "Prove the staged tree, exact CI HEAD, or one committed task boundary",
        long_about = plumb::seat::resource!("help/guard.txt")
    )]
    Guard {
        #[command(flatten)]
        target: Root,
        #[arg(long, requires = "head", requires = "write")]
        base: Option<String>,
        #[arg(long, requires = "base", requires = "write")]
        head: Option<String>,
        #[arg(long)]
        write: Vec<String>,
        #[arg(long, hide = true, conflicts_with_all = ["base", "head", "write"])]
        attach: Option<PathBuf>,
        #[arg(long, conflicts_with_all = ["base", "head", "write", "attach"])]
        refresh: bool,
        #[arg(long)]
        json: bool,
        #[arg(long, value_name = "NEW_FILE")]
        diagnostic: Option<PathBuf>,
    },
    #[command(about = "Resolve first-party manifests and locks to the latest stable",
        long_about = plumb::seat::resource!("help/lift.txt"))]
    Lift {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Run one resumable Auto follow operation through the required Guard",
        long_about = plumb::seat::resource!("help/follow.txt"))]
    Follow {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        json: bool,
        #[arg(long, value_name = "SCOPE/NAME/VERSION/CHANNEL",
            help = "Verify downstream Simplex Lemmas against a proposed coordinate",
            conflicts_with_all = ["retire", "recover", "roots", "token"])]
        verify: Option<String>,
        #[arg(
            long,
            requires = "verify",
            value_name = "DIR",
            help = "Include another Simplex repository in the dependency graph"
        )]
        consumer: Vec<PathBuf>,
        #[arg(long)]
        retire: bool,
        #[arg(long, conflicts_with = "retire", value_name = "AUTO_ISSUE")]
        recover: Option<std::num::NonZeroU64>,
        #[arg(long = "root-ca-file", value_name = "FILE", requires = "token")]
        roots: Option<PathBuf>,
        #[arg(long = "token-file", value_name = "FILE", requires = "roots")]
        token: Option<PathBuf>,
    },
    #[command(about = "Report which repositories a candidate version would reach")]
    Radius {
        #[arg(long, required = true)]
        root: Vec<String>,
        #[arg(long)]
        product: String,
        #[arg(long)]
        candidate: String,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Render the ectropy policy this repository's shape earns")]
    Policy {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        write: bool,
    },
    #[command(
        about = "Install, inspect, and upgrade the briefs a release carries",
        long_about = plumb::seat::resource!("help/skill.txt")
    )]
    Skill {
        #[command(flatten)]
        request: consumption::skill::Request,
    },
    #[command(about = "Query the catalogued law by namespace, tag, standing, or owner")]
    Rule {
        #[command(subcommand)]
        deed: catalog::query::Deed,
    },
    #[command(about = "Read the release notes a version owes")]
    Changelog {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        version: Option<String>,
        #[arg(
            long,
            value_name = "DIR",
            help = "Prove a prepared release note against the diff budget of --version"
        )]
        prove: Option<PathBuf>,
        #[arg(
            long,
            value_name = "DIR",
            conflicts_with = "prove",
            help = "Write a changelog skeleton sized to the diff budget of --version"
        )]
        scaffold: Option<PathBuf>,
    },
    #[command(about = "Project the repository side of the configuration Plumb carries")]
    Configuration {
        #[command(subcommand)]
        deed: consumption::configuration::Deed,
    },
    #[command(
        about = "Render the seats and file groups this repository declares",
        long_about = plumb::seat::resource!("help/layout.txt")
    )]
    Layout {
        #[command(flatten)]
        target: Root,
    },
    #[command(about = "Print the domain toolchain versions this Plumb carries")]
    Metadata {
        key: Option<String>,
        #[arg(long, conflicts_with = "key")]
        json: bool,
    },
    #[command(about = "Read what to do about a finding that names an entry")]
    Cookbook {
        entry: Option<String>,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Record that a wayfinder was read against the authorities it points at")]
    Affirm {
        #[command(flatten)]
        target: Root,
        #[arg(long)]
        write: bool,
    },
    #[command(
        about = "Define and verify one immutable distribution marker",
        long_about = plumb::seat::resource!("help/release.txt")
    )]
    Release {
        #[command(subcommand)]
        deed: command::release::Deed,
    },
    #[command(
        about = "Dispatch every declared medium for one immutable release marker",
        long_about = plumb::seat::resource!("help/ship.txt")
    )]
    Ship {
        #[command(subcommand)]
        deed: command::ship::Deed,
    },
    #[command(
        about = "Move a release's changelog, skill, scene or configuration onto Depot through wharf",
        long_about = plumb::seat::resource!("help/depot.txt")
    )]
    Depot {
        #[command(subcommand)]
        deed: command::depot::Deed,
    },
    #[command(about = "Inspect and reclaim idle Guard build caches",
        long_about = plumb::seat::resource!("help/cache.txt"))]
    Cache {
        #[command(subcommand)]
        deed: command::cache::Deed,
    },
    #[command(
        about = "Resolve, lodge, and fold unit-spec generations",
        long_about = plumb::seat::resource!("help/specs.txt")
    )]
    Specs {
        #[command(subcommand)]
        deed: command::release::specs::Deed,
    },
}

fn main() {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("runner"))
        && let Err(error) = plumb::identity!("PLUMB")
    {
        eprintln!("plumb: {error}");
        std::process::exit(1);
    }
    let command = match Cli::try_parse() {
        Ok(cli) => cli.command,
        Err(error) => {
            let code = error.exit_code();
            let _ = error.print();
            std::process::exit(code);
        }
    };
    if let Command::Runner { session, arguments } = &command {
        std::process::exit(execution::capture::run(session, arguments));
    }
    consumption::run(command);
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Self::Instance { .. } => "instance",
            Self::Brand { .. } => "brand",
            Self::Runner { .. } => "runner",
            Self::Windtun { .. } => "windtun",
            Self::Lock { .. } => "lock",
            Self::Lane { .. } => "lane",
            Self::Doctor { .. } => "doctor",
            Self::Land { .. } => "land",
            Self::Guard { .. } => "guard",
            Self::Lift { .. } => "lift",
            Self::Follow { .. } => "follow",
            Self::Radius { .. } => "radius",
            Self::Policy { .. } => "policy",
            Self::Skill { .. } => "skill",
            Self::Rule { .. } => "rule",
            Self::Changelog { .. } => "changelog",
            Self::Configuration { .. } => "configuration",
            Self::Layout { .. } => "layout",
            Self::Metadata { .. } => "metadata",
            Self::Cookbook { .. } => "cookbook",
            Self::Affirm { .. } => "affirm",
            Self::Release { .. } => "release",
            Self::Ship { .. } => "ship",
            Self::Depot { .. } => "depot",
            Self::Cache { .. } => "cache",
            Self::Specs { .. } => "specs",
        }
    }
}
