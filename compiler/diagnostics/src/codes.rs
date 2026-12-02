//! The registry of stable diagnostic codes.
//!
//! Codes have the form `P` followed by four digits. The leading digit
//! identifies the compiler stage that reports the diagnostic:
//!
//! | Range         | Stage                                   |
//! |---------------|-----------------------------------------|
//! | `P0001–P0999` | Driver, command line and file loading   |
//! | `P1001–P1999` | Lexical analysis                        |
//! | `P2001–P2999` | Syntax analysis (parsing)               |
//! | `P3001–P3999` | Name resolution and modules             |
//! | `P4001–P4999` | Type checking                           |
//! | `P5001–P5999` | Memory and ownership analysis           |
//! | `P6001–P6999` | Code generation and linking             |
//! | `P9001–P9999` | Internal compiler errors                |
//!
//! A code, once released, is never reused for a different problem. Every code
//! must be listed in [`REGISTRY`]; the tests in this module enforce that codes
//! are unique and fall within a documented range.

use std::fmt;

/// A stable diagnostic identifier such as `P1001`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Code(u16);

impl Code {
    /// Creates a code from its numeric part.
    ///
    /// # Panics
    ///
    /// Panics (at compile time when used in a constant) if `number` is `0` or
    /// has more than four digits.
    #[must_use]
    pub const fn new(number: u16) -> Self {
        assert!(
            number >= 1 && number <= 9999,
            "diagnostic codes are P0001-P9999"
        );
        Self(number)
    }

    /// Returns the numeric part of the code.
    #[must_use]
    pub const fn number(self) -> u16 {
        self.0
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P{:04}", self.0)
    }
}

/// Documentation for a registered code.
#[derive(Clone, Copy, Debug)]
pub struct CodeInfo {
    /// The code.
    pub code: Code,
    /// A one-line description of the problem the code identifies.
    pub summary: &'static str,
}

