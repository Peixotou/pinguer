//! Expressions: resolution and typing (ADR-0032).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::Span;

use crate::{Analyzer, Builtin, SymbolKind, Type};

impl<'a> Analyzer<'a> {
    /// Checks `expr`, whose context expects the type `expected`, if any, and
    /// records and returns its type. The expectation only guides
    /// expressions whose type comes from their context, such as literals;
    /// the consumer checks that the result is what it needs.
    pub(crate) fn expr(&mut self, expr: &'a ast::Expr, expected: Option<Type>) -> Type {
        let ty = match &expr.kind {
            ast::ExprKind::Literal(literal) => self.literal(literal, expected, expr.span, false),
            ast::ExprKind::Name(name) => match self.resolve(name) {
                Some(id) => {
                    self.symbol_of[expr.id.index()] = Some(id);
                    self.value(id, expr.span)
                }
                None => Type::Error,
            },
            ast::ExprKind::Paren(inner) => self.expr(inner, expected),
            ast::ExprKind::Unary {
                op: ast::UnaryOp::Neg,
                operand,
            } if matches!(
                operand.kind,
                ast::ExprKind::Literal(ast::Literal::Int { .. })
            ) =>
            {
                self.negative_literal(operand, expected, expr.span)
            }
            ast::ExprKind::Unary { op, operand } => self.unary(*op, operand, expected, expr.span),
            ast::ExprKind::Binary { first, rest } => self.binary(first, rest, expected),
            ast::ExprKind::Cast { operand, ty } => self.cast(operand, ty),
            ast::ExprKind::Call { callee, args } => self.call(callee, args, expr.span),
            ast::ExprKind::Member { base, name } => {
                self.member(expr.id, base, name);
                match self.symbol_of[expr.id.index()] {
                    Some(id) => self.value(id, expr.span),
                    None => Type::Error,
                }
            }
            ast::ExprKind::Error => Type::Error,
        };
        self.types[expr.id.index()] = Some(ty);
        ty
    }

    /// Types a literal: with the expected type if it is one the literal can
    /// have, and otherwise with its default type (TYPE_SYSTEM.md §5.1). An
    /// integer literal must fit its type and is never given a floating-point
    /// type; a floating-point literal is never given an integer type.
    ///
    /// A negative literal is a prefix `-` applied directly to an integer
    /// literal, without parentheses; it is checked as one value, so that
    /// `-128` fits `i8`.
    fn literal(
        &mut self,
        literal: &ast::Literal,
        expected: Option<Type>,
        span: Span,
        negative: bool,
    ) -> Type {
        let ty = literal_type(literal, expected);
        match literal {
            ast::Literal::Int { value, .. } => {
                if let Some(float) = expected.filter(|ty| ty.is_float()) {
                    self.wrong_literal("an integer", float, span);
                    return Type::Error;
                }
                let fits = value.is_some_and(|value| {
                    let value = i128::try_from(value.get()).ok();
                    let value = if negative { value.map(|v| -v) } else { value };
                    ty.range()
                        .zip(value)
                        .is_some_and(|((min, max), v)| min <= v && v <= max)
                });
                if !fits {
                    self.literal_out_of_range(ty, value.is_none(), span);
                }
            }
            ast::Literal::Float(digits) => {
                if let Some(integer) = expected.filter(|ty| ty.is_integer()) {
                    self.wrong_literal("a floating-point", integer, span);
                    return Type::Error;
                }
                if float_is_infinite(digits, ty) {
                    self.diagnostics.push(
                        Diagnostic::error(format!(
                            "floating-point literal out of range for `{ty}`"
                        ))
                        .with_code(codes::FLOAT_LITERAL_OUT_OF_RANGE)
                        .with_primary(span, format!("rounds to infinity as `{ty}`")),
                    );
                }
            }
            ast::Literal::Unit
            | ast::Literal::String(_)
            | ast::Literal::Char(_)
            | ast::Literal::Bool(_) => {}
        }
        ty
    }

