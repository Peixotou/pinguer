//! The textual representation of printable values (STANDARD_LIBRARY.md §2).
//!
//! Every function returns the bytes to write; none allocates.

use std::fmt::{self, Write as _};

/// Text of at most [`Text::CAPACITY`] bytes, built without allocating.
#[derive(Clone, Copy)]
pub struct Text {
    bytes: [u8; Text::CAPACITY],
    len: usize,
}

impl Text {
    /// The largest text: more than the longest representation of any
    /// printable number.
    pub const CAPACITY: usize = 64;

    fn new() -> Self {
        Self {
            bytes: [0; Self::CAPACITY],
            len: 0,
        }
    }

    /// Appends `bytes`, which must fit.
    fn push(&mut self, bytes: &[u8]) {
        let end = self.len + bytes.len();
        if let Some(room) = self.bytes.get_mut(self.len..end) {
            room.copy_from_slice(bytes);
            self.len = end;
        }
    }

    /// Returns the text.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or_default()
    }
}

impl fmt::Write for Text {
    /// Appends `text`, or fails without appending it if it does not fit.
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > Self::CAPACITY - self.len {
            return Err(fmt::Error);
        }
        self.push(text.as_bytes());
        Ok(())
    }
}

/// `true` or `false`.
#[must_use]
pub fn boolean(value: bool) -> &'static [u8] {
    if value { b"true" } else { b"false" }
}

/// The UTF-8 encoding of the `char` whose scalar value is `value`, or
/// `None` if `value` is not a Unicode scalar value, which the runtime
/// interface does not allow (ABI.md §5.3).
#[must_use]
pub fn character(value: u32) -> Option<Text> {
    let character = char::from_u32(value)?;
    let mut utf8 = [0; 4];
    let mut text = Text::new();
    text.push(character.encode_utf8(&mut utf8).as_bytes());
    Some(text)
}

/// A value of an unsigned integer type, in decimal.
#[must_use]
pub fn unsigned(value: u64) -> Text {
    let mut text = Text::new();
    digits(&mut text, value);
    text
}

/// A value of a signed integer type, in decimal, with a leading `-` when
/// it is negative.
#[must_use]
pub fn signed(value: i64) -> Text {
    let mut text = Text::new();
    if value < 0 {
        text.push(b"-");
    }
    digits(&mut text, value.unsigned_abs());
    text
}

/// An `f64`: see [`float32`].
#[must_use]
pub fn float64(value: f64) -> Text {
    let special = special(
        value.is_nan(),
        value.is_infinite(),
        value.is_sign_negative(),
    );
    special.unwrap_or_else(|| finite(value))
}

/// An `f32`: the shortest decimal digits that convert back to the same
/// `f32`, with a leading `-` for negative values, negative zero included,
/// and `inf`, `-inf` and `NaN` for the special values. When the decimal
/// exponent *e* of the first significant digit is from −4 to 15, the value
/// is written in positional notation, always with a `.`; otherwise as the
/// digits with a `.` after the first one when there are several, `e` and
/// the exponent: `1.0`, `0.0001`, `1e-5`, `1e16`, `-2.5e300`.
#[must_use]
pub fn float32(value: f32) -> Text {
    let special = special(
        value.is_nan(),
        value.is_infinite(),
        value.is_sign_negative(),
    );
    special.unwrap_or_else(|| finite(value))
}

/// The text of a NaN or an infinity, whatever the sign of a NaN.
fn special(nan: bool, infinite: bool, negative: bool) -> Option<Text> {
    let word: &[u8] = match (nan, infinite, negative) {
        (true, ..) => b"NaN",
        (false, true, false) => b"inf",
        (false, true, true) => b"-inf",
        (false, false, _) => return None,
    };
    let mut text = Text::new();
    text.push(word);
    Some(text)
}

/// A finite value. Rust's `{:e}` and `{}` write the shortest digits that
/// convert back to the value in its own type, in scientific and positional
/// notation respectively; they depend neither on the platform nor on the
/// locale. The longest result, 24 bytes, fits a [`Text`].
fn finite<T: fmt::Display + fmt::LowerExp>(value: T) -> Text {
    let mut scientific = Text::new();
    let _ = write!(scientific, "{value:e}");
    let exponent = exponent(scientific.as_bytes());
    if !exponent.is_some_and(|exponent| (-4..=15).contains(&exponent)) {
        return scientific;
    }
    let mut positional = Text::new();
    let _ = write!(positional, "{value}");
    if !positional.as_bytes().contains(&b'.') {
        positional.push(b".0");
    }
    positional
}

/// The exponent of a number in Rust's scientific notation, `1.5e-7`.
fn exponent(scientific: &[u8]) -> Option<i32> {
    let at = scientific.iter().position(|&byte| byte == b'e')?;
    std::str::from_utf8(scientific.get(at + 1..)?)
        .ok()?
        .parse()
        .ok()
}

