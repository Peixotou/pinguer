//! The compiler driver (ADR-0037): it runs the stages of the compiler in
//! order, and hands later stages only what the earlier ones accepted.

mod artifact;
mod frontend;
mod target;

pub use artifact::{OutputError, check_output, executable_name};
pub use frontend::{Frontend, Program, frontend};
pub use target::{Arch, ByteOrder, ExecutableFormat, Os, Target};