    /// `-` applied directly to an integer literal (TYPE_SYSTEM.md §5.1): the
    /// operand is typed as the negative value, and the negation has its type.
    fn negative_literal(
        &mut self,
        operand: &ast::Expr,
        expected: Option<Type>,
        span: Span,
    ) -> Type {
        let ast::ExprKind::Literal(literal) = &operand.kind else {
            return Type::Error;
        };
        let ty = if literal_type(literal, expected).is_signed() {
            self.literal(literal, expected, span, true)
        } else {
            let ty = literal_type(literal, expected);
            self.invalid_operand(ast::UnaryOp::Neg, span, ty);
            Type::Error
        };
        self.types[operand.id.index()] = Some(ty);
        ty
    }

    fn wrong_literal(&mut self, kind: &str, expected: Type, span: Span) {
        let mut diagnostic =
            Diagnostic::error(format!("{kind} literal cannot have type `{expected}`"))
                .with_code(codes::LITERAL_KIND_MISMATCH)
                .with_primary(span, format!("expected `{expected}`"))
                .with_note(
                    "there are no implicit conversions between integers and floating-point numbers",
                );
        if expected.is_float() {
            diagnostic = diagnostic.with_help("write a floating-point literal, such as `1.0`");
        }
        self.diagnostics.push(diagnostic);
    }

    fn literal_out_of_range(&mut self, ty: Type, too_long: bool, span: Span) {
        let note = if too_long {
            "the literal needs more than 128 bits".to_owned()
        } else {
            let (min, max) = ty.range().unwrap_or_default();
            format!("`{ty}` holds values from {min} to {max}")
        };
        self.diagnostics.push(
            Diagnostic::error(format!("integer literal out of range for `{ty}`"))
                .with_code(codes::LITERAL_OUT_OF_RANGE)
                .with_primary(span, format!("does not fit in `{ty}`"))
                .with_note(note),
        );
    }

    /// Checks that an expression of type `found`, at `span`, may be used
    /// where the type `expected` is required; `reason` points at what
    /// requires it. Nothing is reported about the error type (ADR-0034).
    pub(crate) fn require(
        &mut self,
        expected: Type,
        found: Type,
        span: Span,
        reason: Option<(Span, &str)>,
    ) {
        if expected == found || expected == Type::Error || found == Type::Error {
            return;
        }
        let mut diagnostic = Diagnostic::error(format!("expected `{expected}`, found `{found}`"))
            .with_code(codes::TYPE_MISMATCH)
            .with_primary(span, format!("this has type `{found}`"));
        if let Some((span, label)) = reason {
            diagnostic = diagnostic.with_secondary(span, label);
        }
        self.diagnostics.push(diagnostic);
    }