macro_rules! define_codes {
    ($($(#[doc = $doc:literal])* $name:ident = $number:literal, $summary:literal;)*) => {
        $(
            $(#[doc = $doc])*
            pub const $name: Code = Code::new($number);
        )*

        /// Every registered diagnostic code, in ascending order.
        pub const REGISTRY: &[CodeInfo] = &[
            $(CodeInfo { code: $name, summary: $summary },)*
        ];
    };
}

define_codes! {
    /// A source file could not be read from disk.
    CANNOT_READ_FILE = 1, "source file could not be read";
    /// A source file is not valid UTF-8.
    INVALID_UTF8 = 2, "source file is not valid UTF-8";
    /// A source file exceeds the maximum supported size.
    FILE_TOO_LARGE = 3, "source file exceeds the maximum supported size";
    /// The diagnostic limit was reached; further diagnostics were counted
    /// but not reported.
    DIAGNOSTICS_SUPPRESSED = 4, "further diagnostics suppressed after reaching the limit";

    /// A character that cannot start any token.
    UNKNOWN_CHARACTER = 1001, "character not valid in this position";
    /// A string literal without a closing quote on the same line.
    UNTERMINATED_STRING = 1002, "unterminated string literal";
    /// A block comment without a matching `*/`.
    UNTERMINATED_BLOCK_COMMENT = 1003, "unterminated block comment";
    /// A character literal without a closing quote.
    UNTERMINATED_CHAR = 1004, "unterminated character literal";
    /// An escape sequence that is not defined by the language.
    INVALID_ESCAPE = 1005, "invalid escape sequence";
    /// A numeric literal with malformed digits, separators or exponent.
    INVALID_NUMBER = 1006, "malformed numeric literal";
    /// A decimal literal with a redundant leading zero.
    LEADING_ZERO = 1007, "decimal literal with a leading zero";
    /// A character literal that does not contain exactly one character.
    INVALID_CHAR_LITERAL = 1008, "character literal must contain exactly one character";
    /// A Unicode bidirectional formatting character in source text.
    BIDI_CONTROL_CHARACTER = 1009, "bidirectional formatting character in source";
    /// A carriage return that is not followed by a line feed.
    LONE_CARRIAGE_RETURN = 1010, "carriage return not followed by a line feed";
    /// An identifier containing non-ASCII characters.
    NON_ASCII_IDENTIFIER = 1011, "non-ASCII identifiers are not supported";
    /// A control character other than tab and line breaks, or U+2028 or
    /// U+2029, written directly in source text.
    FORBIDDEN_CONTROL_CHARACTER = 1012, "control character or Unicode line separator in source";

    /// A token that cannot start a top-level item.
    EXPECTED_ITEM = 2001, "expected `import`, `func` or `const`";
    /// A token other than an identifier where a name is required.
    EXPECTED_IDENTIFIER = 2002, "expected identifier";
    /// Two items or statements on one line without `;` between them.
    MISSING_SEPARATOR = 2003, "expected a line break or `;`";
    /// A token that cannot start an expression where one is required.
    EXPECTED_EXPRESSION = 2004, "expected expression";
    /// A specific token, such as `=` or `)`, is missing.
    EXPECTED_TOKEN = 2005, "expected a different token";
    /// A `let`, `var` or `const` declaration without `=` and a value.
    MISSING_INITIALIZER = 2006, "declaration without an initializer";
    /// A token that cannot start a type where one is required.
    EXPECTED_TYPE = 2007, "expected type";
    /// An opening delimiter whose closing delimiter is missing.
    UNCLOSED_DELIMITER = 2008, "unclosed delimiter";
    /// A comparison operator applied to the result of another, such as
    /// `a < b < c`.
    CHAINED_COMPARISON = 2009, "comparison operators cannot be chained";
    /// Syntax of a planned feature, such as `**` or `[`, which v0.1 does
    /// not support.
    UNSUPPORTED_SYNTAX = 2010, "syntax not supported in this version";
    /// A function parameter without `: Type`.
    MISSING_PARAMETER_TYPE = 2011, "parameter without a type";
    /// A prefix, binary or `as` expression used as a statement.
    EXPRESSION_STATEMENT = 2012, "expression cannot be used as a statement";
    /// An assignment whose target is not a variable name.
    INVALID_ASSIGNMENT_TARGET = 2013, "invalid assignment target";
    /// A `{` on the line after the construct it belongs to.
    BRACE_ON_NEXT_LINE = 2014, "`{` on the next line";
    /// An `else` on the line after the `}` of its `if`.
    ELSE_ON_NEXT_LINE = 2015, "`else` on the next line";
    /// A closing delimiter without a matching opening one.
    UNEXPECTED_CLOSING_DELIMITER = 2016, "closing delimiter without an opening one";
    /// A keyword reserved for a later version, such as `for` or `struct`.
    RESERVED_KEYWORD = 2017, "keyword reserved for a future version";
    /// A declaration where it is not allowed, such as `func` inside a block
    /// or `let` at the top level.
    MISPLACED_DECLARATION = 2018, "declaration not allowed here";
    /// Constructs nested deeper than the parser's limit.
    NESTING_TOO_DEEP = 2019, "nesting exceeds the parser's limit";
    /// A file with more syntax tree nodes than node IDs exist.
    TOO_MANY_NODES = 2020, "file has more syntax tree nodes than can be numbered";

    /// A name declared twice in the same scope.
    DUPLICATE_DECLARATION = 3001, "name declared more than once in the same scope";
    /// An import of a module that the standard library does not have.
    UNKNOWN_MODULE = 3002, "unknown module";
    /// A type name that denotes no type.
    UNKNOWN_TYPE = 3003, "unknown type";
    /// A name that no visible declaration declares.
    UNDEFINED_NAME = 3004, "undefined name";
    /// A member that the module does not have.
    UNKNOWN_MEMBER = 3005, "unknown module member";
    /// `.` applied to something other than a module name.
    NOT_A_MODULE = 3006, "member access on something that is not a module";
    /// A module name used as a value.
    MODULE_AS_VALUE = 3007, "module used as a value";
    /// A function name used as a value instead of being called.
    FUNCTION_AS_VALUE = 3008, "function used as a value";
    /// A program without a function named `main`.
    MISSING_MAIN = 3009, "program without a `main` function";

    /// An expression whose type is not the one its context requires.
    TYPE_MISMATCH = 4001, "mismatched types";
    /// An integer literal outside the range of its type.
    LITERAL_OUT_OF_RANGE = 4002, "integer literal out of range";
    /// An integer literal where a floating-point type is expected, or the
    /// reverse.
    LITERAL_KIND_MISMATCH = 4003, "literal of the wrong kind for its type";
    /// A floating-point literal that rounds to infinity in its type.
    FLOAT_LITERAL_OUT_OF_RANGE = 4004, "floating-point literal out of range";
    /// A binary operator applied to operands of a type it is not defined for.
    INVALID_OPERANDS = 4005, "operator not defined for its operand type";
    /// A prefix operator applied to an operand of a type it is not defined
    /// for, such as `-` on an unsigned integer.
    INVALID_OPERAND = 4006, "prefix operator not defined for its operand type";
    /// An `as` conversion between types it does not convert.
    INVALID_CONVERSION = 4007, "conversion not allowed";
    /// A call of something that is not a function.
    NOT_CALLABLE = 4008, "only functions can be called";
    /// A call with more or fewer arguments than the function has parameters.
    WRONG_ARGUMENT_COUNT = 4009, "wrong number of arguments";
    /// An argument of `io.print` or `io.println` of a type that cannot be
    /// printed.
    NOT_PRINTABLE = 4010, "value cannot be printed";
    /// An expression statement that is not a call, such as a name alone.
    NOT_A_CALL = 4011, "expression statement that is not a call";
    /// An assignment to something other than a `var` binding.
    ASSIGNMENT_TO_IMMUTABLE = 4012, "assignment to an immutable binding";
    /// `return` without a value in a function whose return type is not `()`.
    MISSING_RETURN_VALUE = 4013, "`return` without a value";
    /// `break` outside of a loop.
    BREAK_OUTSIDE_LOOP = 4014, "`break` outside of a loop";
    /// `continue` outside of a loop.
    CONTINUE_OUTSIDE_LOOP = 4015, "`continue` outside of a loop";
    /// A function with a return type whose body can complete without a
    /// `return`.
    MISSING_RETURN = 4016, "function can end without returning a value";
    /// A `main` function with parameters or a return type other than `()`.
    INVALID_MAIN_SIGNATURE = 4017, "`main` with parameters or a return value";
    /// A constant whose value depends on itself, directly or through other
    /// constants.
    CONSTANT_CYCLE = 4018, "constant defined in terms of itself";
    /// A call, or a reference to a binding that is not a constant, in the
    /// initializer of a constant.
    NOT_CONSTANT = 4019, "constant initializer that is not a constant expression";
    /// An integer operation of constant operands whose result is outside
    /// the range of its type.
    ARITHMETIC_OVERFLOW = 4020, "integer overflow at compile time";
    /// An integer division or remainder of constant operands by zero.
    DIVISION_BY_ZERO = 4021, "integer division by zero at compile time";
    /// A shift of constant operands by an amount that is negative or not
    /// smaller than the width of the type.
    SHIFT_OUT_OF_RANGE = 4022, "shift amount out of range at compile time";
    /// An `as` conversion of a constant value that the target type cannot
    /// represent, such as `256 as u8` or a NaN converted to an integer.
    CONVERSION_OUT_OF_RANGE = 4023, "conversion of a value out of the target type's range";

    /// The compiler runs on a platform that is not one of its targets.
    UNSUPPORTED_HOST = 6001, "the compiler's platform is not a supported target";
    /// The search for `clang` found no usable one.
    NO_CLANG = 6002, "no usable `clang` was found";
    /// The `clang` named on the command line or by `PINGUER_CLANG` could
    /// not be started, or the `clang` that was chosen could not be started
    /// to build the program.
    CLANG_NOT_STARTED = 6003, "`clang` could not be started";
    /// The `clang` named on the command line or by `PINGUER_CLANG` has an
    /// unsupported or unrecognized version.
    CLANG_UNSUPPORTED = 6004, "unsupported `clang` version";
    /// `clang` or the linker it runs reported an error.
    CLANG_FAILED = 6005, "`clang` failed to compile or link the program";
    /// The runtime library is not where the compiler looks for it.
    RUNTIME_NOT_FOUND = 6006, "runtime library not found";
    /// A file or directory of the build could not be created or written.
    BUILD_FILE_ERROR = 6007, "a file of the build could not be written";
    /// The executable cannot be written where the command line says, such
    /// as over the source file or a directory.
    INVALID_OUTPUT = 6008, "invalid output path";
    /// `pinguer run` built the program but could not start it.
    PROGRAM_NOT_STARTED = 6009, "the built program could not be started";
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn codes_are_unique_and_sorted() {
        let mut seen = HashSet::new();
        for pair in REGISTRY.windows(2) {
            assert!(
                pair[0].code < pair[1].code,
                "{} is not below {}",
                pair[0].code,
                pair[1].code
            );
        }
        for info in REGISTRY {
            assert!(seen.insert(info.code), "duplicate code {}", info.code);
        }
    }

    #[test]
    fn codes_fall_in_documented_ranges() {
        for info in REGISTRY {
            let stage = info.code.number() / 1000;
            assert!(
                matches!(stage, 0..=6 | 9),
                "{} is outside every documented range",
                info.code
            );
            assert_ne!(
                info.code.number() % 1000,
                0,
                "{} uses a reserved x000 slot",
                info.code
            );
            assert!(!info.summary.is_empty());
        }
    }

    #[test]
    fn display_is_zero_padded() {
        assert_eq!(CANNOT_READ_FILE.to_string(), "P0001");
        assert_eq!(UNKNOWN_CHARACTER.to_string(), "P1001");
    }
}
