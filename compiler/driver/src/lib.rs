//! The compiler driver (ADR-0037): it runs the stages of the compiler in
//! order, and hands later stages only what the earlier ones accepted.

mod frontend;

pub use frontend::{Frontend, Program, frontend};
