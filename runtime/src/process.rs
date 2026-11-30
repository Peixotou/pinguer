//! The state of a running program, its output, and its termination
//! (ADR-0036).

use std::fmt;
use std::io::{self, Write};
use std::sync::{Mutex, PoisonError};

use crate::output::Buffer;
use crate::report::{self, Location, Trap};

/// The buffer of standard output. A v0.1 program has one thread; the lock
/// only makes the buffer a static that may be shared.
static OUTPUT: Mutex<Buffer> = Mutex::new(Buffer::new());

/// Runs `action` on the buffer and standard output, and releases both
/// before returning.
fn with_output<T>(action: impl FnOnce(&mut Buffer, &mut io::StdoutLock<'static>) -> T) -> T {
    let mut buffer = OUTPUT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut stdout = io::stdout().lock();
    action(&mut buffer, &mut stdout)
}

/// Writes `bytes` to standard output, through the buffer. A write error
/// ends the program.
pub(crate) fn print(bytes: &[u8]) {
    if let Err(error) = with_output(|buffer, stdout| buffer.write(bytes, stdout)) {
        write_error(&error);
    }
}

/// Flushes standard output at the normal end of the program and returns
/// the exit status, 0. A write error ends the program instead.
pub(crate) fn finish() -> i32 {
    if let Err(error) = with_output(|buffer, stdout| buffer.flush(stdout)) {
        write_error(&error);
    }
    0
}

/// Reports a trap and ends the program with status 101. Standard output
/// is flushed first; if that fails, the trap is still what is reported
/// (ERROR_HANDLING.md §2).
pub(crate) fn trap(trap: Trap, location: Option<Location<'_>>) -> ! {
    let _ = with_output(|buffer, stdout| buffer.flush(stdout));
    let _ = report::write_trap(&mut io::stderr().lock(), trap, location);
    std::process::exit(report::TRAP_STATUS)
}

/// Reports a failed write to standard output and ends the program with
/// status 74 (STANDARD_LIBRARY.md §2).
fn write_error(error: &io::Error) -> ! {
    let _ = report::write_write_error(&mut io::stderr().lock(), error.kind());
    std::process::exit(report::WRITE_ERROR_STATUS)
}

/// Reports a broken precondition of the runtime interface and aborts:
/// the program's state cannot be trusted (ABI.md §5.3).
pub(crate) fn fatal(problem: fmt::Arguments<'_>) -> ! {
    let _ = report::write_fatal(&mut io::stderr().lock(), problem);
    let _ = io::stderr().flush();
    std::process::abort()
}
