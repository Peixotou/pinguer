//! Semantic analysis for Pinguer.
//!
//! The analysis checks the rules of the v0.1 language that the grammar does
//! not express and records what it learns in side tables keyed by the node
//! IDs of the syntax tree (ADR-0031 in `docs/adr/`).

mod ty;

pub use ty::Type;
