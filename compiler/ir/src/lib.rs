//! PIR, the Pinguer intermediate representation (ADR-0004, ADR-0038): a
//! typed control-flow graph of basic blocks per function, with explicit
//! locals, checks and evaluation order. It depends on nothing, so that
//! code generators and interpreters need no part of the front end.

use std::fmt;

/// An integer type; signedness is part of the type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntTy {
    /// `i8`
    I8,
    /// `i16`
    I16,
    /// `i32`
    I32,
    /// `i64`, also `int`
    I64,
    /// `u8`
    U8,
    /// `u16`
    U16,
    /// `u32`
    U32,
    /// `u64`
    U64,
}

impl IntTy {
    /// Every integer type.
    pub const ALL: [IntTy; 8] = [
        IntTy::I8,
        IntTy::I16,
        IntTy::I32,
        IntTy::I64,
        IntTy::U8,
        IntTy::U16,
        IntTy::U32,
        IntTy::U64,
    ];

    /// The width in bits.
    #[must_use]
    pub fn bits(self) -> u32 {
        match self {
            IntTy::I8 | IntTy::U8 => 8,
            IntTy::I16 | IntTy::U16 => 16,
            IntTy::I32 | IntTy::U32 => 32,
            IntTy::I64 | IntTy::U64 => 64,
        }
    }

    /// Returns `true` for the signed types.
    #[must_use]
    pub fn is_signed(self) -> bool {
        matches!(self, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64)
    }

    /// The smallest value.
    #[must_use]
    pub fn min(self) -> i128 {
        if self.is_signed() {
            -(1i128 << (self.bits() - 1))
        } else {
            0
        }
    }

    /// The largest value.
    #[must_use]
    pub fn max(self) -> i128 {
        if self.is_signed() {
            (1i128 << (self.bits() - 1)) - 1
        } else {
            (1i128 << self.bits()) - 1
        }
    }

    /// Returns `true` if `value` is in the range of the type.
    #[must_use]
    pub fn contains(self, value: i128) -> bool {
        self.min() <= value && value <= self.max()
    }

    /// The name of the type in Pinguer.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::U8 => "u8",
            IntTy::U16 => "u16",
            IntTy::U32 => "u32",
            IntTy::U64 => "u64",
        }
    }
}

/// The type of a local or an operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    /// `bool`
    Bool,
    /// An integer type.
    Int(IntTy),
    /// `f32`
    F32,
    /// `f64`
    F64,
    /// `char`, a Unicode scalar value.
    Char,
    /// `string`, immutable UTF-8 text.
    Str,
    /// `()`, which has a single value and no representation.
    Unit,
}

impl Ty {
    /// Returns `true` for `f32` and `f64`.
    #[must_use]
    pub fn is_float(self) -> bool {
        matches!(self, Ty::F32 | Ty::F64)
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Ty::Bool => "bool",
            Ty::Int(ty) => ty.name(),
            Ty::F32 => "f32",
            Ty::F64 => "f64",
            Ty::Char => "char",
            Ty::Str => "string",
            Ty::Unit => "()",
        })
    }
}

/// A local of a function: a parameter, a binding or a temporary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Local(pub u32);

/// A basic block of a function; block 0 is the entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u32);

/// A function of a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FuncId(pub u32);

/// A constant.
#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    /// A `bool`.
    Bool(bool),
    /// An integer of the given type, in its range.
    Int(i128, IntTy),
    /// An `f32`, by its bits, so that NaN and the sign of zero are kept.
    F32(u32),
    /// An `f64`, by its bits.
    F64(u64),
    /// A `char`.
    Char(char),
    /// A string.
    Str(Box<str>),
    /// The value of `()`.
    Unit,
}

impl Const {
    /// The type of the constant.
    #[must_use]
    pub fn ty(&self) -> Ty {
        match self {
            Const::Bool(_) => Ty::Bool,
            Const::Int(_, ty) => Ty::Int(*ty),
            Const::F32(_) => Ty::F32,
            Const::F64(_) => Ty::F64,
            Const::Char(_) => Ty::Char,
            Const::Str(_) => Ty::Str,
            Const::Unit => Ty::Unit,
        }
    }
}

