//! PIR, the Pinguer intermediate representation (ADR-0004, ADR-0038): a
//! typed control-flow graph of basic blocks per function, with explicit
//! locals, checks and evaluation order. It depends on nothing, so that
//! code generators and interpreters need no part of the front end.

use std::fmt;
use std::sync::Arc;

mod text;
mod validate;

pub use validate::{Invalid, validate};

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
    /// A string. Cloning a constant shares its immutable bytes.
    Str(Arc<str>),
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

/// An instruction of a block.
#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    /// Assigns a value to a local of its type.
    Assign(Local, Value),
    /// Calls a function with arguments of its parameter types, and assigns
    /// its result to `dest` if given.
    Call {
        /// The local that receives the result.
        dest: Option<Local>,
        /// The function.
        func: FuncId,
        /// The arguments, already evaluated from left to right.
        args: Vec<Operand>,
    },
    /// Writes the representation of a value of any type but `()` to
    /// standard output (STANDARD_LIBRARY.md §2).
    Print(Operand),
    /// Writes a line feed to standard output.
    PrintNewline,
}

/// A kind of trap (ERROR_HANDLING.md §2), numbered as in the runtime
/// interface (ABI.md §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trap {
    /// An arithmetic result or negation out of range, or the signed
    /// minimum divided by −1.
    IntegerOverflow = 1,
    /// An integer division by zero.
    DivisionByZero = 2,
    /// An integer remainder by zero.
    RemainderByZero = 3,
    /// A shift amount negative or not smaller than the width.
    ShiftOutOfRange = 4,
    /// A conversion of a value the target type cannot represent.
    ConversionOutOfRange = 5,
}

impl Trap {
    /// The code of the kind in the runtime interface.
    #[must_use]
    pub fn code(self) -> u32 {
        self as u32
    }

    /// The name of the kind, as the runtime reports it.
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

/// A position in the source file of the program, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Location {
    /// The line.
    pub line: u32,
    /// The column, in Unicode scalar values.
    pub column: u32,
}

/// How a block ends.
#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    /// Continues with another block.
    Goto(BlockId),
    /// Continues with `then` if `cond`, a `bool`, is true, and with
    /// `otherwise` if not.
    Branch {
        /// The condition.
        cond: Operand,
        /// The block when it is true.
        then: BlockId,
        /// The block when it is false.
        otherwise: BlockId,
    },
    /// Returns from the function, with a value unless it returns `()`.
    Return(Option<Operand>),
    /// Reports a trap at the location of the operation, and ends the
    /// program.
    Trap(Trap, Location),
    /// Cannot be reached.
    Unreachable,
}

/// A basic block: instructions, then a terminator.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The instructions, in the order of execution.
    pub insts: Vec<Inst>,
    /// How the block ends.
    pub terminator: Terminator,
}

/// A function.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    /// The name in the source.
    pub name: Box<str>,
    /// The number of parameters, which are the first locals.
    pub params: u32,
    /// The return type.
    pub ret: Ty,
    /// The type of each local; none is `()`.
    pub locals: Vec<Ty>,
    /// The blocks; the first is the entry.
    pub blocks: Vec<Block>,
}

impl Function {
    /// The type of a local, `None` if there is no such local.
    #[must_use]
    pub fn local_ty(&self, local: Local) -> Option<Ty> {
        self.locals.get(local.0 as usize).copied()
    }

    /// The types of the parameters.
    #[must_use]
    pub fn param_tys(&self) -> &[Ty] {
        self.locals.get(..self.params as usize).unwrap_or_default()
    }

    /// The type of an operand, `None` for an unknown local.
    #[must_use]
    pub fn operand_ty(&self, operand: &Operand) -> Option<Ty> {
        match operand {
            Operand::Local(local) => self.local_ty(*local),
            Operand::Const(value) => Some(value.ty()),
        }
    }

    /// The type of a value, `None` if an operand is an unknown local.
    #[must_use]
    pub fn value_ty(&self, value: &Value) -> Option<Ty> {
        match value {
            Value::Use(operand) | Value::Unary(_, operand) => self.operand_ty(operand),
            Value::Binary(op, _, _) if op.is_comparison() => Some(Ty::Bool),
            Value::Binary(_, lhs, _) => self.operand_ty(lhs),
            Value::Overflows(..) => Some(Ty::Bool),
            Value::Convert(_, ty) => Some(*ty),
        }
    }
}

/// A program: its functions and its entry point.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// The name of the source file, for the locations of traps.
    pub file: Box<str>,
    /// The functions.
    pub functions: Vec<Function>,
    /// The function `main`.
    pub main: FuncId,
}

impl Program {
    /// The function `id`, if there is one.
    #[must_use]
    pub fn function(&self, id: FuncId) -> Option<&Function> {
        self.functions.get(id.0 as usize)
    }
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
    fn cloning_string_constants_shares_their_immutable_bytes() {
        let original = Const::Str("a\0long string".repeat(4096).into());
        let copy = original.clone();
        let (Const::Str(original), Const::Str(copy)) = (original, copy) else {
            panic!("a string constant remains a string");
        };
        assert!(Arc::ptr_eq(&original, &copy));
        assert_eq!(&*original, &*copy);
        let empty = Const::Str("".into());
        assert_eq!(empty.clone(), empty);
    }

    #[test]
    fn trap_kinds_have_the_codes_and_names_of_the_runtime() {
        let traps = [
            Trap::IntegerOverflow,
            Trap::DivisionByZero,
            Trap::RemainderByZero,
            Trap::ShiftOutOfRange,
            Trap::ConversionOutOfRange,
        ];
        let codes: Vec<u32> = traps.iter().map(|t| t.code()).collect();
        assert_eq!(codes, [1, 2, 3, 4, 5]);
        assert_eq!(Trap::ShiftOutOfRange.name(), "shift amount out of range");
    }

    #[test]
    fn functions_give_the_types_of_operands_and_values() {
        let function = Function {
            name: "f".into(),
            params: 1,
            ret: Ty::Int(IntTy::I32),
            locals: vec![Ty::Int(IntTy::I32), Ty::F64],
            blocks: Vec::new(),
        };
        assert_eq!(function.param_tys(), [Ty::Int(IntTy::I32)]);
        let a = Operand::Local(Local(0));
        let x = Operand::Local(Local(1));
        assert_eq!(function.operand_ty(&a), Some(Ty::Int(IntTy::I32)));
        assert_eq!(function.operand_ty(&Operand::Local(Local(2))), None);
        let sum = Value::Binary(BinaryOp::Add, a.clone(), a.clone());
        assert_eq!(function.value_ty(&sum), Some(Ty::Int(IntTy::I32)));
        let less = Value::Binary(BinaryOp::Lt, x.clone(), x.clone());
        assert_eq!(function.value_ty(&less), Some(Ty::Bool));
        let overflows = Value::Overflows(CheckedOp::Mul, a.clone(), a);
        assert_eq!(function.value_ty(&overflows), Some(Ty::Bool));
        assert_eq!(
            function.value_ty(&Value::Convert(x, Ty::F32)),
            Some(Ty::F32)
        );
    }

    #[test]
    fn comparisons_are_the_operations_giving_bool() {
        assert!(BinaryOp::Ne.is_comparison());
        assert!(!BinaryOp::BitAnd.is_comparison());
    }
}
