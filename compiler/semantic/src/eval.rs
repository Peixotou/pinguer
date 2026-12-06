//! Constant evaluation (ADR-0033).

use std::sync::Arc;

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::Span;

use crate::{Analyzer, SymbolKind, Type};

/// What the condition of a loop says about whether the loop can complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoopCondition {
    /// A constant expression with the value `true`: the loop completes
    /// only through a `break`.
    Endless,
    /// Any other condition without an error.
    Ordinary,
    /// A condition in which an error was reported, or a constant without
    /// a value because of an error: whether the loop can complete is
    /// unknown.
    Erroneous,
}

/// A constant subexpression of a function body to evaluate, found by
/// [`Analyzer::fold_certain`].
enum Pending<'e> {
    /// A place kept for the leading operands of a chain, which were not
    /// constant.
    Nothing,
    /// An expression.
    Expr(&'e ast::Expr),
    /// The leading constant operands of a chain, with their operators.
    Prefix(&'e ast::Expr, &'e [ast::BinaryOperand]),
}

/// The value of a constant expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// The unit value, written `()`.
    Unit,
    /// A `bool`.
    Bool(bool),
    /// An integer, within the range of the type of its expression.
    Int(i128),
    /// An `f32`.
    F32(f32),
    /// An `f64`.
    F64(f64),
    /// A `char`.
    Char(char),
    /// A `string`. References to the same constant share its immutable text
    /// so that aliases do not copy the literal's bytes.
    String(Arc<str>),
}

