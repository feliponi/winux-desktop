//! Turns what the user writes into something to do. Only fixed rules, no model, and nothing is carried out here.

mod understand;
pub mod weather;

pub use understand::understand;
use weather::When;

/// The language of a request, for the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Portuguese,
}

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    Weather {
        when: When,
        /// As written; without it, the one in the settings is meant.
        city: Option<String>,
        language: Language,
    },
}
