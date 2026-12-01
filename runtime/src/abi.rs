//! The C interface of the runtime (ABI.md §5), called by generated code.
//!
//! This is the only module allowed unsafe code (ADR-0036): exporting an
//! unmangled symbol is unsafe, and so is reading the bytes of a `string`,
//! which arrive as a pointer and a length. Every function is
//! `extern "C"`, which does not unwind, and checks the preconditions it
//! can check before relying on them.
#![allow(unsafe_code)]

use crate::format;
use crate::process;
use crate::report::{Location, Trap};

/// Prepares the runtime; called once by the C `main` before the Pinguer
/// `main`. On Unix-like systems it ignores `SIGPIPE`, so that writing to a
/// closed pipe is a write error rather than a termination by a signal
/// (STANDARD_LIBRARY.md §2).
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_start() {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    ignore_sigpipe();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn ignore_sigpipe() {
    use std::ffi::c_int;
    /// `SIGPIPE` on Linux and macOS.
    const SIGPIPE: c_int = 13;
    /// `SIG_IGN`, a handler value rather than a function.
    const SIG_IGN: usize = 1;
    unsafe extern "C" {
        /// The C library's `signal`, with its handler argument and result,
        /// pointers, passed as integers of the same size.
        fn signal(signum: c_int, handler: usize) -> usize;
    }
    // SAFETY: `signal` has no precondition for a valid signal number and
    // `SIG_IGN`, and the program has a single thread.
    unsafe {
        signal(SIGPIPE, SIG_IGN);
    }
}

/// Flushes standard output after the Pinguer `main` returns, and returns
/// the exit status of the program, 0, for the C `main` to return.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_finish() -> i32 {
    process::finish()
}

/// Writes a `bool`, passed as 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_print_bool(value: u8) {
    match value {
        0 => process::print(format::boolean(false)),
        1 => process::print(format::boolean(true)),
        _ => process::fatal(format_args!("invalid `bool` value {value}")),
    }
}

/// Writes a value of a signed integer type, sign-extended to 64 bits.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_print_i64(value: i64) {
    process::print(format::signed(value).as_bytes());
}

/// Writes a value of an unsigned integer type, zero-extended to 64 bits.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_print_u64(value: u64) {
    process::print(format::unsigned(value).as_bytes());
}

/// Writes an `f32`.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_print_f32(value: f32) {
    process::print(format::float32(value).as_bytes());
}

/// Writes an `f64`.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_print_f64(value: f64) {
    process::print(format::float64(value).as_bytes());
}

/// Writes a `char`, passed as its scalar value.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_print_char(value: u32) {
    match format::character(value) {
        Some(text) => process::print(text.as_bytes()),
        None => process::fatal(format_args!("invalid `char` value {value:#x}")),
    }
}

/// Writes the bytes of a `string`.
///
/// # Safety
///
/// When `len` is not 0, either `data` is null or `len` is above
/// 2^63 − 1, which are reported as broken preconditions, or `data` must
/// point to `len` bytes that can be read until the function returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pinguer_rt_print_str(data: *const u8, len: u64) {
    // SAFETY: the caller's guarantee is the one `bytes` requires.
    match unsafe { bytes(data, len) } {
        Ok(bytes) => process::print(bytes),
        Err(problem) => process::fatal(format_args!("`string` of {len} bytes {problem}")),
    }
}

/// Writes a line feed.
#[unsafe(no_mangle)]
pub extern "C" fn pinguer_rt_print_newline() {
    process::print(b"\n");
}

/// Reports a trap of kind `kind` (ABI.md §5.2) and ends the program with
/// status 101. `file`, `file_len`, `line` and `column` give the location of
/// the trapping operation; `file_len` 0 means that it is not known.
///
/// # Safety
///
/// When `file_len` is not 0, either `file` is null or `file_len` is above
/// 2^63 − 1, which are reported as broken preconditions, or `file` must
/// point to `file_len` bytes that can be read until the function ends the
/// program.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pinguer_rt_trap(
    kind: u32,
    file: *const u8,
    file_len: u64,
    line: u32,
    column: u32,
) -> ! {
    let Some(trap) = Trap::from_code(kind) else {
        process::fatal(format_args!("unknown trap kind {kind}"));
    };
    if file_len == 0 {
        process::trap(trap, None);
    }
    // SAFETY: the caller's guarantee is the one `bytes` requires.
    match unsafe { bytes(file, file_len) } {
        Ok(file) => process::trap(trap, Some(Location { file, line, column })),
        Err(problem) => process::fatal(format_args!("trap location of {file_len} bytes {problem}")),
    }
}

