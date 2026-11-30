//! Operators (TYPE_SYSTEM.md §6, ADR-0032).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::Span;

use crate::{Analyzer, Type};

/// The operators of one precedence level, which share their typing rules.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    /// `*` `/` `%` `+` `-`: numeric operands of one type, which is the result.
    Arithmetic,
    /// `&` `^` `|`: integer operands of one type, which is the result.
    Bitwise,
    /// `<<` `>>`: a value and a shift amount of one integer type, which is
    /// the result.
    Shift,
    /// `==` `!=` `<` `<=` `>` `>=`: two operands of one type; the result is
    /// `bool`.
    Comparison,
    /// `&&` `||`: `bool` operands and result.
    Logical,
}

impl Level {
    fn of(op: ast::BinaryOp) -> Level {
        use ast::BinaryOp as B;
        match op {
            B::Mul | B::Div | B::Rem | B::Add | B::Sub => Level::Arithmetic,
            B::BitAnd | B::BitXor | B::BitOr => Level::Bitwise,
            B::Shl | B::Shr => Level::Shift,
            B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge => Level::Comparison,
            B::And | B::Or => Level::Logical,
        }
    }

    /// Returns `true` if `op`, an operator of this level, applies to `ty`.
    fn accepts(self, op: ast::BinaryOp, ty: Type) -> bool {
        match self {
            Level::Arithmetic => ty.is_integer() || ty.is_float(),
            // Not `bool`: logical operators are `&&`, `||` and `!`.
            Level::Bitwise | Level::Shift => ty.is_integer(),
            // Strings are equal or not; whether they are ordered is
            // unresolved (TYPE_SYSTEM.md §12).
            Level::Comparison if matches!(op, ast::BinaryOp::Eq | ast::BinaryOp::Ne) => {
                ty.is_integer()
                    || ty.is_float()
                    || matches!(ty, Type::Bool | Type::Char | Type::String)
            }
            Level::Comparison => ty.is_integer() || ty.is_float() || ty == Type::Char,
            Level::Logical => ty == Type::Bool,
        }
    }

    /// Returns `true` if an operand type is the result type, so that the
    /// chain's expected type is also its operands' expected type.
    fn passes_expectation(self) -> bool {
        matches!(self, Level::Arithmetic | Level::Bitwise | Level::Shift)
    }
}

impl<'a> Analyzer<'a> {
    /// A chain of binary operators of one precedence level: `first`, then
    /// each operator with its right operand, applied from the left
    /// (ADR-0028).
    pub(crate) fn binary(
        &mut self,
        first: &'a ast::Expr,
        rest: &'a [ast::BinaryOperand],
        expected: Option<Type>,
    ) -> Type {
        let Some(head) = rest.first() else {
            return self.expr(first, expected);
        };
        let level = Level::of(head.op);
        let operands = || std::iter::once(first).chain(rest.iter().map(|pair| &pair.operand));
        if level == Level::Logical {
            // Every operand is checked, although evaluation may skip the
            // right one (TYPE_SYSTEM.md §6.4).
            for operand in operands() {
                let ty = self.expr(operand, Some(Type::Bool));
                self.require(Type::Bool, ty, operand.span, None);
            }
            return Type::Bool;
        }
        // The operands that have a type of their own are checked first, in
        // source order; the first of their types is the operand type.
        let mut anchor: Option<(Type, Span, usize)> = None;
        for (index, operand) in operands()
            .enumerate()
            .filter(|(_, operand)| !is_adaptive(operand))
        {
            let ty = self.expr(operand, None);
            anchor.get_or_insert((ty, operand.span, index));
        }
        let ty = match anchor {
            Some((ty, ..)) => ty,
            None => expected
                .filter(|&ty| level.passes_expectation() && level.accepts(head.op, ty))
                .unwrap_or_else(|| default_type(first)),
        };
        // An operator that does not apply to the operand type is the one
        // problem reported; the operands are still typed.
        let valid = ty == Type::Error || level.accepts(head.op, ty);
        // A comparison is `bool` whatever its operands are (ADR-0034).
        let result = |ty| {
            if level == Level::Comparison {
                Type::Bool
            } else {
                ty
            }
        };
        if !valid {
            // The operator next to the operand that gave the type.
            let pair = match anchor {
                Some((.., index)) if index > 0 => &rest[index - 1],
                _ => head,
            };
            self.invalid_operands(pair.op, pair.op_span, ty);
        }
        for operand in operands().filter(|operand| is_adaptive(operand)) {
            self.expr(operand, valid.then_some(ty));
        }
        if !valid {
            return result(Type::Error);
        }
        // Every operand has the operand type.
        for operand in operands() {
            let found = self.types[operand.id.index()].unwrap_or(Type::Error);
            let reason = anchor.map(|(_, span, _)| (span, "the operand type comes from here"));
            self.require(ty, found, operand.span, reason);
        }
        result(ty)
    }

    /// A prefix operator: `-` applies to signed integers and floating-point
    /// numbers, `~` to integers and `!` to `bool` (TYPE_SYSTEM.md §6). The
    /// result has the operand's type.
    pub(crate) fn unary(
        &mut self,
        op: ast::UnaryOp,
        operand: &'a ast::Expr,
        expected: Option<Type>,
        span: Span,
    ) -> Type {
        let operand_expected = match op {
            ast::UnaryOp::Neg | ast::UnaryOp::BitNot => expected,
            ast::UnaryOp::Not => Some(Type::Bool),
        };
        let ty = self.expr(operand, operand_expected);
        let valid = match op {
            ast::UnaryOp::Neg => ty.is_signed() || ty.is_float(),
            ast::UnaryOp::BitNot => ty.is_integer(),
            ast::UnaryOp::Not => ty == Type::Bool,
        };
        if ty == Type::Error || valid {
            return ty;
        }
        self.invalid_operand(op, span, ty);
        Type::Error
    }