/// Appends the decimal digits of `value`, without leading zeros.
fn digits(text: &mut Text, mut value: u64) {
    // `u64::MAX` has 20 digits; they are written from the last one, at the
    // end of the array, and appended at once.
    let mut digits = [0u8; 20];
    let mut start = digits.len();
    for digit in digits.iter_mut().rev() {
        *digit = b'0' + (value % 10) as u8;
        start -= 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    text.push(digits.get(start..).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn string(text: Text) -> String {
        String::from_utf8(text.as_bytes().to_vec()).unwrap_or_default()
    }

    #[test]
    fn booleans_are_true_or_false() {
        assert_eq!(boolean(true), b"true");
        assert_eq!(boolean(false), b"false");
    }

    #[test]
    fn characters_are_written_in_utf8() {
        for (value, expected) in [
            (0x61, &b"a"[..]),
            (0x00, b"\0"),
            (0xE9, "\u{e9}".as_bytes()),
            (0x20AC, "\u{20ac}".as_bytes()),
            (0x1F427, "\u{1f427}".as_bytes()),
            (0x10FFFF, "\u{10ffff}".as_bytes()),
        ] {
            let text = character(value);
            assert_eq!(text.as_ref().map(Text::as_bytes), Some(expected));
        }
    }

    #[test]
    fn every_scalar_value_is_a_character_and_nothing_else_is() {
        for value in 0..=0x11_0000u32 {
            let text = character(value);
            let decoded = text
                .as_ref()
                .and_then(|text| std::str::from_utf8(text.as_bytes()).ok())
                .and_then(|text| text.chars().next());
            assert_eq!(decoded, char::from_u32(value), "{value:#x}");
        }
        for value in [0xD800, 0xDFFF, 0x11_0000, u32::MAX] {
            assert!(character(value).is_none(), "{value:#x}");
        }
    }

    #[test]
    fn unsigned_integers_are_written_in_decimal() {
        for (value, expected) in [
            (0, "0"),
            (7, "7"),
            (10, "10"),
            (u64::from(u8::MAX), "255"),
            (u64::from(u16::MAX), "65535"),
            (u64::from(u32::MAX), "4294967295"),
            (u64::MAX, "18446744073709551615"),
        ] {
            assert_eq!(string(unsigned(value)), expected);
        }
    }

    #[test]
    fn signed_integers_have_a_leading_minus_when_negative() {
        for (value, expected) in [
            (0, "0"),
            (-1, "-1"),
            (42, "42"),
            (i64::from(i8::MIN), "-128"),
            (i64::from(i8::MAX), "127"),
            (i64::from(i16::MIN), "-32768"),
            (i64::from(i32::MIN), "-2147483648"),
            (i64::MIN, "-9223372036854775808"),
            (i64::MAX, "9223372036854775807"),
        ] {
            assert_eq!(string(signed(value)), expected);
        }
    }

    #[test]
    fn f64_values_are_written_in_the_specified_notation() {
        for (value, expected) in [
            (1.0, "1.0"),
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (-3.0, "-3.0"),
            (100.0, "100.0"),
            (0.5, "0.5"),
            (0.1, "0.1"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1234.5, "1234.5"),
            // The exponent -4 is the smallest in positional notation.
            (0.0001, "0.0001"),
            (0.000_123_45, "0.00012345"),
            (0.00001, "1e-5"),
            (0.000_012_5, "1.25e-5"),
            // And 15 the largest.
            (1e15, "1000000000000000.0"),
            (9_999_999_999_999_998.0, "9999999999999998.0"),
            (1e16, "1e16"),
            (123_456_789_012_345_680.0, "1.2345678901234568e17"),
            (1.5e-7, "1.5e-7"),
            (-2.5e300, "-2.5e300"),
            (f64::MAX, "1.7976931348623157e308"),
            (f64::MIN, "-1.7976931348623157e308"),
            (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
            (5e-324, "5e-324"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "NaN"),
            (-f64::NAN, "NaN"),
        ] {
            assert_eq!(string(float64(value)), expected, "{value:?}");
        }
    }

    #[test]
    fn f32_values_have_the_shortest_digits_of_an_f32() {
        for (value, expected) in [
            (0.1f32, "0.1"),
            (3.0, "3.0"),
            (-0.0, "-0.0"),
            (16_777_216.0, "16777216.0"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e16"),
            (f32::MAX, "3.4028235e38"),
            (f32::MIN_POSITIVE, "1.1754944e-38"),
            (1e-45, "1e-45"),
            (f32::INFINITY, "inf"),
            (f32::NEG_INFINITY, "-inf"),
            (f32::NAN, "NaN"),
        ] {
            assert_eq!(string(float32(value)), expected, "{value:?}");
        }
    }

    /// Pseudo-random bit patterns, so that every exponent is covered.
    fn bits() -> impl Iterator<Item = u64> {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        std::iter::repeat_with(move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        })
    }

    /// Checks the properties of the text of a finite value: it converts
    /// back to the value, contains a `.` or an exponent, uses the notation
    /// its exponent calls for, and fits easily.
    fn check_finite<T>(text: &str, value: T)
    where
        T: std::str::FromStr + PartialEq + fmt::Debug + fmt::LowerExp + Copy,
    {
        assert_eq!(text.parse::<T>().ok(), Some(value), "{text}");
        assert!(text.contains('.') || text.contains('e'), "{text}");
        let scientific = format!("{value:e}");
        let exponent = exponent(scientific.as_bytes()).unwrap_or_default();
        assert_eq!(text.contains('e'), !(-4..=15).contains(&exponent), "{text}");
        assert!(text.len() <= 24, "{text}");
    }

    #[test]
    fn random_f64_values_round_trip() {
        for bits in bits().take(200_000) {
            let value = f64::from_bits(bits);
            if value.is_finite() {
                check_finite(&string(float64(value)), value);
            }
        }
    }

    #[test]
    fn random_f32_values_round_trip() {
        for bits in bits().take(200_000) {
            let value = f32::from_bits((bits >> 32) as u32);
            if value.is_finite() {
                check_finite(&string(float32(value)), value);
            }
        }
    }

    #[test]
    fn integers_agree_with_rust() {
        let mut value: u64 = 1;
        for _ in 0..10_000 {
            value = value
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            assert_eq!(string(unsigned(value)), value.to_string());
            let signed_value = value.cast_signed();
            assert_eq!(string(signed(signed_value)), signed_value.to_string());
        }
    }
}
