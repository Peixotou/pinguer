//! Function bodies (ADR-0031, pass 4).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};

use crate::{Analyzer, Builtin, SymbolId, SymbolKind, Type};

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
        self.locals.enter();
        for param in &func.params {
            let ty = self.types[param.ty.id.index()].unwrap_or(Type::Error);
            let id = self.add_symbol(&param.name, SymbolKind::Param, param.id);
            self.symbols[id.index()].ty = ty;
            self.declare_local(&param.name, id);
        }
        // A function's parameters and the top level of its body form a
        // single scope (LANGUAGE_SPECIFICATION.md §5.1).
        self.stmts(&func.body.stmts);
        self.locals.leave();
    }

    fn block(&mut self, block: &'a ast::Block) {
        self.locals.enter();
        self.stmts(&block.stmts);
        self.locals.leave();
    }

    fn stmts(&mut self, stmts: &'a [ast::Stmt]) {
        for stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &'a ast::Stmt) {
        match &stmt.kind {
            ast::StmtKind::Binding(binding) => self.local_binding(binding, stmt.id),
            ast::StmtKind::Assign { target, value, .. } => {
                if let Some(id) = self.resolve(target) {
                    self.symbol_of[stmt.id.index()] = Some(id);
                }
                self.expr(value);
            }
            ast::StmtKind::If(if_stmt) => {
                for branch in &if_stmt.branches {
                    self.expr(&branch.cond);
                    self.block(&branch.block);
                }
                if let Some(block) = &if_stmt.else_block {
                    self.block(block);
                }
            }
            ast::StmtKind::While { cond, body } => {
                self.expr(cond);
                self.block(body);
            }
            ast::StmtKind::Expr(expr) | ast::StmtKind::Return(Some(expr)) => self.expr(expr),
            ast::StmtKind::Block(block) => self.block(block),
            ast::StmtKind::Return(None)
            | ast::StmtKind::Break
            | ast::StmtKind::Continue
            | ast::StmtKind::Error => {}
        }
    }

    /// A `let`, `var` or `const` statement. The binding is visible from the
    /// end of its declaration, not in its own initializer.
    fn local_binding(&mut self, binding: &'a ast::Binding, node: ast::NodeId) {
        if let Some(ty) = &binding.ty {
            self.ty(ty);
        }
        self.expr(&binding.value);
        let kind = match binding.kind {
            ast::BindingKind::Let => SymbolKind::Let,
            ast::BindingKind::Var => SymbolKind::Var,
            ast::BindingKind::Const => SymbolKind::Const,
        };
        let id = self.add_symbol(&binding.name, kind, node);
        self.declare_local(&binding.name, id);
    }

    /// Declares a local binding. A name already declared in the same scope
    /// is reported; the new declaration hides the old one from there on.
    fn declare_local(&mut self, name: &'a ast::Ident, id: SymbolId) {
        if let Some(previous) = self.locals.declare(&name.name, id) {
            let first = self.symbols[previous.index()].span;
            self.duplicate(name, first);
        }
    }

    fn expr(&mut self, expr: &'a ast::Expr) {
        match &expr.kind {
            ast::ExprKind::Literal(_) | ast::ExprKind::Error => {}
            ast::ExprKind::Name(name) => {
                if let Some(id) = self.resolve(name) {
                    self.symbol_of[expr.id.index()] = Some(id);
                }
            }
            ast::ExprKind::Paren(inner) | ast::ExprKind::Unary { operand: inner, .. } => {
                self.expr(inner);
            }
            ast::ExprKind::Binary { first, rest } => {
                self.expr(first);
                for pair in rest {
                    self.expr(&pair.operand);
                }
            }
            ast::ExprKind::Cast { operand, ty } => {
                self.expr(operand);
                self.ty(ty);
            }
            ast::ExprKind::Call { callee, args } => {
                self.expr(callee);
                for arg in args {
                    self.expr(arg);
                }
            }
            ast::ExprKind::Member { base, name } => self.member(expr.id, base, name),
        }
    }

    /// `MemberSuffix = "." , IDENT`, which v0.1 allows only on the name of
    /// an imported module (GRAMMAR.ebnf): resolves the member to the
    /// standard library function it names.
    fn member(&mut self, node: ast::NodeId, base: &'a ast::Expr, name: &ast::Ident) {
        let ast::ExprKind::Name(base_name) = &base.kind else {
            self.expr(base);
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

    /// Resolves a name in the value namespace: the innermost local binding,
    /// or else a top-level declaration, which is visible throughout the
    /// file. Reports a name that denotes nothing.
    fn resolve(&mut self, name: &ast::Ident) -> Option<SymbolId> {
        let found = self
            .locals
            .lookup(&name.name)
            .or_else(|| self.top.get(&*name.name).copied());
        if found.is_none() {
            self.diagnostics.push(
                Diagnostic::error(format!("undefined name `{}`", name.name))
                    .with_code(codes::UNDEFINED_NAME)
                    .with_primary(name.span, "not declared in this scope"),
            );
        }
        found
    }
}
