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
            value = match pair.op {
                ast::BinaryOp::And | ast::BinaryOp::Or => {
                    self.short_circuit(pair.op, value, &pair.operand)
                }
                op => {
                    let right = self.expr(&pair.operand);
                    self.binary(op, value, right, ty, pair.op_span)
                }
            };
            if pair.op.is_comparison() {
                ty = ir::Ty::Bool;
            }
        }
        value
    }

    /// `a && b`, which evaluates `b` only if `a` is `true`, or `a || b`,
    /// which evaluates it only if `a` is `false` (TYPE_SYSTEM.md §6.4): a
    /// branch, with the result in a local that both paths assign.
    fn short_circuit(
        &mut self,
        op: ast::BinaryOp,
        left: ir::Operand,
        right: &ast::Expr,
    ) -> ir::Operand {
        let result = self.new_local(ir::Ty::Bool);
        self.emit(ir::Inst::Assign(result, ir::Value::Use(left.clone())));
        let evaluate = self.new_block();
        let end = self.new_block();
        if op == ast::BinaryOp::And {
            self.branch(left, evaluate, end);
        } else {
            self.branch(left, end, evaluate);
        }
        self.switch_to(evaluate);
        let right = self.expr(right);
        self.emit(ir::Inst::Assign(result, ir::Value::Use(right)));
        self.terminate(ir::Terminator::Goto(end));
        self.switch_to(end);
        ir::Operand::Local(result)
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
            (B::Div | B::Rem, ir::Ty::Int(int)) => {
                self.check_division(op, &left, &right, int, span);
                self.assign(ir::Value::Binary(operation(op), left, right), ty)
            }
            (B::Shl | B::Shr, ir::Ty::Int(int)) => {
                self.check_shift(&right, int, span);
                self.assign(ir::Value::Binary(operation(op), left, right), ty)
            }
            // Floating-point arithmetic and bitwise operators never trap.
            (B::Add | B::Sub | B::Mul | B::Div | B::Rem | B::BitAnd | B::BitOr | B::BitXor, _) => {
                self.assign(ir::Value::Binary(operation(op), left, right), ty)
            }
            // Comparisons of numbers and characters, and equality of every
            // type but `()`, strings included (TYPE_SYSTEM.md §6.3).
            (B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge, _) => {
                self.assign(ir::Value::Binary(operation(op), left, right), ir::Ty::Bool)
            }
            (B::And | B::Or, _) => panic!("`&&` and `||` are branches, not operations"),
            _ => panic!("`{}` applied to `{ty}` in a checked program", op.as_str()),
        }
    }

    /// The checks of an integer division or remainder: by zero, and of the
    /// signed minimum by -1, whose quotient overflows (TYPE_SYSTEM.md
    /// §6.1). A constant operand that rules a check out spares it.
    fn check_division(
        &mut self,
        op: ast::BinaryOp,
        left: &ir::Operand,
        right: &ir::Operand,
        int: ir::IntTy,
        span: Span,
    ) {
        let int_const = |value| ir::Operand::Const(ir::Const::Int(value, int));
        if integer(right).is_none_or(|divisor| divisor == 0) {
            let zero = self.assign(
                ir::Value::Binary(ir::BinaryOp::Eq, right.clone(), int_const(0)),
                ir::Ty::Bool,
            );
            let trap = if op == ast::BinaryOp::Div {
                ir::Trap::DivisionByZero
            } else {
                ir::Trap::RemainderByZero
            };
            self.trap_if(zero, trap, span);
        }
        if int.is_signed()
            && integer(right).is_none_or(|divisor| divisor == -1)
            && integer(left).is_none_or(|dividend| dividend == int.min())
        {
            let min = self.assign(
                ir::Value::Binary(ir::BinaryOp::Eq, left.clone(), int_const(int.min())),
                ir::Ty::Bool,
            );
            let minus_one = self.assign(
                ir::Value::Binary(ir::BinaryOp::Eq, right.clone(), int_const(-1)),
                ir::Ty::Bool,
            );
            let overflows = self.assign(
                ir::Value::Binary(ir::BinaryOp::BitAnd, min, minus_one),
                ir::Ty::Bool,
            );
            self.trap_if(overflows, ir::Trap::IntegerOverflow, span);
        }
    }

    /// The check of a shift amount, which must be at least 0 and smaller
    /// than the width of the type (TYPE_SYSTEM.md §6.2). A constant amount
    /// in range spares it.
    fn check_shift(&mut self, amount: &ir::Operand, int: ir::IntTy, span: Span) {
        let bits = i128::from(int.bits());
        if integer(amount).is_some_and(|amount| (0..bits).contains(&amount)) {
            return;
        }
        let int_const = |value| ir::Operand::Const(ir::Const::Int(value, int));
        let negative = int.is_signed().then(|| {
            self.assign(
                ir::Value::Binary(ir::BinaryOp::Lt, amount.clone(), int_const(0)),
                ir::Ty::Bool,
            )
        });
        let too_large = self.assign(
            ir::Value::Binary(ir::BinaryOp::Ge, amount.clone(), int_const(bits)),
            ir::Ty::Bool,
        );
        let out_of_range = match negative {
            Some(negative) => self.assign(
                ir::Value::Binary(ir::BinaryOp::BitOr, negative, too_large),
                ir::Ty::Bool,
            ),
            None => too_large,
        };
        self.trap_if(out_of_range, ir::Trap::ShiftOutOfRange, span);
    }
}

/// The value of an integer constant.
fn integer(operand: &ir::Operand) -> Option<i128> {
    match operand {
        ir::Operand::Const(ir::Const::Int(value, _)) => Some(*value),
        _ => None,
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