    /// A call (TYPE_SYSTEM.md §8). Only a function name, or a function of
    /// a standard library module, can be called: functions are not values
    /// in v0.1. The arguments are checked against the parameter types, in
    /// order, and the call has the function's return type.
    fn call(&mut self, callee: &'a ast::Expr, args: &'a [ast::Expr], span: Span) -> Type {
        let function = match &callee.kind {
            ast::ExprKind::Name(name) => self.resolve(name),
            ast::ExprKind::Member { base, name } => {
                self.member(callee.id, base, name);
                self.symbol_of[callee.id.index()]
            }
            _ => {
                if self.expr(callee, None) != Type::Error {
                    self.not_callable(callee, None);
                }
                None
            }
        };
        let Some(function) = function else {
            // The callee was reported; its arguments are still checked.
            for arg in args {
                self.expr(arg, None);
            }
            return Type::Error;
        };
        self.symbol_of[callee.id.index()] = Some(function);
        let symbol = &self.symbols[function.index()];
        match symbol.kind {
            SymbolKind::Function => {}
            SymbolKind::Builtin(builtin) => {
                self.print(builtin, args, span);
                return Type::Unit;
            }
            kind => {
                // An unknown module has been reported.
                if kind != SymbolKind::Module(None) {
                    self.not_callable(callee, Some(kind));
                }
                for arg in args {
                    self.expr(arg, None);
                }
                return Type::Error;
            }
        }
        let (ret, declared) = (symbol.ty, symbol.span);
        let params = symbol.params.clone();
        if args.len() != params.len() {
            let name = &self.symbols[function.index()].name;
            let plural = if params.len() == 1 { "" } else { "s" };
            let diagnostic = Diagnostic::error(format!(
                "`{name}` takes {} argument{plural}, but {} {} given",
                params.len(),
                args.len(),
                if args.len() == 1 { "was" } else { "were" }
            ))
            .with_code(codes::WRONG_ARGUMENT_COUNT)
            .with_primary(span, format!("expected {} argument{plural}", params.len()))
            .with_secondary(declared, "declared here");
            self.diagnostics.push(diagnostic);
        }
        for (index, arg) in args.iter().enumerate() {
            let param = params.get(index).copied();
            let ty = self.expr(arg, param);
            if let Some(param) = param {
                self.require(
                    param,
                    ty,
                    arg.span,
                    Some((declared, "parameter types declared here")),
                );
            }
        }
        ret
    }

    /// `io.print` and `io.println` take one argument of any v0.1 type but
    /// `()` (STANDARD_LIBRARY.md §2); a literal has its default type.
    fn print(&mut self, builtin: crate::Builtin, args: &'a [ast::Expr], span: Span) {
        let name = match builtin {
            crate::Builtin::Print => "print",
            crate::Builtin::Println => "println",
        };
        if args.len() != 1 {
            self.diagnostics.push(
                Diagnostic::error(format!(
                    "`io.{name}` takes 1 argument, but {} {} given",
                    args.len(),
                    if args.len() == 1 { "was" } else { "were" }
                ))
                .with_code(codes::WRONG_ARGUMENT_COUNT)
                .with_primary(span, "expected 1 argument"),
            );
        }
        for arg in args {
            if self.expr(arg, None) == Type::Unit {
                self.diagnostics.push(
                    Diagnostic::error(format!("`()` cannot be printed by `io.{name}`"))
                        .with_code(codes::NOT_PRINTABLE)
                        .with_primary(arg.span, "this has type `()`")
                        .with_note("every v0.1 type but `()` can be printed"),
                );
            }
        }
    }

    fn not_callable(&mut self, callee: &ast::Expr, kind: Option<SymbolKind>) {
        let what = match kind {
            Some(SymbolKind::Module(_)) => "a module",
            Some(SymbolKind::Const) => "a constant",
            Some(SymbolKind::Let | SymbolKind::Var) => "a variable",
            Some(SymbolKind::Param) => "a parameter",
            _ => "not a function",
        };
        let message = match kind {
            Some(_) => format!("this is {what}, not a function"),
            None => "only functions can be called".to_owned(),
        };
        self.diagnostics.push(
            Diagnostic::error(message)
                .with_code(codes::NOT_CALLABLE)
                .with_primary(callee.span, "cannot be called")
                .with_note("functions are not values in Pinguer v0.1: only a function's name can be called"),
        );
    }

    /// The type of the value that a symbol denotes, where `span` uses it as
    /// a value. Modules and functions are not values in v0.1.
    fn value(&mut self, id: crate::SymbolId, span: Span) -> Type {
        let symbol = &self.symbols[id.index()];
        let (code, message, note) = match symbol.kind {
            SymbolKind::Const | SymbolKind::Let | SymbolKind::Var | SymbolKind::Param => {
                return symbol.ty;
            }
            // An unknown module has been reported.
            SymbolKind::Module(None) => return Type::Error,
            SymbolKind::Module(Some(_)) => (
                codes::MODULE_AS_VALUE,
                format!("`{}` is a module, not a value", symbol.name),
                "a module name can only be followed by `.` and a member, as in `io.println`",
            ),
            SymbolKind::Function | SymbolKind::Builtin(_) => (
                codes::FUNCTION_AS_VALUE,
                format!("`{}` is a function, not a value", symbol.name),
                "functions are not values in Pinguer v0.1: a function can only be called",
            ),
        };
        self.diagnostics.push(
            Diagnostic::error(message)
                .with_code(code)
                .with_primary(span, "used as a value")
                .with_note(note),
        );
        Type::Error
    }

