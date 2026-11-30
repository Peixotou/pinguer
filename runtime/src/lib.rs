//! The runtime support library of Pinguer programs (ADR-0036).
//!
//! Generated code calls the functions of the C interface specified in
//! `specifications/ABI.md` §5. They are built on the safe modules of this
//! crate, which produce the textual representation of values
//! (STANDARD_LIBRARY.md §2).

#[cfg(not(target_pointer_width = "64"))]
compile_error!("every v0.1 target is 64-bit (ABI.md §5.1)");

pub mod abi;
pub mod format;
pub mod output;
mod process;
pub mod report;
