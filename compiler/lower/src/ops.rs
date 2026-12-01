//! Binary operators, with the checks that precede the operations that can
//! trap (ERROR_HANDLING.md §2).

use pinguer_ast as ast;
use pinguer_ir as ir;
use pinguer_source::Span;

use crate::function::Builder;

impl Builder<'_> {
    /// A chain of binary operators, folded from the left (ADR-0028).
    pub(crate) fn chain(&mut self, first: &ast::Expr, rest: &[ast::BinaryOperand]) -> ir::Operand {
        let mut ty = self.cx.type_of(first.id);
        let mut value = self.expr(first);
        for pair in rest {
            let right = self.expr(&pair.operand);
            value = self.binary(pair.op, value, right, ty, pair.op_span);
            if pair.op.is_comparison() {
                ty = ir::Ty::Bool;
            }
        }
        value
    }

    /// Applies `op`, written at `span`, to two operands of type `ty`.
    pub(crate) fn binary(
        &mut self,
        op: ast::BinaryOp,
        left: ir::Operand,
        right: ir::Operand,
        ty: ir::Ty,
        span: Span,
    ) -> ir::Operand {
        use ast::BinaryOp as B;
        match (op, ty) {
            // Integer arithmetic is checked (TYPE_SYSTEM.md §6.1).
            (B::Add | B::Sub | B::Mul, ir::Ty::Int(_)) => {
                let checked = match op {
                    B::Add => ir::CheckedOp::Add,
                    B::Sub => ir::CheckedOp::Sub,
                    _ => ir::CheckedOp::Mul,
                };
                let overflows = self.assign(
                    ir::Value::Overflows(checked, left.clone(), right.clone()),
                    ir::Ty::Bool,
                );
                self.trap_if(overflows, ir::Trap::IntegerOverflow, span);
                self.assign(ir::Value::Binary(operation(op), left, right), ty)
            }
            // Floating-point arithmetic never traps.
            (B::Add | B::Sub | B::Mul, _) => {
                self.assign(ir::Value::Binary(operation(op), left, right), ty)
            }
            _ => panic!("the operator `{}` is not lowered yet", op.as_str()),
        }
    }
}

/// The PIR operation of a binary operator that has one.
fn operation(op: ast::BinaryOp) -> ir::BinaryOp {
    use ast::BinaryOp as B;
    match op {
        B::Add => ir::BinaryOp::Add,
        B::Sub => ir::BinaryOp::Sub,
        B::Mul => ir::BinaryOp::Mul,
        B::Div => ir::BinaryOp::Div,
        B::Rem => ir::BinaryOp::Rem,
        B::BitAnd => ir::BinaryOp::BitAnd,
        B::BitOr => ir::BinaryOp::BitOr,
        B::BitXor => ir::BinaryOp::BitXor,
        B::Shl => ir::BinaryOp::Shl,
        B::Shr => ir::BinaryOp::Shr,
        B::Eq => ir::BinaryOp::Eq,
        B::Ne => ir::BinaryOp::Ne,
        B::Lt => ir::BinaryOp::Lt,
        B::Le => ir::BinaryOp::Le,
        B::Gt => ir::BinaryOp::Gt,
        B::Ge => ir::BinaryOp::Ge,
        B::And | B::Or => panic!("`&&` and `||` are branches, not operations"),
    }
}
