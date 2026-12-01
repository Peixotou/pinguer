//! Operations: each PIR operation is one LLVM instruction or intrinsic
//! call, selected by the type of its operands and its signedness
//! (ADR-0039).

use pinguer_ir as ir;

use crate::function::{Emitter, llvm_ty};

/// The internal helper behind string equality: equal lengths, then equal
/// bytes, which `memcmp` compares only when there are some, so that it is
/// never given a pointer of an empty string.
pub(crate) const STRING_EQUALITY: &str = "\
define internal i1 @pinguer.str_eq(ptr %a, i64 %a_len, ptr %b, i64 %b_len) #1 {
entry:
  %same_len = icmp eq i64 %a_len, %b_len
  br i1 %same_len, label %length, label %done
length:
  %empty = icmp eq i64 %a_len, 0
  br i1 %empty, label %done, label %bytes
bytes:
  %order = call i32 @memcmp(ptr %a, ptr %b, i64 %a_len)
  %same_bytes = icmp eq i32 %order, 0
  br label %done
done:
  %equal = phi i1 [ false, %entry ], [ true, %length ], [ %same_bytes, %bytes ]
  ret i1 %equal
}
";

impl Emitter<'_> {
    pub(crate) fn unary(&mut self, op: ir::UnaryOp, operand: &ir::Operand) -> String {
        let ty = self.ty(operand);
        let llvm = llvm_ty(ty);
        let value = self.operand(operand);
        let temp = self.temp();
        match (op, ty) {
            (ir::UnaryOp::Neg, ir::Ty::Int(_)) => {
                self.line(format_args!("{temp} = sub {llvm} 0, {value}"));
            }
            (ir::UnaryOp::Neg, _) => self.line(format_args!("{temp} = fneg {llvm} {value}")),
            (ir::UnaryOp::Not, _) => self.line(format_args!("{temp} = xor i1 {value}, true")),
            (ir::UnaryOp::BitNot, _) => {
                self.line(format_args!("{temp} = xor {llvm} {value}, -1"));
            }
            (ir::UnaryOp::Trunc, _) => {
                let intrinsic = format!("llvm.trunc.{}", float_suffix(ty));
                self.module
                    .declarations
                    .insert(format!("declare {llvm} @{intrinsic}({llvm})"));
                self.line(format_args!(
                    "{temp} = call {llvm} @{intrinsic}({llvm} {value})"
                ));
            }
        }
        temp
    }

    pub(crate) fn binary(
        &mut self,
        op: ir::BinaryOp,
        lhs: &ir::Operand,
        rhs: &ir::Operand,
    ) -> String {
        let ty = self.ty(lhs);
        if ty == ir::Ty::Str {
            return self.string_equality(op, lhs, rhs);
        }
        let llvm = llvm_ty(ty);
        let instruction = instruction(op, ty);
        let (lhs, rhs) = (self.operand(lhs), self.operand(rhs));
        let temp = self.temp();
        self.line(format_args!("{temp} = {instruction} {llvm} {lhs}, {rhs}"));
        temp
    }

    /// Whether the checked operation on two integers overflows: the flag
    /// of the overflow intrinsic of its signedness.
    pub(crate) fn overflows(
        &mut self,
        op: ir::CheckedOp,
        lhs: &ir::Operand,
        rhs: &ir::Operand,
    ) -> String {
        let ir::Ty::Int(int) = self.ty(lhs) else {
            panic!("an overflow test of a non-integer in valid PIR");
        };
        let llvm = format!("i{}", int.bits());
        let sign = if int.is_signed() { 's' } else { 'u' };
        let operation = match op {
            ir::CheckedOp::Add => "add",
            ir::CheckedOp::Sub => "sub",
            ir::CheckedOp::Mul => "mul",
        };
        let intrinsic = format!("llvm.{sign}{operation}.with.overflow.{llvm}");
        self.module.declarations.insert(format!(
            "declare {{ {llvm}, i1 }} @{intrinsic}({llvm}, {llvm})"
        ));
        let (lhs, rhs) = (self.operand(lhs), self.operand(rhs));
        let (result, flag) = (self.temp(), self.temp());
        self.line(format_args!(
            "{result} = call {{ {llvm}, i1 }} @{intrinsic}({llvm} {lhs}, {llvm} {rhs})"
        ));
        self.line(format_args!(
            "{flag} = extractvalue {{ {llvm}, i1 }} {result}, 1"
        ));
        flag
    }

    /// `==` or `!=` on strings, through the helper.
    fn string_equality(
        &mut self,
        op: ir::BinaryOp,
        lhs: &ir::Operand,
        rhs: &ir::Operand,
    ) -> String {
        self.module
            .declarations
            .insert("declare i32 @memcmp(ptr, ptr, i64) #1".into());
        self.module.helpers.insert(STRING_EQUALITY);
        let (a, a_len) = self.string_parts(lhs);
        let (b, b_len) = self.string_parts(rhs);
        let equal = self.temp();
        self.line(format_args!(
            "{equal} = call i1 @pinguer.str_eq(ptr {a}, i64 {a_len}, ptr {b}, i64 {b_len})"
        ));
        match op {
            ir::BinaryOp::Eq => equal,
            ir::BinaryOp::Ne => {
                let unequal = self.temp();
                self.line(format_args!("{unequal} = xor i1 {equal}, true"));
                unequal
            }
            _ => panic!("strings are only compared for equality in valid PIR"),
        }
    }

    /// A conversion of a value that the target type represents, which the
    /// checks before it ensure (ADR-0038): integers are extended by the
    /// signedness of their type or truncated, a `char` is extended or
    /// truncated as the unsigned integer it is, and floating-point values
    /// are converted by the signedness of the integer type involved. A
    /// conversion between types of one LLVM type is the value itself.
    pub(crate) fn convert(&mut self, operand: &ir::Operand, to: ir::Ty) -> String {
        let from = self.ty(operand);
        let value = self.operand(operand);
        let resize = |from_bits: u32, to_bits: u32, signed: bool| match from_bits.cmp(&to_bits) {
            std::cmp::Ordering::Less if signed => Some("sext"),
            std::cmp::Ordering::Less => Some("zext"),
            std::cmp::Ordering::Greater => Some("trunc"),
            std::cmp::Ordering::Equal => None,
        };
        let instruction = match (from, to) {
            (ir::Ty::Int(from), ir::Ty::Int(to)) => {
                resize(from.bits(), to.bits(), from.is_signed())
            }
            (ir::Ty::Char, ir::Ty::Int(to)) => resize(32, to.bits(), false),
            (ir::Ty::Int(from), ir::Ty::F32 | ir::Ty::F64) => {
                Some(if from.is_signed() { "sitofp" } else { "uitofp" })
            }
            (ir::Ty::F32 | ir::Ty::F64, ir::Ty::Int(to)) => {
                Some(if to.is_signed() { "fptosi" } else { "fptoui" })
            }
            (ir::Ty::F32, ir::Ty::F64) => Some("fpext"),
            (ir::Ty::F64, ir::Ty::F32) => Some("fptrunc"),
            (from, to) if from == to => None,
            (from, to) => panic!("a conversion of `{from}` to `{to}` in valid PIR"),
        };
        let Some(instruction) = instruction else {
            return value;
        };
        let temp = self.temp();
        self.line(format_args!(
            "{temp} = {instruction} {} {value} to {}",
            llvm_ty(from),
            llvm_ty(to)
        ));
        temp
    }
}

