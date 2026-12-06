//! Expressions. Each lowers to an operand that holds its value: a
//! constant, or a local that the instructions before it assign.

use pinguer_ast as ast;
use pinguer_ir as ir;
use pinguer_semantic::{Builtin, SymbolKind};

use crate::function::{Binding, Builder};
use crate::{constant, symbol};

impl Builder<'_> {
    /// Lowers `expr` and returns its value; `()` for an expression of type
    /// `()`.
    pub(crate) fn expr(&mut self, expr: &ast::Expr) -> ir::Operand {
        match &expr.kind {
            ast::ExprKind::Literal(literal) => {
                ir::Operand::Const(literal_const(literal, self.cx.type_of(expr.id), false))
            }
            ast::ExprKind::Name(_) => self.name(expr),
            ast::ExprKind::Paren(inner) => self.expr(inner),
            ast::ExprKind::Call { callee, args } => self.call(callee, args),
            ast::ExprKind::Unary { op, operand } => self.unary(expr, *op, operand),
            ast::ExprKind::Binary { first, rest } => self.chain(first, rest),
            ast::ExprKind::Cast { operand, .. } => self.cast(expr, operand),
            ast::ExprKind::Member { .. } => panic!("a module member used as a value"),
            ast::ExprKind::Error => panic!("an error node in a checked program"),
        }
    }

    /// A name: the value of a constant, or of a local binding.
    fn name(&mut self, expr: &ast::Expr) -> ir::Operand {
        let id = symbol(self.cx.analysis, expr.id);
        let symbol = self.cx.analysis.symbol(id);
        match symbol.kind {
            SymbolKind::Const => {
                let value = symbol
                    .value
                    .as_ref()
                    .expect("a constant of a checked program has a value");
                ir::Operand::Const(constant(value, crate::ty(symbol.ty)))
            }
            SymbolKind::Let | SymbolKind::Var | SymbolKind::Param => match self.bindings.get(&id) {
                Some(Binding::Local(local)) => ir::Operand::Local(*local),
                Some(Binding::Unit) => ir::Operand::Const(ir::Const::Unit),
                None => panic!("the binding `{}` is used before it is lowered", symbol.name),
            },
            SymbolKind::Function | SymbolKind::Module(_) | SymbolKind::Builtin(_) => {
                panic!("`{}` used as a value", symbol.name)
            }
        }
    }

    /// A call of a function of the file, or of `io.print` or `io.println`.
    fn call(&mut self, callee: &ast::Expr, args: &[ast::Expr]) -> ir::Operand {
        let id = symbol(self.cx.analysis, callee.id);
        let symbol = self.cx.analysis.symbol(id);
        match symbol.kind {
            SymbolKind::Builtin(builtin) => {
                for arg in args {
                    let value = self.expr(arg);
                    self.emit(ir::Inst::Print(value));
                }
                if builtin == Builtin::Println {
                    self.emit(ir::Inst::PrintNewline);
                }
                ir::Operand::Const(ir::Const::Unit)
            }
            SymbolKind::Function => {
                let ret = crate::ty(symbol.ty);
                let func = self.cx.function(id);
                let mut values = Vec::with_capacity(args.len());
                for arg in args {
                    let value = self.expr(arg);
                    // An argument of type `()` is evaluated, but there is
                    // no value to pass.
                    if value != ir::Operand::Const(ir::Const::Unit) {
                        values.push(value);
                    }
                }
                let dest = (ret != ir::Ty::Unit).then(|| self.new_local(ret));
                self.emit(ir::Inst::Call {
                    dest,
                    func,
                    args: values,
                });
                dest.map_or(ir::Operand::Const(ir::Const::Unit), ir::Operand::Local)
            }
            _ => panic!("`{}` called, but it is not a function", symbol.name),
        }
    }

    /// A unary operation. The negation of an integer literal is the
    /// negative literal, as semantic analysis typed it.
    fn unary(&mut self, expr: &ast::Expr, op: ast::UnaryOp, operand: &ast::Expr) -> ir::Operand {
        let ty = self.cx.type_of(expr.id);
        if op == ast::UnaryOp::Neg
            && let ast::ExprKind::Literal(
                literal @ (ast::Literal::Int { .. } | ast::Literal::Float(_)),
            ) = &operand.kind
        {
            return ir::Operand::Const(literal_const(literal, ty, true));
        }
        let value = self.expr(operand);
        let op = match op {
            ast::UnaryOp::Neg => {
                // Only the signed minimum overflows.
                if let ir::Ty::Int(int) = ty {
                    let min = ir::Operand::Const(ir::Const::Int(int.min(), int));
                    let overflows = self.assign(
                        ir::Value::Binary(ir::BinaryOp::Eq, value.clone(), min),
                        ir::Ty::Bool,
                    );
                    self.trap_if(overflows, ir::Trap::IntegerOverflow, expr.span);
                }
                ir::UnaryOp::Neg
            }
            ast::UnaryOp::Not => ir::UnaryOp::Not,
            ast::UnaryOp::BitNot => ir::UnaryOp::BitNot,
        };
        self.assign(ir::Value::Unary(op, value), ty)
    }
}

/// The constant of a literal of type `ty`, negated if `negative`.
fn literal_const(literal: &ast::Literal, ty: ir::Ty, negative: bool) -> ir::Const {
    match (literal, ty) {
        (ast::Literal::Unit, ir::Ty::Unit) => ir::Const::Unit,
        (ast::Literal::Int { value, .. }, ir::Ty::Int(int)) => {
            let value = value
                .and_then(|value| i128::try_from(value.get()).ok())
                .expect("a checked integer literal fits its type");
            ir::Const::Int(if negative { -value } else { value }, int)
        }
        // Parsed at its type, so that it is rounded once; negation is
        // exact.
        (ast::Literal::Float(digits), ir::Ty::F32) => {
            let value: f32 = digits.parse().expect("a float literal parses");
            ir::Const::F32((if negative { -value } else { value }).to_bits())
        }
        (ast::Literal::Float(digits), ir::Ty::F64) => {
            let value: f64 = digits.parse().expect("a float literal parses");
            ir::Const::F64((if negative { -value } else { value }).to_bits())
        }
        (ast::Literal::String(text), _) => ir::Const::Str(text.as_ref().into()),
        (ast::Literal::Char(c), _) => ir::Const::Char(*c),
        (ast::Literal::Bool(b), _) => ir::Const::Bool(*b),
        _ => panic!("a literal of type `{ty}`"),
    }
}