impl Analyzer<'_> {
    /// Evaluates the initializer of a constant of type `ty`. There is no
    /// value if the initializer does not have that type, which has been
    /// reported.
    pub(crate) fn constant_value(&mut self, binding: &ast::Binding, ty: Type) -> Option<Value> {
        if self.types[binding.value.id.index()] != Some(ty) {
            return None;
        }
        self.eval(&binding.value)
    }

    /// Evaluates a typed expression with the run-time semantics of its
    /// operations, and reports the first operation that traps. Evaluation
    /// stops there, as it would at run time. Returns `None` if the
    /// expression traps, has an error or is not constant.
    fn eval(&mut self, expr: &ast::Expr) -> Option<Value> {
        let ty = self.types[expr.id.index()].filter(|&ty| ty != Type::Error)?;
        match &expr.kind {
            ast::ExprKind::Literal(literal) => literal_value(literal, ty, false),
            ast::ExprKind::Name(_) => {
                let symbol = &self.symbols[self.symbol_of[expr.id.index()]?.index()];
                if symbol.kind == SymbolKind::Const {
                    symbol.value.clone()
                } else {
                    None
                }
            }
            ast::ExprKind::Paren(inner) => self.eval(inner),
            ast::ExprKind::Unary { op, operand } => {
                if let (ast::UnaryOp::Neg, ast::ExprKind::Literal(literal)) = (op, &operand.kind)
                    && matches!(literal, ast::Literal::Int { .. })
                {
                    return literal_value(literal, ty, true);
                }
                let value = self.eval(operand)?;
                let operator = Span::new(expr.span.file, expr.span.start, expr.span.start + 1);
                self.unary_value(*op, value, ty, operator)
            }
            ast::ExprKind::Binary { first, rest } => self.chain(first, rest),
            ast::ExprKind::Cast { operand, .. } => {
                let from = self.types[operand.id.index()]?;
                if !crate::ops::convertible(from, ty) {
                    return None;
                }
                let value = self.eval(operand)?;
                self.convert(value, ty, expr.span)
            }
            ast::ExprKind::Call { .. } | ast::ExprKind::Member { .. } | ast::ExprKind::Error => {
                None
            }
        }
    }

    /// Evaluates the constant subexpressions of `expr`, an expression of a
    /// function body, if it is certain to execute whenever the function
    /// runs, and reports those that would trap (ADR-0033,
    /// METAPROGRAMMING.md §1). An operation that is not certain to execute
    /// is not reported: it still traps at run time if it executes. Nor is
    /// anything after an operation certain to trap, which ends the run.
    ///
    /// The subexpressions are found first and evaluated afterwards, in the
    /// order in which they execute, so that the first trap reported is the
    /// first that would happen.
    pub(crate) fn fold_certain(&mut self, expr: &ast::Expr) {
        if !self.certain || self.reach == crate::body::Flow::Ends || self.returned || self.trapped {
            return;
        }
        let mut pending = Vec::new();
        if self.fold(expr, &mut pending) {
            pending.push(Pending::Expr(expr));
        }
        for item in pending {
            match item {
                Pending::Nothing => {}
                Pending::Expr(expr) => self.folded(|analyzer| analyzer.eval(expr)),
                Pending::Prefix(first, rest) => self.prefix(first, rest),
            }
        }
    }

    /// Evaluates the leading constant operands of a chain. If they have a
    /// type error, the chain has no value, but its operands may still
    /// trap: they are evaluated one by one, or only the first one of `&&`
    /// and `||`, whose right operands may not execute.
    fn prefix(&mut self, first: &ast::Expr, rest: &[ast::BinaryOperand]) {
        if self.well_typed(first, rest) {
            self.folded(|analyzer| analyzer.chain(first, rest));
            return;
        }
        self.folded(|analyzer| analyzer.eval(first));
        if !rest
            .iter()
            .any(|pair| matches!(pair.op, ast::BinaryOp::And | ast::BinaryOp::Or))
        {
            for pair in rest {
                self.folded(|analyzer| analyzer.eval(&pair.operand));
            }
        }
    }

    /// Evaluates with `evaluate` a constant subexpression certain to
    /// execute, unless an operation certain to trap comes before it, and
    /// records whether it traps.
    fn folded<T>(&mut self, evaluate: impl FnOnce(&mut Self) -> T) {
        if self.trapped {
            return;
        }
        let traps = self.traps;
        evaluate(self);
        self.trapped = self.traps != traps;
    }

    /// Returns `true` if `expr` is a constant expression. If it is not, its
    /// largest constant subexpressions that execute whenever it does are
    /// added to `pending`, in the order in which they execute.
    ///
    /// In a chain, which folds from the left (ADR-0028), the constant
    /// operands that lead it are one such subexpression together with
    /// their operators: `1 / 0 * a` is `(1 / 0) * a`. In a chain of `&&` or
    /// `||`, only those leading operands can execute whenever the chain
    /// does, and they are evaluated as at run time, which decides whether
    /// each right operand among them executes; the operands after them do
    /// not always execute. The walk only reads the analysis, so its cost is
    /// linear in the size of the expression.
    fn fold<'e>(&self, expr: &'e ast::Expr, pending: &mut Vec<Pending<'e>>) -> bool {
        match &expr.kind {
            ast::ExprKind::Literal(_) | ast::ExprKind::Name(_) => self.is_constant(expr),
            ast::ExprKind::Paren(inner)
            | ast::ExprKind::Unary { operand: inner, .. }
            | ast::ExprKind::Cast { operand: inner, .. } => self.fold(inner, pending),
            ast::ExprKind::Binary { first, rest } => {
                let logical = rest
                    .first()
                    .is_some_and(|pair| matches!(pair.op, ast::BinaryOp::And | ast::BinaryOp::Or));
                let operands =
                    || std::iter::once(&**first).chain(rest.iter().map(|pair| &pair.operand));
                // The place of the leading constant operands, which execute
                // before anything that the later operands add.
                let slot = pending.len();
                pending.push(Pending::Nothing);
                let mut leading = 0;
                for (index, operand) in operands().enumerate() {
                    let constant = if logical && index > 0 {
                        // A right operand, which only a constant prefix can
                        // make certain to execute.
                        index == leading && self.is_constant(operand)
                    } else {
                        self.fold(operand, pending)
                    };
                    if constant && index == leading {
                        leading += 1;
                    } else if constant {
                        pending.push(Pending::Expr(operand));
                    } else if logical {
                        break;
                    }
                }
                if leading == rest.len() + 1 {
                    pending.truncate(slot);
                    if self.well_typed(first, rest) {
                        return true;
                    }
                    // A chain with an error has no value, but its operands
                    // may still trap.
                    if logical {
                        pending.push(Pending::Expr(first));
                    } else {
                        pending.extend(operands().map(Pending::Expr));
                    }
                    return false;
                }
                pending[slot] = match leading {
                    0 => Pending::Nothing,
                    1 => Pending::Expr(first),
                    _ => Pending::Prefix(first, &rest[..leading - 1]),
                };
                false
            }
            ast::ExprKind::Call { args, .. } => {
                for arg in args {
                    if self.fold(arg, pending) {
                        pending.push(Pending::Expr(arg));
                    }
                }
                false
            }
            ast::ExprKind::Member { .. } | ast::ExprKind::Error => false,
        }
    }

    /// Returns `true` if every operand of a chain has the type of the
    /// first one and every operator applies to it; otherwise the chain has
    /// an error, which has been reported.
    fn well_typed(&self, first: &ast::Expr, rest: &[ast::BinaryOperand]) -> bool {
        let Some(ty) = self.types[first.id.index()] else {
            return false;
        };
        rest.iter().all(|pair| {
            self.types[pair.operand.id.index()] == Some(ty) && crate::ops::applies(pair.op, ty)
        })
    }

    /// Returns `true` if `expr` is a constant expression: literals and
    /// constants, combined with operators and `as`.
    fn is_constant(&self, expr: &ast::Expr) -> bool {
        match &expr.kind {
            ast::ExprKind::Literal(_) => true,
            ast::ExprKind::Name(_) => self.symbol_of[expr.id.index()]
                .is_some_and(|id| self.symbols[id.index()].kind == SymbolKind::Const),
            ast::ExprKind::Paren(inner)
            | ast::ExprKind::Unary { operand: inner, .. }
            | ast::ExprKind::Cast { operand: inner, .. } => self.is_constant(inner),
            ast::ExprKind::Binary { first, rest } => {
                self.is_constant(first) && rest.iter().all(|pair| self.is_constant(&pair.operand))
            }
            ast::ExprKind::Call { .. } | ast::ExprKind::Member { .. } | ast::ExprKind::Error => {
                false
            }
        }
    }

    /// A chain of operators of one precedence level, folded from the left
    /// (ADR-0028). Every operand has the operand type, and the operators
    /// apply to it, or the chain has an error that has been reported: a
    /// comparison has the type `bool` even then (ADR-0034), but no value.
    fn chain(&mut self, first: &ast::Expr, rest: &[ast::BinaryOperand]) -> Option<Value> {
        let ty = self.types[first.id.index()]?;
        if !self.well_typed(first, rest) {
            return None;
        }
        let mut value = self.eval(first)?;
        for pair in rest {
            // `&&` and `||` evaluate their right operand only when the left
            // one does not decide the result (TYPE_SYSTEM.md §6.4).
            if let (ast::BinaryOp::And | ast::BinaryOp::Or, Value::Bool(left)) = (pair.op, &value)
                && *left == (pair.op == ast::BinaryOp::Or)
            {
                continue;
            }
            let right = self.eval(&pair.operand)?;
            value = self.binary_value(pair.op, value, right, ty, pair.op_span)?;
        }
        Some(value)
    }

    fn unary_value(
        &mut self,
        op: ast::UnaryOp,
        value: Value,
        ty: Type,
        operator: Span,
    ) -> Option<Value> {
        match (op, value) {
            (ast::UnaryOp::Neg, Value::Int(a)) => {
                let result = -a;
                if fits(result, ty) {
                    return Some(Value::Int(result));
                }
                self.overflow(format!("the negation of `{a}`"), ty, operator, None);
                None
            }
            (ast::UnaryOp::BitNot, Value::Int(a)) => Some(Value::Int(wrap(!a, ty))),
            (ast::UnaryOp::Not, Value::Bool(b)) => Some(Value::Bool(!b)),
            (ast::UnaryOp::Neg, Value::F32(a)) => Some(Value::F32(-a)),
            (ast::UnaryOp::Neg, Value::F64(a)) => Some(Value::F64(-a)),
            _ => None,
        }
    }

    /// Applies a binary operator to the values of two operands of type
    /// `ty`, reporting a trap at `operator`.
    fn binary_value(
        &mut self,
        op: ast::BinaryOp,
        left: Value,
        right: Value,
        ty: Type,
        operator: Span,
    ) -> Option<Value> {
        use ast::BinaryOp as B;
        if matches!(op, B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge) {
            return match (left, right) {
                (Value::Int(a), Value::Int(b)) => compare(op, a, b),
                (Value::F32(a), Value::F32(b)) => compare(op, a, b),
                (Value::F64(a), Value::F64(b)) => compare(op, a, b),
                (Value::Bool(a), Value::Bool(b)) => compare(op, a, b),
                (Value::Char(a), Value::Char(b)) => compare(op, a, b),
                (Value::String(a), Value::String(b)) => compare(op, a, b),
                _ => None,
            }
            .map(Value::Bool);
        }
        match (left, right) {
            (Value::Bool(a), Value::Bool(b)) if op == B::And => Some(Value::Bool(a && b)),
            (Value::Bool(a), Value::Bool(b)) if op == B::Or => Some(Value::Bool(a || b)),
            (Value::Int(a), Value::Int(b)) => self.integer(op, a, b, ty, operator),
            (Value::F32(a), Value::F32(b)) => float(op, a, b).map(Value::F32),
            (Value::F64(a), Value::F64(b)) => float(op, a, b).map(Value::F64),
            _ => None,
        }
    }

    /// An integer operation, checked against the range of `ty`
    /// (TYPE_SYSTEM.md §6.1). The operands are values of a type of at most
    /// 64 bits, so only a product can exceed the range of `i128`.
    fn integer(
        &mut self,
        op: ast::BinaryOp,
        a: i128,
        b: i128,
        ty: Type,
        operator: Span,
    ) -> Option<Value> {
        use ast::BinaryOp as B;
        let mut note = None;
        let result = match op {
            B::Add => a.checked_add(b),
            B::Sub => a.checked_sub(b),
            B::Mul => a.checked_mul(b),
            B::Div | B::Rem if b == 0 => {
                let what = if op == B::Div {
                    "division"
                } else {
                    "remainder"
                };
                self.trap(
                    Diagnostic::error(format!("{what} by zero"))
                        .with_code(codes::DIVISION_BY_ZERO)
                        .with_primary(operator, format!("`{a} {} 0` traps", op.as_str())),
                );
                return None;
            }
            // The signed minimum divided by -1 is one more than the maximum;
            // `%` traps in the same case (TYPE_SYSTEM.md §6.1).
            B::Div | B::Rem if b == -1 && ty.range().is_some_and(|(min, _)| a == min) => {
                if op == B::Rem {
                    note = Some("`%` traps where `/` overflows");
                }
                None
            }
            // Truncated toward zero; the remainder has the sign of the
            // dividend.
            B::Div => a.checked_div(b),
            B::Rem => a.checked_rem(b),
            // In two's complement, as the values of signed types are held,
            // the bits of a result fit the type of the operands.
            B::BitAnd => Some(a & b),
            B::BitOr => Some(a | b),
            B::BitXor => Some(a ^ b),
            B::Shl | B::Shr => return self.shift(op, a, b, ty, operator),
            _ => return None,
        };
        match result.filter(|&value| fits(value, ty)) {
            Some(value) => Some(Value::Int(value)),
            None => {
                let operation = format!("`{a} {} {b}`", op.as_str());
                self.overflow(operation, ty, operator, note);
                None
            }
        }
    }

    /// A shift by an amount from 0 to the width of `ty` less one
    /// (TYPE_SYSTEM.md §6.2). `<<` loses the bits shifted out of the type
    /// without trapping; `>>` of an `i128` is arithmetic, which is the shift
    /// of signed types, and on the non-negative values of unsigned types it
    /// is the logical shift.
    fn shift(
        &mut self,
        op: ast::BinaryOp,
        a: i128,
        b: i128,
        ty: Type,
        operator: Span,
    ) -> Option<Value> {
        let bits = ty.bits()?;
        let Some(amount) = u32::try_from(b).ok().filter(|&amount| amount < bits) else {
            self.trap(
                Diagnostic::error(format!("shift amount {b} is out of range for `{ty}`"))
                    .with_code(codes::SHIFT_OUT_OF_RANGE)
                    .with_primary(operator, format!("`{a} {} {b}` traps", op.as_str()))
                    .with_note(format!("a `{ty}` can be shifted by 0 to {} bits", bits - 1)),
            );
            return None;
        };
        Some(Value::Int(if op == ast::BinaryOp::Shl {
            wrap(a << amount, ty)
        } else {
            a >> amount
        }))
    }

    /// A conversion with `as` of a value to the type `to` (TYPE_SYSTEM.md
    /// §7). One that would trap is reported at the conversion.
    fn convert(&mut self, value: Value, to: Type, span: Span) -> Option<Value> {
        let (shown, note) = match value {
            Value::Int(a) if to.is_integer() => {
                if fits(a, to) {
                    return Some(Value::Int(a));
                }
                (a.to_string(), None)
            }
            // Rust's conversions of integers to floating-point types round
            // to nearest, ties to even.
            Value::Int(a) if to == Type::F32 => return Some(Value::F32(a as f32)),
            Value::Int(a) if to == Type::F64 => return Some(Value::F64(a as f64)),
            // Exact.
            Value::F32(a) if to == Type::F64 => return Some(Value::F64(f64::from(a))),
            // Rounded to nearest, ties to even; beyond the range of `f32`,
            // an infinity.
            Value::F64(a) if to == Type::F32 => return Some(Value::F32(a as f32)),
            Value::F32(a) if to.is_integer() => match truncate(f64::from(a), to) {
                Ok(value) => return Some(Value::Int(value)),
                Err(shown) => (shown, Some(TRUNCATION)),
            },
            Value::F64(a) if to.is_integer() => match truncate(a, to) {
                Ok(value) => return Some(Value::Int(value)),
                Err(shown) => (shown, Some(TRUNCATION)),
            },
            Value::Char(c) if to.is_integer() => {
                let scalar = i128::from(u32::from(c));
                if fits(scalar, to) {
                    return Some(Value::Int(scalar));
                }
                (format!("{c:?}"), None)
            }
            // A conversion of a type to itself.
            value => return Some(value),
        };
        let (min, max) = to.range().unwrap_or_default();
        let mut diagnostic = Diagnostic::error(format!("`{shown}` cannot be converted to `{to}`"))
            .with_code(codes::CONVERSION_OUT_OF_RANGE)
            .with_primary(span, format!("traps: `{to}` cannot represent the value"))
            .with_note(format!("`{to}` holds values from {min} to {max}"));
        if let Some(note) = note {
            diagnostic = diagnostic.with_note(note);
        }
        self.trap(diagnostic);
        None
    }

    fn overflow(&mut self, operation: String, ty: Type, operator: Span, note: Option<&str>) {
        let (min, max) = ty.range().unwrap_or_default();
        let mut diagnostic = Diagnostic::error(format!("integer overflow in {operation}"))
            .with_code(codes::ARITHMETIC_OVERFLOW)
            .with_primary(operator, format!("overflows `{ty}`"))
            .with_note(format!("`{ty}` holds values from {min} to {max}"));
        if let Some(note) = note {
            diagnostic = diagnostic.with_note(note);
        }
        self.trap(diagnostic);
    }

    /// Reports an operation that traps.
    fn trap(&mut self, diagnostic: Diagnostic) {
        if self.quiet {
            self.quiet_trap = true;
            return;
        }
        self.traps += 1;
        self.diagnostics.push(diagnostic);
    }

    /// Classifies the condition `cond` of a loop, which has been checked
    /// and folded, `errors` being the number of errors before that
    /// (LANGUAGE_SPECIFICATION.md §7, ADR-0035).
    pub(crate) fn loop_condition(&mut self, cond: &ast::Expr, errors: usize) -> LoopCondition {
        if self.diagnostics.error_count() > errors {
            return LoopCondition::Erroneous;
        }
        if !self.is_constant(cond) {
            return LoopCondition::Ordinary;
        }
        // Evaluated again without reporting its traps a second time.
        self.quiet = true;
        self.quiet_trap = false;
        let value = self.eval(cond);
        self.quiet = false;
        match value {
            Some(Value::Bool(true)) => LoopCondition::Endless,
            // A condition that traps at run time is not `true`.
            None if self.quiet_trap => LoopCondition::Ordinary,
            // Without a trap, a constant has no value only because of an
            // error, such as one of the constants it uses.
            None => LoopCondition::Erroneous,
            Some(_) => LoopCondition::Ordinary,
        }
    }
}