/// The LLVM instruction of a binary operation on values of type `ty`.
fn instruction(op: ir::BinaryOp, ty: ir::Ty) -> &'static str {
    use ir::BinaryOp as B;
    match ty {
        ir::Ty::Int(int) if int.is_signed() => match op {
            B::Div => "sdiv",
            B::Rem => "srem",
            B::Shr => "ashr",
            B::Lt => "icmp slt",
            B::Le => "icmp sle",
            B::Gt => "icmp sgt",
            B::Ge => "icmp sge",
            op => integer(op),
        },
        // Characters compare as their scalar values.
        ir::Ty::Int(_) | ir::Ty::Char | ir::Ty::Bool => match op {
            B::Div => "udiv",
            B::Rem => "urem",
            B::Shr => "lshr",
            B::Lt => "icmp ult",
            B::Le => "icmp ule",
            B::Gt => "icmp ugt",
            B::Ge => "icmp uge",
            op => integer(op),
        },
        // Ordered comparisons, except `!=`, which is true for NaN; no
        // fast-math flags.
        ir::Ty::F32 | ir::Ty::F64 => match op {
            B::Add => "fadd",
            B::Sub => "fsub",
            B::Mul => "fmul",
            B::Div => "fdiv",
            B::Rem => "frem",
            B::Eq => "fcmp oeq",
            B::Ne => "fcmp une",
            B::Lt => "fcmp olt",
            B::Le => "fcmp ole",
            B::Gt => "fcmp ogt",
            B::Ge => "fcmp oge",
            B::BitAnd | B::BitOr | B::BitXor | B::Shl | B::Shr => {
                panic!("a bitwise operation on a float in valid PIR")
            }
        },
        ir::Ty::Str | ir::Ty::Unit => panic!("`{ty}` operated on in valid PIR"),
    }
}

/// The instructions that do not depend on signedness. Arithmetic has no
/// `nsw` or `nuw` flags: it wraps, as PIR specifies.
fn integer(op: ir::BinaryOp) -> &'static str {
    use ir::BinaryOp as B;
    match op {
        B::Add => "add",
        B::Sub => "sub",
        B::Mul => "mul",
        B::BitAnd => "and",
        B::BitOr => "or",
        B::BitXor => "xor",
        B::Shl => "shl",
        B::Eq => "icmp eq",
        B::Ne => "icmp ne",
        B::Div | B::Rem | B::Shr | B::Lt | B::Le | B::Gt | B::Ge => {
            unreachable!("selected by signedness")
        }
    }
}

/// The suffix of an intrinsic on a floating-point type.
fn float_suffix(ty: ir::Ty) -> &'static str {
    if ty == ir::Ty::F32 { "f32" } else { "f64" }
}
