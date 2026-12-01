//! Function bodies (ADR-0031, pass 4): statements and scopes.

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};

use crate::eval::LoopCondition;
use crate::{Analyzer, SymbolId, SymbolKind, Type};

/// Whether control can continue after a statement, or reach one
/// (ADR-0035).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flow {
    /// Control can continue.
    Continues,
    /// Control cannot continue: the statements after it are unreachable.
    Ends,
    /// It depends on a condition with an error: what follows is analysed
    /// as reachable, but no missing return is reported because of it
    /// (ADR-0034).
    Unknown,
}

impl Flow {
    /// The flow through `self` and then `next`.
    fn then(self, next: Flow) -> Flow {
        match (self, next) {
            (Flow::Ends, _) | (_, Flow::Ends) => Flow::Ends,
            (Flow::Unknown, _) | (_, Flow::Unknown) => Flow::Unknown,
            (Flow::Continues, Flow::Continues) => Flow::Continues,
        }
    }

    /// The flow through either `self` or `other`.
    fn or(self, other: Flow) -> Flow {
        match (self, other) {
            (Flow::Continues, _) | (_, Flow::Continues) => Flow::Continues,
            (Flow::Unknown, _) | (_, Flow::Unknown) => Flow::Unknown,
            (Flow::Ends, Flow::Ends) => Flow::Ends,
        }
    }
}

impl<'a> Analyzer<'a> {
    /// Analyses the body of every function.
    pub(crate) fn bodies(&mut self, file: &'a ast::File) {
        for item in &file.items {
            if let ast::ItemKind::Func(func) = &item.kind {
                self.function(func);
            }
        }
    }

    fn function(&mut self, func: &'a ast::Func) {
        self.ret = func.ret.as_ref().map_or((Type::Unit, None), |ret| {
            (
                self.types[ret.id.index()].unwrap_or(Type::Error),
                Some(ret.span),
            )
        });
        self.loops.clear();
        self.reach = Flow::Continues;
        self.certain = true;
        self.returned = false;
        self.trapped = false;
        self.locals.enter();
        for param in &func.params {
            let ty = self.types[param.ty.id.index()].unwrap_or(Type::Error);
            let id = self.add_symbol(&param.name, SymbolKind::Param, param.id);
            self.symbols[id.index()].ty = ty;
            self.declare_local(&param.name, id);
        }
        // A function's parameters and the top level of its body form a
        // single scope (LANGUAGE_SPECIFICATION.md §5.1).
        let flow = self.stmts(&func.body.stmts);
        self.locals.leave();
        let (ret, span) = self.ret;
        // Reported at the return type, which a function with one has: the
        // tree does not record whether the body's `}` was written, so its
        // span may end elsewhere in a file with syntax errors.
        if flow == Flow::Continues && !matches!(ret, Type::Unit | Type::Error) {
            let name = &func.name.name;
            self.diagnostics.push(
                Diagnostic::error(format!("`{name}` can reach its end without returning a value"))
                    .with_code(codes::MISSING_RETURN)
                    .with_primary(
                        span.unwrap_or(func.name.span),
                        format!("`{name}` must return a value of type `{ret}`"),
                    )
                    .with_note(
                        "a function with a return type must return a value on every path, including the one that reaches the closing `}` of its body",
                    ),
            );
        }
    }

    fn block(&mut self, block: &'a ast::Block) -> Flow {
        self.locals.enter();
        let flow = self.stmts(&block.stmts);
        self.locals.leave();
        flow
    }

    /// Analyses a sequence of statements, all of them, and returns the flow
    /// through it: it ends if one of them ends. A statement is reached as
    /// the sequence is and then as the statements before it let it be.
    fn stmts(&mut self, stmts: &'a [ast::Stmt]) -> Flow {
        let reach = self.reach;
        let mut flow = Flow::Continues;
        for stmt in stmts {
            self.reach = reach.then(flow);
            flow = flow.then(self.stmt(stmt));
        }
        self.reach = reach;
        flow
    }