/// The value of a literal of type `ty`, negated if `negative`. An integer
/// literal out of range has been reported and has no value.
fn literal_value(literal: &ast::Literal, ty: Type, negative: bool) -> Option<Value> {
    Some(match literal {
        ast::Literal::Unit => Value::Unit,
        ast::Literal::Int { value, .. } => {
            let value = i128::try_from(value.as_ref()?.get()).ok()?;
            let value = if negative { -value } else { value };
            if !fits(value, ty) {
                return None;
            }
            Value::Int(value)
        }
        // Parsed directly at its type, so that it is rounded once; a
        // literal that rounds to infinity has been reported.
        ast::Literal::Float(digits) => match ty {
            Type::F32 => Value::F32(digits.parse().ok().filter(|v: &f32| v.is_finite())?),
            _ => Value::F64(digits.parse().ok().filter(|v: &f64| v.is_finite())?),
        },
        ast::Literal::String(text) => Value::String(Arc::from(&**text)),
        ast::Literal::Char(c) => Value::Char(*c),
        ast::Literal::Bool(b) => Value::Bool(*b),
    })
}

/// A comparison (TYPE_SYSTEM.md §6.3). Rust's comparisons of `f32` and
/// `f64` follow IEEE 754, and `char` compares scalar values. The type
/// checker allows ordering only for numbers and characters.
fn compare<T: PartialOrd>(op: ast::BinaryOp, a: T, b: T) -> Option<bool> {
    use ast::BinaryOp as B;
    Some(match op {
        B::Eq => a == b,
        B::Ne => a != b,
        B::Lt => a < b,
        B::Le => a <= b,
        B::Gt => a > b,
        B::Ge => a >= b,
        _ => return None,
    })
}

