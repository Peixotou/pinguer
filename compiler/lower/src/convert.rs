//! Conversions with `as`, checked against the range of the target type
//! (TYPE_SYSTEM.md §7).

use pinguer_ast as ast;
use pinguer_ir as ir;
use pinguer_source::Span;

use crate::function::Builder;

impl Builder<'_> {
    /// `operand as T`, the expression `expr`. A conversion of a value that
    /// `T` cannot represent branches to a `conversion out of range` trap,
    /// located at the start of the expression; a constant operand that `T`
    /// represents spares the check. A conversion of a type to itself is
    /// the operand.
    pub(crate) fn cast(&mut self, expr: &ast::Expr, operand: &ast::Expr) -> ir::Operand {
        let from = self.cx.type_of(operand.id);
        let to = self.cx.type_of(expr.id);
        let value = self.expr(operand);
        if from == to {
            return value;
        }
        let value = match (from, to) {
            (ir::Ty::Int(from), ir::Ty::Int(to)) => {
                self.check_integer(&value, from, to, expr.span);
                value
            }
            (ir::Ty::F32 | ir::Ty::F64, ir::Ty::Int(to)) => {
                self.truncate(value, from, to, expr.span)
            }
            (ir::Ty::Char, ir::Ty::Int(to)) => {
                self.check_char(&value, to, expr.span);
                value
            }
            // Integer to floating-point rounds to nearest, and conversions
            // between floating-point types are exact or round: none traps.
            _ => value,
        };
        self.assign(ir::Value::Convert(value, to), to)
    }

    /// An integer converts if the target type has its value: checked
    /// against the bounds of the target that the source type exceeds.
    fn check_integer(&mut self, value: &ir::Operand, from: ir::IntTy, to: ir::IntTy, span: Span) {
        if let ir::Operand::Const(ir::Const::Int(constant, _)) = value
            && to.contains(*constant)
        {
            return;
        }
        let bound = |bound| ir::Operand::Const(ir::Const::Int(bound, from));
        let below = (from.min() < to.min()).then(|| {
            self.assign(
                ir::Value::Binary(ir::BinaryOp::Lt, value.clone(), bound(to.min())),
                ir::Ty::Bool,
            )
        });
        let above = (from.max() > to.max()).then(|| {
            self.assign(
                ir::Value::Binary(ir::BinaryOp::Gt, value.clone(), bound(to.max())),
                ir::Ty::Bool,
            )
        });
        let out_of_range = match (below, above) {
            (Some(below), Some(above)) => self.assign(
                ir::Value::Binary(ir::BinaryOp::BitOr, below, above),
                ir::Ty::Bool,
            ),
            (Some(out), None) | (None, Some(out)) => out,
            // The target type has every value of the source type.
            (None, None) => return,
        };
        self.trap_if(out_of_range, ir::Trap::ConversionOutOfRange, span);
    }

    /// A floating-point value converts if it is not NaN and its truncation
    /// toward zero is in the range of the target type: at least its
    /// minimum and less than its maximum plus one, bounds that both
    /// floating-point types represent exactly, being 0 or powers of two.
    /// Returns the truncated value, which the conversion takes.
    fn truncate(
        &mut self,
        value: ir::Operand,
        from: ir::Ty,
        to: ir::IntTy,
        span: Span,
    ) -> ir::Operand {
        let (min, limit) = (to.min(), to.max() + 1);
        let bound = |bound: i128| match from {
            ir::Ty::F32 => ir::Const::F32((bound as f32).to_bits()),
            _ => ir::Const::F64((bound as f64).to_bits()),
        };
        // A constant is truncated here, and needs no check if it is in
        // range.
        let truncated = match value {
            ir::Operand::Const(ir::Const::F32(bits)) => {
                Some(f64::from(f32::from_bits(bits).trunc()))
            }
            ir::Operand::Const(ir::Const::F64(bits)) => Some(f64::from_bits(bits).trunc()),
            _ => None,
        };
        if let Some(truncated) = truncated
            && truncated >= min as f64
            && truncated < limit as f64
        {
            return ir::Operand::Const(match from {
                ir::Ty::F32 => ir::Const::F32((truncated as f32).to_bits()),
                _ => ir::Const::F64(truncated.to_bits()),
            });
        }
        let truncated = self.assign(ir::Value::Unary(ir::UnaryOp::Trunc, value), from);
        let low = self.assign(
            ir::Value::Binary(
                ir::BinaryOp::Ge,
                truncated.clone(),
                ir::Operand::Const(bound(min)),
            ),
            ir::Ty::Bool,
        );
        let high = self.assign(
            ir::Value::Binary(
                ir::BinaryOp::Lt,
                truncated.clone(),
                ir::Operand::Const(bound(limit)),
            ),
            ir::Ty::Bool,
        );
        // NaN fails both comparisons.
        let in_range = self.assign(
            ir::Value::Binary(ir::BinaryOp::BitAnd, low, high),
            ir::Ty::Bool,
        );
        let out_of_range = self.assign(ir::Value::Unary(ir::UnaryOp::Not, in_range), ir::Ty::Bool);
        self.trap_if(out_of_range, ir::Trap::ConversionOutOfRange, span);
        truncated
    }

    /// A `char` converts if the target type has its scalar value, which is
    /// at most U+10FFFF: only targets of 8 and 16 bits need a check.
    fn check_char(&mut self, value: &ir::Operand, to: ir::IntTy, span: Span) {
        let Ok(max) = u32::try_from(to.max()) else {
            return;
        };
        if max >= u32::from(char::MAX) {
            return;
        }
        let max = char::from_u32(max).expect("the maximum of a narrow type is a scalar value");
        if let ir::Operand::Const(ir::Const::Char(constant)) = value
            && *constant <= max
        {
            return;
        }
        let above = self.assign(
            ir::Value::Binary(
                ir::BinaryOp::Gt,
                value.clone(),
                ir::Operand::Const(ir::Const::Char(max)),
            ),
            ir::Ty::Bool,
        );
        self.trap_if(above, ir::Trap::ConversionOutOfRange, span);
    }
}