    /// Analyses a statement and returns whether control can continue after
    /// it (ADR-0035): not after `return`, `break` or `continue`, nor after
    /// an `if` with an `else` none of whose branches can complete, nor after
    /// a `while` loop whose condition is a constant `true` and that no
    /// reachable `break` exits. After a loop whose condition has an error,
    /// it is unknown.
    fn stmt(&mut self, stmt: &'a ast::Stmt) -> Flow {
        match &stmt.kind {
            ast::StmtKind::Binding(binding) => {
                self.local_binding(binding, stmt.id);
                Flow::Continues
            }
            ast::StmtKind::Assign {
                target,
                op,
                op_span,
                value,
            } => {
                self.assignment(stmt.id, target, *op, *op_span, value);
                Flow::Continues
            }
            ast::StmtKind::If(if_stmt) => {
                // Without an `else`, control continues when no condition
                // holds.
                let mut flow = if if_stmt.else_block.is_none() {
                    Flow::Continues
                } else {
                    Flow::Ends
                };
                // Only the first condition executes whenever the statement
                // does.
                let certain = self.certain;
                for branch in &if_stmt.branches {
                    self.condition(&branch.cond);
                    self.fold_certain(&branch.cond);
                    self.certain = false;
                    flow = flow.or(self.block(&branch.block));
                }
                if let Some(block) = &if_stmt.else_block {
                    flow = flow.or(self.block(block));
                }
                self.certain = certain;
                flow
            }
            ast::StmtKind::While { cond, body } => {
                let errors = self.diagnostics.error_count();
                self.condition(cond);
                self.fold_certain(cond);
                let condition = self.loop_condition(cond, errors);
                let certain = std::mem::replace(&mut self.certain, false);
                self.loops.push(Flow::Ends);
                self.block(body);
                // How the loop is left through a `break`, if it is.
                let exit = self.loops.pop().unwrap_or(Flow::Ends);
                self.certain = certain;
                let condition = match condition {
                    LoopCondition::Endless => Flow::Ends,
                    LoopCondition::Erroneous => Flow::Unknown,
                    LoopCondition::Ordinary => Flow::Continues,
                };
                condition.or(exit)
            }
            ast::StmtKind::Break | ast::StmtKind::Continue if self.loops.is_empty() => {
                let (code, keyword) = if stmt.kind == ast::StmtKind::Break {
                    (codes::BREAK_OUTSIDE_LOOP, "break")
                } else {
                    (codes::CONTINUE_OUTSIDE_LOOP, "continue")
                };
                self.diagnostics.push(
                    Diagnostic::error(format!("`{keyword}` outside of a loop"))
                        .with_code(code)
                        .with_primary(stmt.span, "not inside a `while` loop"),
                );
                // Leaves nothing, so that what follows is analysed as if the
                // statement were not there and its own problems are reported.
                Flow::Continues
            }
            ast::StmtKind::Expr(expr) => {
                self.expr_stmt(expr);
                Flow::Continues
            }
            ast::StmtKind::Return(Some(expr)) => {
                let (ret, span) = self.ret;
                let found = self.expr(expr, Some(ret));
                let reason = span.map(|span| (span, "return type declared here"));
                self.require(ret, found, expr.span, reason);
                self.fold_certain(expr);
                self.returned = true;
                Flow::Ends
            }
            ast::StmtKind::Return(None) if !matches!(self.ret.0, Type::Unit | Type::Error) => {
                let (ret, span) = self.ret;
                let mut diagnostic = Diagnostic::error(format!(
                    "`return` without a value in a function that returns `{ret}`"
                ))
                .with_code(codes::MISSING_RETURN_VALUE)
                .with_primary(stmt.span, format!("expected a value of type `{ret}`"));
                if let Some(span) = span {
                    diagnostic = diagnostic.with_secondary(span, "return type declared here");
                }
                self.diagnostics.push(diagnostic);
                self.returned = true;
                Flow::Ends
            }
            ast::StmtKind::Block(block) => self.block(block),
            ast::StmtKind::Return(None) => {
                self.returned = true;
                Flow::Ends
            }
            ast::StmtKind::Break => {
                // A `break` reached only through unknown flow leaves its loop
                // in an unknown way.
                if let Some(exit) = self.loops.last_mut() {
                    *exit = exit.or(self.reach);
                }
                Flow::Ends
            }
            ast::StmtKind::Continue => Flow::Ends,
            ast::StmtKind::Error => Flow::Continues,
        }
    }

    /// A `let`, `var` or `const` statement. The binding is visible from the
    /// end of its declaration, not in its own initializer. Its type is the
    /// annotated one, or else that of its initializer (TYPE_SYSTEM.md §5).
    fn local_binding(&mut self, binding: &'a ast::Binding, node: ast::NodeId) {
        let annotated = binding.ty.as_ref().map(|ty| self.ty(ty));
        let ty = self.initializer(binding, annotated);
        let kind = match binding.kind {
            ast::BindingKind::Let => SymbolKind::Let,
            ast::BindingKind::Var => SymbolKind::Var,
            ast::BindingKind::Const => {
                self.require_constant(&binding.value);
                SymbolKind::Const
            }
        };
        let id = self.add_symbol(&binding.name, kind, node);
        self.symbols[id.index()].ty = ty;
        if kind == SymbolKind::Const {
            self.symbols[id.index()].value = self.constant_value(binding, ty);
        } else {
            self.fold_certain(&binding.value);
        }
        self.declare_local(&binding.name, id);
    }

    /// Checks the initializer of a binding whose annotation, if it has one,
    /// denotes `annotated`, and returns the binding's type: the annotated
    /// one, or else that of the initializer (TYPE_SYSTEM.md §5).
    pub(crate) fn initializer(
        &mut self,
        binding: &'a ast::Binding,
        annotated: Option<Type>,
    ) -> Type {
        let value = self.expr(&binding.value, annotated);
        if let (Some(expected), Some(annotation)) = (annotated, &binding.ty) {
            let reason = (annotation.span, "expected because of this annotation");
            self.require(expected, value, binding.value.span, Some(reason));
        }
        annotated.unwrap_or(value)
    }

