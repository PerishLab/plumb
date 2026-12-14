mod archive;
mod authority;
mod cache;
mod fold;
mod seal;
mod session;
#[cfg(test)]
mod tests;
mod world;
#[cfg(feature = "depot")]
mod writer;

use sha2::Digest as _;

pub use archive::{Bundle, admit, empty, pack, portable, unpack};
pub use authority::{Declaration, Manifest, Target, check, declare, namespace, source};
pub use cache::{home, place};
pub use fold::{Baseline, Generation, Layers, Next, Slot, Snapshot};
pub use seal::{Claim, Folded, History, Member, Seal};
pub use session::{Bound, Fetch, Material, Query, Session, Sources, World};

#[cfg(feature = "depot")]
pub use session::pull;
#[cfg(feature = "depot")]
pub use writer::{Binding, Patch, Receipt, Request, Writer};

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", sha2::Sha256::digest(bytes))
}