    /// Reports a prefix operator, at the start of `span`, applied to `ty`.
    pub(crate) fn invalid_operand(&mut self, op: ast::UnaryOp, span: Span, ty: Type) {
        let operator = Span::new(span.file, span.start, span.start + 1);
        self.diagnostics.push(
            Diagnostic::error(format!(
                "operator `{}` cannot be applied to `{ty}`",
                op.as_str()
            ))
            .with_code(codes::INVALID_OPERAND)
            .with_primary(operator, format!("not defined for `{ty}`")),
        );
    }

    /// `operand as T`: an explicit conversion (TYPE_SYSTEM.md §7). The
    /// operand has no expected type, so a literal has its default type; the
    /// conversion has the type `T` even if it is not allowed, since what
    /// uses it expects `T` (ADR-0034).
    pub(crate) fn cast(&mut self, operand: &'a ast::Expr, target: &ast::Type) -> Type {
        let from = self.expr(operand, None);
        let to = self.ty(target);
        if from != Type::Error && to != Type::Error && !convertible(from, to) {
            let mut diagnostic =
                Diagnostic::error(format!("cannot convert `{from}` to `{to}` with `as`"))
                    .with_code(codes::INVALID_CONVERSION)
                    .with_primary(operand.span.to(target.span), "conversion not allowed");
            let note = if from.is_integer() && to == Type::Char {
                Some(
                    "not every integer is a Unicode scalar value, so integers do not convert to `char`",
                )
            } else if from == Type::Bool || to == Type::Bool {
                Some("`bool` converts to no other type, and no other type converts to `bool`")
            } else if from == Type::String || to == Type::String {
                Some("no type converts to or from `string`")
            } else {
                None
            };
            if let Some(note) = note {
                diagnostic = diagnostic.with_note(note);
            }
            self.diagnostics.push(diagnostic);
        }
        to
    }

    fn invalid_operands(&mut self, op: ast::BinaryOp, span: Span, ty: Type) {
        self.diagnostics.push(
            Diagnostic::error(format!(
                "operator `{}` cannot be applied to `{ty}`",
                op.as_str()
            ))
            .with_code(codes::INVALID_OPERANDS)
            .with_primary(span, format!("not defined for `{ty}`")),
        );
    }
}

/// Returns the operator that a compound assignment applies, such as `+`
/// for `+=`; `None` for `=`.
pub(crate) fn compound(op: ast::AssignOp) -> Option<ast::BinaryOp> {
    use ast::{AssignOp as A, BinaryOp as B};
    Some(match op {
        A::Assign => return None,
        A::Add => B::Add,
        A::Sub => B::Sub,
        A::Mul => B::Mul,
        A::Div => B::Div,
        A::Rem => B::Rem,
        A::BitAnd => B::BitAnd,
        A::BitOr => B::BitOr,
        A::BitXor => B::BitXor,
        A::Shl => B::Shl,
        A::Shr => B::Shr,
    })
}

/// Returns `true` if the binary operator `op` applies to operands of type
/// `ty`.
pub(crate) fn applies(op: ast::BinaryOp, ty: Type) -> bool {
    Level::of(op).accepts(op, ty)
}

/// Returns `true` if `as` converts `from` to `to` (TYPE_SYSTEM.md §7).
pub(crate) fn convertible(from: Type, to: Type) -> bool {
    from == to
        || (from.is_integer() && to.is_integer())
        // Rounded to the nearest representable value, ties to even.
        || (from.is_integer() && to.is_float())
        // Truncated toward zero; NaN and values out of range trap.
        || (from.is_float() && to.is_integer())
        // `f32` to `f64` is exact; `f64` to `f32` rounds to nearest, and
        // values beyond its range become infinities.
        || (from.is_float() && to.is_float())
        // The scalar value; one that does not fit traps.
        || (from == Type::Char && to.is_integer())
}

/// Returns `true` if the type of `expr` comes from its context (ADR-0032):
/// a numeric literal, a prefix `-` or `~` applied to such an expression, a
/// parenthesized one, or an arithmetic chain all of whose operands are such.
pub(crate) fn is_adaptive(expr: &ast::Expr) -> bool {
    match &expr.kind {
        ast::ExprKind::Literal(ast::Literal::Int { .. } | ast::Literal::Float(_)) => true,
        ast::ExprKind::Paren(inner) => is_adaptive(inner),
        ast::ExprKind::Unary {
            op: ast::UnaryOp::Neg | ast::UnaryOp::BitNot,
            operand,
        } => is_adaptive(operand),
        ast::ExprKind::Binary { first, rest } => {
            rest.first()
                .is_some_and(|pair| Level::of(pair.op).passes_expectation())
                && is_adaptive(first)
                && rest.iter().all(|pair| is_adaptive(&pair.operand))
        }
        _ => false,
    }
}

/// The default type of an adaptive expression: that of its first literal.
fn default_type(expr: &ast::Expr) -> Type {
    match &expr.kind {
        ast::ExprKind::Literal(ast::Literal::Float(_)) => Type::F64,
        ast::ExprKind::Paren(inner) | ast::ExprKind::Unary { operand: inner, .. } => {
            default_type(inner)
        }
        ast::ExprKind::Binary { first, .. } => default_type(first),
        _ => Type::I64,
    }
}