    /// `x = e` or `x op= e` (TYPE_SYSTEM.md §6.5). The value is checked
    /// with the variable's type as the expected type; a compound operator
    /// must apply to that type, and its right operand has that type too.
    fn assignment(
        &mut self,
        node: ast::NodeId,
        target: &ast::Ident,
        op: ast::AssignOp,
        op_span: pinguer_source::Span,
        value: &'a ast::Expr,
    ) {
        let symbol = self.resolve(target);
        self.symbol_of[node.index()] = symbol;
        if let Some(id) = symbol {
            self.require_mutable(target, id);
        }
        let ty = symbol.map_or(Type::Error, |id| match self.symbols[id.index()].kind {
            SymbolKind::Let | SymbolKind::Var | SymbolKind::Param | SymbolKind::Const => {
                self.symbols[id.index()].ty
            }
            _ => Type::Error,
        });
        if let Some(operator) = crate::ops::compound(op)
            && ty != Type::Error
            && !crate::ops::applies(operator, ty)
        {
            self.diagnostics.push(
                Diagnostic::error(format!(
                    "operator `{}` cannot be applied to `{ty}`",
                    operator.as_str()
                ))
                .with_code(codes::INVALID_OPERANDS)
                .with_primary(op_span, format!("not defined for `{ty}`")),
            );
            self.expr(value, None);
            return;
        }
        let found = self.expr(value, Some(ty));
        self.fold_certain(value);
        self.require(
            ty,
            found,
            value.span,
            Some((target.span, "the variable has this type")),
        );
    }

    /// Only a `var` binding can be assigned: mutability belongs to the
    /// binding (TYPE_SYSTEM.md §4).
    fn require_mutable(&mut self, target: &ast::Ident, id: SymbolId) {
        let symbol = &self.symbols[id.index()];
        let what = match symbol.kind {
            SymbolKind::Var | SymbolKind::Module(None) => return,
            SymbolKind::Let => "an immutable `let` binding",
            SymbolKind::Const => "a constant",
            SymbolKind::Param => "a parameter, which is immutable",
            SymbolKind::Function | SymbolKind::Builtin(_) => "a function",
            SymbolKind::Module(Some(_)) => "a module",
        };
        let mut diagnostic = Diagnostic::error(format!("cannot assign to `{}`", target.name))
            .with_code(codes::ASSIGNMENT_TO_IMMUTABLE)
            .with_primary(target.span, format!("`{}` is {what}", target.name))
            .with_secondary(symbol.span, "declared here");
        if symbol.kind == SymbolKind::Let {
            diagnostic = diagnostic.with_help("declare it with `var` to make it mutable");
        }
        self.diagnostics.push(diagnostic);
    }

    /// The condition of an `if` or `while` statement, which must be `bool`:
    /// there is no truthiness (LANGUAGE_SPECIFICATION.md §7).
    fn condition(&mut self, cond: &'a ast::Expr) {
        let ty = self.expr(cond, Some(Type::Bool));
        self.require(Type::Bool, ty, cond.span, None);
    }

    /// `ExprStatement = PostfixExpr`, whose outermost operation must be a
    /// call (LANGUAGE_SPECIFICATION.md §4): any other value would be
    /// discarded without effect. The parser rejects operators; names,
    /// literals and members alone are rejected here.
    fn expr_stmt(&mut self, expr: &'a ast::Expr) {
        let ty = self.expr(expr, None);
        self.fold_certain(expr);
        let mut outermost = expr;
        while let ast::ExprKind::Paren(inner) = &outermost.kind {
            outermost = inner;
        }
        if ty != Type::Error && !matches!(outermost.kind, ast::ExprKind::Call { .. }) {
            self.diagnostics.push(
                Diagnostic::error("expression cannot be used as a statement")
                    .with_code(codes::NOT_A_CALL)
                    .with_primary(expr.span, "its value would be discarded")
                    .with_note("only calls can be used as expression statements"),
            );
        }
    }

    /// Declares a local binding. A name already declared in the same scope
    /// is reported; the new declaration hides the old one from there on.
    fn declare_local(&mut self, name: &'a ast::Ident, id: SymbolId) {
        if let Some(previous) = self.locals.declare(&name.name, id) {
            let first = self.symbols[previous.index()].span;
            self.duplicate(name, first);
        }
    }

    /// Resolves a name in the value namespace: the innermost local binding,
    /// or else a top-level declaration, which is visible throughout the
    /// file. Reports a name that denotes nothing.
    pub(crate) fn resolve(&mut self, name: &ast::Ident) -> Option<SymbolId> {
        let found = self
            .locals
            .lookup(&name.name)
            .or_else(|| self.top.get(&*name.name).copied());
        if found.is_none() {
            let mut diagnostic = Diagnostic::error(format!("undefined name `{}`", name.name))
                .with_code(codes::UNDEFINED_NAME)
                .with_primary(name.span, "not declared in this scope");
            if matches!(&*name.name, "print" | "println") {
                diagnostic = diagnostic.with_note(format!(
                    "`{}` is a function of the module `std.io`: after `import std.io` it is called as `io.{}`",
                    name.name, name.name
                ));
            }
            self.diagnostics.push(diagnostic);
        }
        found
    }
}
