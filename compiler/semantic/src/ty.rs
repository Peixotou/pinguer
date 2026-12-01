//! Types.

use std::fmt;

/// A v0.1 type (TYPE_SYSTEM.md §2).
///
/// `int` is an alias of `i64`, not a type of its own, so it has no variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// `bool`
    Bool,
    /// `i8`
    I8,
    /// `i16`
    I16,
    /// `i32`
    I32,
    /// `i64`, also written `int`
    I64,
    /// `u8`
    U8,
    /// `u16`
    U16,
    /// `u32`
    U32,
    /// `u64`
    U64,
    /// `f32`
    F32,
    /// `f64`
    F64,
    /// `char`
    Char,
    /// `string`
    String,
    /// `()`, the unit type
    Unit,
    /// The type of what could not be typed because of a reported problem
    /// (ADR-0034). No diagnostic is ever reported about it.
    Error,
}

impl Type {
    /// Returns the primitive type a name denotes, if any. These names are
    /// identifiers, not keywords (LEXICAL_STRUCTURE.md §5.1), and live in
    /// the type namespace, separate from values.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Type> {
        Some(match name {
            "bool" => Type::Bool,
            "i8" => Type::I8,
            "i16" => Type::I16,
            "i32" => Type::I32,
            "i64" | "int" => Type::I64,
            "u8" => Type::U8,
            "u16" => Type::U16,
            "u32" => Type::U32,
            "u64" => Type::U64,
            "f32" => Type::F32,
            // `float` is an alias (C5, TYPE_SYSTEM.md §2).
            "f64" | "float" => Type::F64,
            "char" => Type::Char,
            "string" => Type::String,
            // A second name of `()` (C4, TYPE_SYSTEM.md §2).
            "void" => Type::Unit,
            _ => return None,
        })
    }

    /// Returns `true` for the signed and unsigned integer types.
    #[must_use]
    pub fn is_integer(self) -> bool {
        self.bits().is_some()
    }

    /// Returns `true` for `f32` and `f64`.
    #[must_use]
    pub fn is_float(self) -> bool {
        matches!(self, Type::F32 | Type::F64)
    }

    /// Returns `true` for the signed integer types.
    #[must_use]
    pub fn is_signed(self) -> bool {
        matches!(self, Type::I8 | Type::I16 | Type::I32 | Type::I64)
    }

    /// Returns the width in bits of an integer type.
    #[must_use]
    pub fn bits(self) -> Option<u32> {
        Some(match self {
            Type::I8 | Type::U8 => 8,
            Type::I16 | Type::U16 => 16,
            Type::I32 | Type::U32 => 32,
            Type::I64 | Type::U64 => 64,
            _ => return None,
        })
    }

    /// Returns the smallest and largest values of an integer type.
    #[must_use]
    pub fn range(self) -> Option<(i128, i128)> {
        let bits = self.bits()?;
        Some(if self.is_signed() {
            (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
        } else {
            (0, (1i128 << bits) - 1)
        })
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Type::Bool => "bool",
            Type::I8 => "i8",
            Type::I16 => "i16",
            Type::I32 => "i32",
            Type::I64 => "i64",
            Type::U8 => "u8",
            Type::U16 => "u16",
            Type::U32 => "u32",
            Type::U64 => "u64",
            Type::F32 => "f32",
            Type::F64 => "f64",
            Type::Char => "char",
            Type::String => "string",
            Type::Unit => "()",
            Type::Error => "{error}",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitive_names_denote_their_types() {
        for (name, ty) in [
            ("bool", Type::Bool),
            ("i8", Type::I8),
            ("i16", Type::I16),
            ("i32", Type::I32),
            ("i64", Type::I64),
            ("u8", Type::U8),
            ("u16", Type::U16),
            ("u32", Type::U32),
            ("u64", Type::U64),
            ("f32", Type::F32),
            ("f64", Type::F64),
            ("char", Type::Char),
            ("string", Type::String),
        ] {
            assert_eq!(Type::from_name(name), Some(ty), "{name}");
            assert_eq!(ty.to_string(), name);
        }
    }

    #[test]
    fn int_is_i64() {
        assert_eq!(Type::from_name("int"), Some(Type::I64));
        assert_eq!(Type::I64.to_string(), "i64");
    }

    #[test]
    fn planned_and_rejected_names_are_not_types() {
        // `i128`, `u128` and `byte` are planned for v0.2; `isize` and
        // `usize` are a proposal.
        for name in [
            "i128", "u128", "byte", "isize", "usize", "Int", "str", "Void", "Float", "f16",
        ] {
            assert_eq!(Type::from_name(name), None, "{name}");
        }
    }

    #[test]
    fn integer_ranges() {
        assert_eq!(Type::I8.range(), Some((-128, 127)));
        assert_eq!(Type::U8.range(), Some((0, 255)));
        assert_eq!(Type::I64.range(), Some((i64::MIN.into(), i64::MAX.into())));
        assert_eq!(Type::U64.range(), Some((0, u64::MAX.into())));
        assert_eq!(Type::F64.range(), None);
        assert_eq!(Type::Char.range(), None);
    }

    #[test]
    fn classification() {
        assert!(Type::U16.is_integer() && !Type::U16.is_signed());
        assert!(Type::I32.is_integer() && Type::I32.is_signed());
        assert!(Type::F32.is_float() && !Type::F32.is_integer());
        assert!(!Type::Bool.is_integer() && !Type::Char.is_float());
        assert_eq!(Type::U32.bits(), Some(32));
    }
}
