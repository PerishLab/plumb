use super::model::Rule;

pub mod config;
pub mod dispatch;
pub mod document;
mod domain;
pub mod env;
pub mod release;
pub mod structure;
pub mod web;

pub use domain::{deps, vocabulary};

macro_rules! rules {
    ($($name:ident => $id:literal),* $(,)?) => {
        $(
            pub static $name: $crate::catalog::model::Mechanism =
                $crate::catalog::model::Mechanism($id);
        )*

        pub fn mechanisms() -> Vec<&'static str> {
            vec![$($id),*]
        }
    };
}

pub(crate) use rules;

pub fn all() -> Vec<&'static Rule> {
    super::held().rules.iter().collect()
}

pub fn held(id: &str) -> &'static Rule {
    super::seek(&super::held().rules, id)
        .unwrap_or_else(|| panic!("the catalogue holds no rule {id}"))
}

pub(super) fn mechanisms() -> Vec<&'static str> {
    [
        config::mechanisms(),
        dispatch::mechanisms(),
        document::mechanisms(),
        env::mechanisms(),
        structure::mechanisms(),
        deps::mechanisms(),
        web::mechanisms(),
        release::mechanisms(),
        vocabulary::mechanisms(),
    ]
    .into_iter()
    .flatten()
    .collect()
}
