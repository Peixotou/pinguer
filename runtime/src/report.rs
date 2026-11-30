//! The reports of traps, write errors and broken interface preconditions,
//! and the exit statuses that go with them (ERROR_HANDLING.md §2,
//! STANDARD_LIBRARY.md §2, ABI.md §5).

use std::fmt;
use std::io::{self, Write};

/// The exit status of a program that trapped.
pub const TRAP_STATUS: i32 = 101;

/// The exit status of a program whose standard output could not be
/// written: `EX_IOERR` of the BSD `sysexits.h` convention.
pub const WRITE_ERROR_STATUS: i32 = 74;

/// A kind of trap, whose discriminant is its code in the runtime
/// interface (ABI.md §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Trap {
    /// An arithmetic result or a negation outside the range of its type,
    /// or the signed minimum divided by −1.
    IntegerOverflow = 1,
    /// An integer division by zero.
    DivisionByZero = 2,
    /// An integer remainder by zero.
    RemainderByZero = 3,
    /// A shift by a negative amount or one not smaller than the width.
    ShiftOutOfRange = 4,
    /// A conversion of a value that the target type cannot represent.
    ConversionOutOfRange = 5,
}

impl Trap {
    /// Every kind of trap, in the order of their codes.
    pub const ALL: [Trap; 5] = [
        Trap::IntegerOverflow,
        Trap::DivisionByZero,
        Trap::RemainderByZero,
        Trap::ShiftOutOfRange,
        Trap::ConversionOutOfRange,
    ];

    /// The kind whose code is `code`, if there is one.
    #[must_use]
    pub fn from_code(code: u32) -> Option<Trap> {
        Trap::ALL.into_iter().find(|trap| trap.code() == code)
    }

    /// The code of the kind in the runtime interface.
    #[must_use]
    pub fn code(self) -> u32 {
        self as u32
    }

    /// The name of the kind in the report.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Trap::IntegerOverflow => "integer overflow",
            Trap::DivisionByZero => "division by zero",
            Trap::RemainderByZero => "remainder by zero",
            Trap::ShiftOutOfRange => "shift amount out of range",
            Trap::ConversionOutOfRange => "conversion out of range",
        }
    }
}

/// The location of a trapping operation in the source.
#[derive(Clone, Copy, Debug)]
pub struct Location<'a> {
    /// The file, as the compiler named it.
    pub file: &'a [u8],
    /// The line, counted from 1.
    pub line: u32,
    /// The column, counted from 1.
    pub column: u32,
}

/// Writes the report of a trap: `trap: <kind>`, followed by
/// ` at <file>:<line>:<column>` when the location is known, and a line
/// feed.
///
/// # Errors
///
/// Returns the error of a write to `sink`.
pub fn write_trap(
    sink: &mut impl Write,
    trap: Trap,
    location: Option<Location<'_>>,
) -> io::Result<()> {
    sink.write_all(b"trap: ")?;
    sink.write_all(trap.name().as_bytes())?;
    if let Some(location) = location {
        sink.write_all(b" at ")?;
        sink.write_all(location.file)?;
        write!(sink, ":{}:{}", location.line, location.column)?;
    }
    sink.write_all(b"\n")
}

/// Writes the report of a failed write to standard output, naming the
/// error in English.
///
/// # Errors
///
/// Returns the error of a write to `sink`.
pub fn write_write_error(sink: &mut impl Write, error: io::ErrorKind) -> io::Result<()> {
    writeln!(sink, "error: writing to standard output failed: {error}")
}

/// Writes the report of a broken precondition of the runtime interface,
/// which only a compiler bug can cause.
///
/// # Errors
///
/// Returns the error of a write to `sink`.
pub fn write_fatal(sink: &mut impl Write, problem: fmt::Arguments<'_>) -> io::Result<()> {
    writeln!(
        sink,
        "fatal runtime error: {problem} (this is a bug in the Pinguer compiler)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(write: impl FnOnce(&mut Vec<u8>) -> io::Result<()>) -> String {
        let mut sink = Vec::new();
        assert!(write(&mut sink).is_ok());
        String::from_utf8(sink).unwrap_or_default()
    }

    #[test]
    fn each_kind_has_a_code_and_a_name() {
        let names: Vec<(u32, &str)> = Trap::ALL.iter().map(|t| (t.code(), t.name())).collect();
        assert_eq!(
            names,
            [
                (1, "integer overflow"),
                (2, "division by zero"),
                (3, "remainder by zero"),
                (4, "shift amount out of range"),
                (5, "conversion out of range"),
            ]
        );
        for trap in Trap::ALL {
            assert_eq!(Trap::from_code(trap.code()), Some(trap));
        }
        for code in [0, 6, u32::MAX] {
            assert_eq!(Trap::from_code(code), None);
        }
    }

    #[test]
    fn a_trap_is_reported_with_its_location_when_known() {
        let text = report(|sink| write_trap(sink, Trap::IntegerOverflow, None));
        assert_eq!(text, "trap: integer overflow\n");
        let location = Location {
            file: "src/m\u{e9}dia.pgr".as_bytes(),
            line: 3,
            column: 9,
        };
        let text = report(|sink| write_trap(sink, Trap::DivisionByZero, Some(location)));
        assert_eq!(text, "trap: division by zero at src/m\u{e9}dia.pgr:3:9\n");
    }

    #[test]
    fn write_errors_are_named_in_english() {
        let text = report(|sink| write_write_error(sink, io::ErrorKind::BrokenPipe));
        assert_eq!(
            text,
            "error: writing to standard output failed: broken pipe\n"
        );
    }

    #[test]
    fn broken_preconditions_are_reported_as_compiler_bugs() {
        let value = 0x11_0000;
        let text =
            report(|sink| write_fatal(sink, format_args!("invalid `char` value {value:#x}")));
        assert_eq!(
            text,
            "fatal runtime error: invalid `char` value 0x110000 (this is a bug in the Pinguer compiler)\n"
        );
    }

    #[test]
    fn the_statuses_are_those_specified() {
        assert_eq!(TRAP_STATUS, 101);
        assert_eq!(WRITE_ERROR_STATUS, 74);
    }
}
