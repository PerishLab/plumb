mod consign;
mod course;
mod line;
mod mark;
mod owed;
mod rejoin;
pub(in crate::command) mod value;
mod wharf;
mod worktree;

use clap::Args;

pub use consign::Consign;
pub(super) use consign::prove;
pub(super) use line::{close, open, owed};
pub(super) use mark::retract;
pub(super) use owed::settle::{Settle, settle};
pub(super) use rejoin::rejoin;
pub(super) use wharf::stamp;
pub(super) use wharf::status::status;
pub(in crate::command) use wharf::vault;
pub(in crate::command) use worktree::root;

#[derive(Args)]
#[group(skip)]
pub struct Dispatch {
    #[arg(long)]
    marker: String,
    #[arg(
        long,
        value_name = "GIT_BLOB",
        help = "Use the exact organization-approved successor record"
    )]
    successor: Option<String>,
    #[arg(long, default_value = "")]
    repo: String,
    #[arg(long)]
    watch: bool,
    #[arg(long = "dry-run")]
    dry: bool,
}

pub fn dispatch(options: Dispatch) -> Result<String, String> {
    wharf::dispatch(options)
}

pub fn consign(options: Consign) -> Result<String, String> {
    consign::consign(options)
}