/// A floating-point operation: IEEE 754 arithmetic with rounding to
/// nearest, ties to even, which never traps; `%` is the remainder of
/// truncated division, with the sign of the dividend, as C `fmod`
/// (TYPE_SYSTEM.md §6.1). Rust's operators on `f32` and `f64` are these.
fn float<F>(op: ast::BinaryOp, a: F, b: F) -> Option<F>
where
    F: std::ops::Add<Output = F>
        + std::ops::Sub<Output = F>
        + std::ops::Mul<Output = F>
        + std::ops::Div<Output = F>
        + std::ops::Rem<Output = F>,
{
    use ast::BinaryOp as B;
    Some(match op {
        B::Add => a + b,
        B::Sub => a - b,
        B::Mul => a * b,
        B::Div => a / b,
        B::Rem => a % b,
        _ => return None,
    })
}

const TRUNCATION: &str = "a floating-point value converts to an integer type by truncation toward zero; NaN and values out of range trap";

/// Truncates `value` toward zero to a value of the integer type `ty`, or
/// returns how to show the truncated value that `ty` cannot represent.
/// The bounds of `ty` are compared as `f64`: the minimum and one more than
/// the maximum are powers of two, which `f64` represents exactly.
fn truncate(value: f64, ty: Type) -> Result<i128, String> {
    let truncated = value.trunc();
    let (min, max) = ty.range().unwrap_or_default();
    let (low, high) = (min as f64, (max + 1) as f64);
    if low <= truncated && truncated < high {
        // In range, so the conversion is exact.
        return Ok(truncated as i128);
    }
    // An integral `f64` below 2^127 in magnitude is exactly an `i128`;
    // `f64`'s own display would show only its shortest round-trip digits.
    Err(if truncated.abs() < 2f64.powi(127) {
        (truncated as i128).to_string()
    } else if truncated.is_finite() {
        format!("{truncated:e}")
    } else {
        // NaN, `inf` or `-inf`.
        truncated.to_string()
    })
}

/// The value of type `ty` whose bits are the low bits of `value` in two's
/// complement.
fn wrap(value: i128, ty: Type) -> i128 {
    let Some(bits) = ty.bits() else {
        return value;
    };
    let low = value.cast_unsigned() & ((1u128 << bits) - 1);
    if ty.is_signed() && low >> (bits - 1) == 1 {
        low.cast_signed() - (1i128 << bits)
    } else {
        low.cast_signed()
    }
}

/// Returns `true` if `value` is in the range of the integer type `ty`.
fn fits(value: i128, ty: Type) -> bool {
    ty.range()
        .is_some_and(|(min, max)| min <= value && value <= max)
}
