#![forbid(unsafe_code)]
// v0.1.2 — ANSSI hardening: unwrap/expect/panic/indexing are DENY at
// workspace level. Only tests are allowed them (cfg_attr below);
// any remaining production exceptions are localized #[allow]s,
// justified inline throughout the code.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap
    )
)]
// Accepted remaining debt (outside the 0.1.2 scope): the arithmetic
// silent arithmetic of the historical core — see (archived internal migration notes).
#![allow(clippy::arithmetic_side_effects)]
// historical structure: `mod tests` in the middle of validate.rs, items after
#![allow(clippy::items_after_test_module)]
//! Tessagraph core — a text-first application lifecycle management engine.
//!
//! Design rules:
//! * the repository is the database (one Markdown file per artifact);
//! * git or jj is the history, the branching model and the audit trail;
//! * Rust owns the model and the invariants, Typst owns the page layout.

pub mod acronym;
pub mod baseline;
pub mod config;
pub mod conform;
pub mod digest;
pub mod doclib;
pub mod docspec;
pub mod graph;
pub mod history;
pub mod matrix;
pub mod md;
pub mod model;
pub mod redline;
pub mod render;
pub mod store;
pub mod tables;
pub mod text;
pub mod validate;
pub mod vcs;
pub mod xlsx;
pub mod yaml;

pub use config::{Config, DocDef, LinkRule};
pub use matrix::{CellState, Matrix};
pub use model::{Kind, Link, Status, WorkItem};
pub use store::Project;
pub use validate::{Coverage, Finding, Severity};

impl Project {
    /// Convenience: run all rules and return errors/warnings counts.
    pub fn check_counts(&self) -> (usize, usize) {
        validate::counts(&validate::check(self))
    }
}
pub mod doctypes;
pub mod present;
pub mod schema;
pub mod seal;
pub mod suspect;

#[cfg(test)]
mod redline_vcs_tests;