/// An operand of an operation: a local or a constant.
#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    /// The value of a local.
    Local(Local),
    /// A constant.
    Const(Const),
}

/// A unary operation. None traps: the checks precede it (ADR-0038).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    /// Negation: wrapping for integers, IEEE 754 for floating-point.
    Neg,
    /// Logical negation of a `bool`.
    Not,
    /// Inversion of the bits of an integer.
    BitNot,
    /// Truncation of a floating-point value toward zero, in its type.
    Trunc,
}

/// A binary operation on two operands of one type. None traps: integer
/// arithmetic wraps, and division and shifts assume valid operands, which
/// the checks preceding them ensure (ADR-0038).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    /// Addition.
    Add,
    /// Subtraction.
    Sub,
    /// Multiplication.
    Mul,
    /// Division, truncated toward zero for integers.
    Div,
    /// Remainder, with the sign of the dividend.
    Rem,
    /// Bitwise and, also of `bool` values.
    BitAnd,
    /// Bitwise or, also of `bool` values.
    BitOr,
    /// Bitwise exclusive or.
    BitXor,
    /// Shift left, the amount smaller than the width.
    Shl,
    /// Shift right: arithmetic for signed types, logical for unsigned ones.
    Shr,
    /// Equality, of every type but `()`; strings compare their bytes.
    Eq,
    /// Inequality; true for NaN.
    Ne,
    /// Less than.
    Lt,
    /// Less than or equal.
    Le,
    /// Greater than.
    Gt,
    /// Greater than or equal.
    Ge,
}

impl BinaryOp {
    /// Returns `true` for the comparisons, whose result is a `bool`.
    #[must_use]
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
        )
    }
}

/// An integer operation whose overflow is checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CheckedOp {
    /// Addition.
    Add,
    /// Subtraction.
    Sub,
    /// Multiplication.
    Mul,
}

/// A value assigned to a local.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// An operand.
    Use(Operand),
    /// A unary operation.
    Unary(UnaryOp, Operand),
    /// A binary operation.
    Binary(BinaryOp, Operand, Operand),
    /// Whether the checked operation on two integers of one type overflows
    /// that type: a `bool`.
    Overflows(CheckedOp, Operand, Operand),
    /// The conversion of an operand to a type, for a value that the type
    /// represents (TYPE_SYSTEM.md §7): integer to integer, integer to
    /// floating-point (rounded to nearest), floating-point to integer (the
    /// value truncated and in range), floating-point to floating-point,
    /// `char` to integer, and a type to itself.
    Convert(Operand, Ty),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_types_have_their_ranges() {
        let ranges: Vec<(i128, i128)> = IntTy::ALL.iter().map(|t| (t.min(), t.max())).collect();
        assert_eq!(
            ranges,
            [
                (-128, 127),
                (-32_768, 32_767),
                (i128::from(i32::MIN), i128::from(i32::MAX)),
                (i128::from(i64::MIN), i128::from(i64::MAX)),
                (0, 255),
                (0, 65_535),
                (0, i128::from(u32::MAX)),
                (0, i128::from(u64::MAX)),
            ]
        );
        assert!(IntTy::U8.contains(255));
        assert!(!IntTy::U8.contains(256));
        assert!(!IntTy::I8.contains(-129));
    }

    #[test]
    fn constants_have_their_types() {
        assert_eq!(Const::Int(1, IntTy::U16).ty(), Ty::Int(IntTy::U16));
        assert_eq!(Const::F32(0).ty(), Ty::F32);
        assert_eq!(Const::Str("s".into()).ty(), Ty::Str);
        assert_eq!(Const::Unit.ty(), Ty::Unit);
        assert_eq!(Ty::Int(IntTy::I64).to_string(), "i64");
        assert_eq!(Ty::Unit.to_string(), "()");
    }

    #[test]
    fn comparisons_are_the_operations_giving_bool() {
        assert!(BinaryOp::Ne.is_comparison());
        assert!(!BinaryOp::BitAnd.is_comparison());
    }
}
