//! The compiler driver (ADR-0037): it runs the stages of the compiler in
//! order, and hands later stages only what the earlier ones accepted.

mod artifact;
mod build;
mod frontend;
mod target;
mod toolchain;

pub use artifact::{OutputError, check_output, executable_name};
pub use build::{
    Optimization, TempDir, build, build_with_optimization, clang_args,
    clang_args_with_optimization, find_runtime,
};
pub use frontend::{Frontend, Program, frontend};
pub use target::{Arch, ByteOrder, ExecutableFormat, Os, Target};
pub use toolchain::{
    Candidate, Clang, MIN_APPLE_VERSION, MIN_VERSION, Origin, Search, Version, find_clang,
    find_clang_with,
};