/// Why bytes passed as a pointer and a length cannot be read.
#[derive(Debug, PartialEq, Eq)]
enum Unreadable {
    /// The pointer is null although the length is not 0.
    Null,
    /// The length is larger than any object, more than `isize::MAX`.
    TooLong,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Unreadable::Null => "at a null address",
            Unreadable::TooLong => "is longer than any object",
        })
    }
}

/// The `len` bytes at `data`, none when `len` is 0, or why they cannot be
/// read: `data` is null although `len` is not 0, or `len` is larger than a
/// slice can be.
///
/// # Safety
///
/// When `len` is not 0, `data` is not null and `len` is at most 2^63 − 1,
/// `data` must point to `len` bytes that can be read for `'a`.
unsafe fn bytes<'a>(data: *const u8, len: u64) -> Result<&'a [u8], Unreadable> {
    if len == 0 {
        return Ok(&[]);
    }
    let Some(len) = usize::try_from(len)
        .ok()
        .filter(|&len| isize::try_from(len).is_ok())
    else {
        return Err(Unreadable::TooLong);
    };
    if data.is_null() {
        return Err(Unreadable::Null);
    }
    // SAFETY: `data` is not null, and by the caller's guarantee points to
    // `len` readable bytes that live for `'a`; a `u8` has no alignment
    // requirement and every value is valid; `len` is at most `isize::MAX`.
    Ok(unsafe { std::slice::from_raw_parts(data, len) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_strings_are_not_read() {
        // SAFETY: a length of 0 needs no readable bytes.
        let empty = unsafe { bytes(std::ptr::null(), 0) };
        assert_eq!(empty, Ok(&[][..]));
        // SAFETY: as above; the dangling address is not read.
        let empty = unsafe { bytes(std::ptr::NonNull::dangling().as_ptr(), 0) };
        assert_eq!(empty, Ok(&[][..]));
    }

    #[test]
    fn strings_are_read_up_to_their_length() {
        let text = b"a\0b\xF0\x9F\x90\xA7c";
        // SAFETY: `text` has these many readable bytes.
        let read = unsafe { bytes(text.as_ptr(), 5) };
        assert_eq!(read, Ok(&text[..5]));
        // SAFETY: as above, all of them.
        let read = unsafe { bytes(text.as_ptr(), text.len() as u64) };
        assert_eq!(read, Ok(&text[..]));
    }

    #[test]
    fn a_null_address_or_an_impossible_length_is_rejected() {
        // SAFETY: a null address is rejected before being read.
        assert_eq!(unsafe { bytes(std::ptr::null(), 1) }, Err(Unreadable::Null));
        let text = b"x";
        // SAFETY: a length beyond `isize::MAX` is rejected before reading.
        let read = unsafe { bytes(text.as_ptr(), u64::MAX) };
        assert_eq!(read, Err(Unreadable::TooLong));
        assert_eq!(Unreadable::TooLong.to_string(), "is longer than any object");
    }

    #[test]
    fn the_types_of_the_interface_have_their_c_sizes() {
        use std::mem::{align_of, size_of};
        assert_eq!((size_of::<u8>(), align_of::<u8>()), (1, 1));
        assert_eq!((size_of::<u32>(), align_of::<u32>()), (4, 4));
        assert_eq!((size_of::<i64>(), align_of::<i64>()), (8, 8));
        assert_eq!((size_of::<u64>(), align_of::<u64>()), (8, 8));
        assert_eq!((size_of::<f32>(), align_of::<f32>()), (4, 4));
        assert_eq!((size_of::<f64>(), align_of::<f64>()), (8, 8));
        assert_eq!(size_of::<*const u8>(), 8);
    }
}
