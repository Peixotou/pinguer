//! The textual representation of printable values (STANDARD_LIBRARY.md §2).
//!
//! Every function returns the bytes to write; none allocates.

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

/// Appends the decimal digits of `value`, without leading zeros.
fn digits(text: &mut Text, mut value: u64) {
    // `u64::MAX` has 20 digits.
    let mut reversed = [0u8; 20];
    let mut count = 0;
    loop {
        if let Some(digit) = reversed.get_mut(count) {
            *digit = b'0' + (value % 10) as u8;
        }
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    for digit in reversed.iter().take(count).rev() {
        text.push(&[*digit]);
    }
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