    /// `MemberSuffix = "." , IDENT`, which v0.1 allows only on the name of
    /// an imported module (GRAMMAR.ebnf): resolves the member to the
    /// standard library function it names.
    fn member(&mut self, node: ast::NodeId, base: &'a ast::Expr, name: &ast::Ident) {
        let ast::ExprKind::Name(base_name) = &base.kind else {
            // A member of a member, as in `io.println.x`, is resolved but not
            // used as a value; either way, a base already reported is not
            // reported again.
            let reported = match &base.kind {
                ast::ExprKind::Member {
                    base: inner,
                    name: inner_name,
                } => {
                    self.member(base.id, inner, inner_name);
                    self.symbol_of[base.id.index()].is_none()
                }
                _ => self.expr(base, None) == Type::Error,
            };
            if !reported {
                self.not_a_module(base);
            }
            return;
        };
        // An undefined name has been reported.
        let Some(id) = self.resolve(base_name) else {
            return;
        };
        self.symbol_of[base.id.index()] = Some(id);
        let SymbolKind::Module(module) = self.symbols[id.index()].kind else {
            self.not_a_module(base);
            return;
        };
        // An unknown module has been reported.
        let Some(module) = module else {
            return;
        };
        if let Some(builtin) = Builtin::member(module, &name.name) {
            let builtin = self.builtin(builtin, id);
            self.symbol_of[node.index()] = Some(builtin);
        } else {
            self.diagnostics.push(
                Diagnostic::error(format!(
                    "module `{}` has no member `{}`",
                    module.path(),
                    name.name
                ))
                .with_code(codes::UNKNOWN_MEMBER)
                .with_primary(name.span, "not in this module")
                .with_note(format!(
                    "`{}` has {}",
                    module.path(),
                    module.members()
                )),
            );
        }
    }

    fn not_a_module(&mut self, base: &ast::Expr) {
        self.diagnostics.push(
            Diagnostic::error("member access on something that is not a module")
                .with_code(codes::NOT_A_MODULE)
                .with_primary(base.span, "not a module")
                .with_note(
                    "in Pinguer v0.1, `.` applies only to imported modules, as in `io.println`",
                ),
        );
    }
}

/// Returns `true` if the digits of a floating-point literal round to
/// infinity in `ty`. They are converted directly to `ty` by the standard
/// library's correctly rounded parser, so an `f32` literal is rounded once
/// (ADR-0032). Values that round to a subnormal number or to zero are valid.
fn float_is_infinite(digits: &str, ty: Type) -> bool {
    match ty {
        Type::F32 => digits.parse::<f32>().is_ok_and(f32::is_infinite),
        _ => digits.parse::<f64>().is_ok_and(f64::is_infinite),
    }
}

/// The type of a literal: the expected type if it is one the literal can
/// have, and otherwise its default type (TYPE_SYSTEM.md §5.1).
fn literal_type(literal: &ast::Literal, expected: Option<Type>) -> Type {
    match literal {
        ast::Literal::Unit => Type::Unit,
        ast::Literal::Int { .. } => expected.filter(|ty| ty.is_integer()).unwrap_or(Type::I64),
        ast::Literal::Float(_) => expected.filter(|ty| ty.is_float()).unwrap_or(Type::F64),
        ast::Literal::String(_) => Type::String,
        ast::Literal::Char(_) => Type::Char,
        ast::Literal::Bool(_) => Type::Bool,
    }
}
