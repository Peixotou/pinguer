//! Expressions: resolution and typing (ADR-0032).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};

use crate::{Analyzer, Builtin, SymbolKind, Type};

impl<'a> Analyzer<'a> {
    /// Checks `expr`, whose context expects the type `expected`, if any, and
    /// records and returns its type. The expectation only guides
    /// expressions whose type comes from their context, such as literals;
    /// the consumer checks that the result is what it needs.
    pub(crate) fn expr(&mut self, expr: &'a ast::Expr, expected: Option<Type>) -> Type {
        let ty = match &expr.kind {
            ast::ExprKind::Literal(literal) => literal_type(literal, expected),
            ast::ExprKind::Name(name) => match self.resolve(name) {
                Some(id) => {
                    self.symbol_of[expr.id.index()] = Some(id);
                    self.value_type(id)
                }
                None => Type::Error,
            },
            ast::ExprKind::Paren(inner) => self.expr(inner, expected),
            ast::ExprKind::Unary { operand, .. } => {
                self.expr(operand, None);
                Type::Error
            }
            ast::ExprKind::Binary { first, rest } => {
                self.expr(first, None);
                for pair in rest {
                    self.expr(&pair.operand, None);
                }
                Type::Error
            }
            ast::ExprKind::Cast { operand, ty } => {
                self.expr(operand, None);
                self.ty(ty);
                Type::Error
            }
            ast::ExprKind::Call { callee, args } => {
                self.expr(callee, None);
                for arg in args {
                    self.expr(arg, None);
                }
                Type::Error
            }
            ast::ExprKind::Member { base, name } => {
                self.member(expr.id, base, name);
                Type::Error
            }
            ast::ExprKind::Error => Type::Error,
        };
        self.types[expr.id.index()] = Some(ty);
        ty
    }

    /// The type of the value that a symbol denotes, when a name is used as
    /// an expression.
    fn value_type(&self, id: crate::SymbolId) -> Type {
        let symbol = &self.symbols[id.index()];
        match symbol.kind {
            SymbolKind::Const | SymbolKind::Let | SymbolKind::Var | SymbolKind::Param => symbol.ty,
            SymbolKind::Function | SymbolKind::Module(_) | SymbolKind::Builtin(_) => Type::Error,
        }
    }

    /// `MemberSuffix = "." , IDENT`, which v0.1 allows only on the name of
    /// an imported module (GRAMMAR.ebnf): resolves the member to the
    /// standard library function it names.
    fn member(&mut self, node: ast::NodeId, base: &'a ast::Expr, name: &ast::Ident) {
        let ast::ExprKind::Name(base_name) = &base.kind else {
            self.expr(base, None);
            if base.kind != ast::ExprKind::Error {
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

/// The type of a literal: the expected type if it is one the literal can
/// have, and otherwise its default type (TYPE_SYSTEM.md §5.1).
fn literal_type(literal: &ast::Literal, expected: Option<Type>) -> Type {
    match literal {
        ast::Literal::Int { .. } => expected.filter(|ty| ty.is_integer()).unwrap_or(Type::I64),
        ast::Literal::Float(_) => expected.filter(|ty| ty.is_float()).unwrap_or(Type::F64),
        ast::Literal::String(_) => Type::String,
        ast::Literal::Char(_) => Type::Char,
        ast::Literal::Bool(_) => Type::Bool,
    }
}
