//! Statements and blocks.

use pinguer_ast as ast;
use pinguer_ir as ir;

use crate::function::{Binding, Builder};
use crate::symbol;

impl Builder<'_> {
    /// Lowers the statements of a block, in order.
    pub(crate) fn stmts(&mut self, stmts: &[ast::Stmt]) {
        for stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, stmt: &ast::Stmt) {
        match &stmt.kind {
            ast::StmtKind::Binding(binding) => self.binding(stmt.id, binding),
            ast::StmtKind::Assign {
                op: ast::AssignOp::Assign,
                value,
                ..
            } => {
                let value = self.expr(value);
                if let Binding::Local(local) = self.target(stmt.id) {
                    self.emit(ir::Inst::Assign(local, ir::Value::Use(value)));
                }
            }
            ast::StmtKind::Assign {
                op, op_span, value, ..
            } => self.compound_assignment(stmt.id, *op, *op_span, value),
            ast::StmtKind::If(if_stmt) => self.if_stmt(if_stmt),
            ast::StmtKind::While { cond, body } => self.while_stmt(cond, body),
            ast::StmtKind::Expr(expr) => {
                self.expr(expr);
            }
            ast::StmtKind::Return(value) => {
                let value = value.as_ref().map(|value| self.expr(value));
                // A function returning `()` may return a call of another,
                // which is evaluated, but has no value to return.
                let value = value.filter(|_| self.ret != ir::Ty::Unit);
                self.terminate(ir::Terminator::Return(value));
            }
            ast::StmtKind::Break => {
                let (_, exit) = self.innermost_loop();
                self.terminate(ir::Terminator::Goto(exit));
            }
            ast::StmtKind::Continue => {
                let (next, _) = self.innermost_loop();
                self.terminate(ir::Terminator::Goto(next));
            }
            ast::StmtKind::Block(block) => self.stmts(&block.stmts),
            ast::StmtKind::Error => panic!("an error node in a checked program"),
        }
    }

    /// A `let`, `var` or `const` statement. A constant needs no code: its
    /// uses are replaced by its value. A binding of type `()` has no local.
    fn binding(&mut self, node: ast::NodeId, binding: &ast::Binding) {
        if binding.kind == ast::BindingKind::Const {
            return;
        }
        let ty = crate::ty(self.cx.analysis.symbol(symbol(self.cx.analysis, node)).ty);
        let value = self.expr(&binding.value);
        let lowered = if ty == ir::Ty::Unit {
            Binding::Unit
        } else {
            let local = self.new_local(ty);
            self.emit(ir::Inst::Assign(local, ir::Value::Use(value)));
            Binding::Local(local)
        };
        self.bindings
            .insert(symbol(self.cx.analysis, node), lowered);
    }

    /// `x op= e`, the assignment `node`: `x = x op e`, with the checks of
    /// `op` located at `op=` (TYPE_SYSTEM.md §6.5). `e` cannot change `x`,
    /// so `x` is read once, after `e` is evaluated.
    fn compound_assignment(
        &mut self,
        node: ast::NodeId,
        op: ast::AssignOp,
        op_span: pinguer_source::Span,
        value: &ast::Expr,
    ) {
        let Binding::Local(local) = self.target(node) else {
            panic!("no operator applies to `()`")
        };
        let ty = crate::ty(self.cx.analysis.symbol(symbol(self.cx.analysis, node)).ty);
        let op = match op {
            ast::AssignOp::Add => ast::BinaryOp::Add,
            ast::AssignOp::Sub => ast::BinaryOp::Sub,
            ast::AssignOp::Mul => ast::BinaryOp::Mul,
            ast::AssignOp::Div => ast::BinaryOp::Div,
            ast::AssignOp::Rem => ast::BinaryOp::Rem,
            ast::AssignOp::BitAnd => ast::BinaryOp::BitAnd,
            ast::AssignOp::BitOr => ast::BinaryOp::BitOr,
            ast::AssignOp::BitXor => ast::BinaryOp::BitXor,
            ast::AssignOp::Shl => ast::BinaryOp::Shl,
            ast::AssignOp::Shr => ast::BinaryOp::Shr,
            ast::AssignOp::Assign => panic!("`=` is not a compound assignment"),
        };
        let right = self.expr(value);
        let result = self.binary(op, ir::Operand::Local(local), right, ty, op_span);
        self.emit(ir::Inst::Assign(local, ir::Value::Use(result)));
    }

    /// The variable that the assignment `node` assigns.
    pub(crate) fn target(&self, node: ast::NodeId) -> Binding {
        let id = symbol(self.cx.analysis, node);
        *self
            .bindings
            .get(&id)
            .expect("an assigned variable is lowered before the assignment")
    }

    /// `if` with its `else if` branches and its `else`: each condition is
    /// tested in turn, and the first that holds selects its block.
    fn if_stmt(&mut self, if_stmt: &ast::If) {
        // The blocks that complete and continue after the statement.
        let mut completed = Vec::new();
        for branch in &if_stmt.branches {
            let cond = self.expr(&branch.cond);
            let then = self.new_block();
            let otherwise = self.new_block();
            self.branch(cond, then, otherwise);
            self.switch_to(then);
            self.stmts(&branch.block.stmts);
            completed.extend(self.open_block());
            self.switch_to(otherwise);
        }
        if let Some(block) = &if_stmt.else_block {
            self.stmts(&block.stmts);
            completed.extend(self.open_block());
            let end = self.new_block();
            self.goto_from(&completed, end);
            self.switch_to(end);
        } else {
            // Without an `else`, control continues in the block reached
            // when no condition holds, which is new and still empty.
            let end = self.open_block().expect("a new block is open");
            self.goto_from(&completed, end);
        }
    }

    /// `while`: the condition is tested before each iteration, in a block
    /// of its own that `continue` goes to; `break` goes to the block after
    /// the loop.
    fn while_stmt(&mut self, cond: &ast::Expr, body: &ast::Block) {
        let test = self.new_block();
        self.terminate(ir::Terminator::Goto(test));
        self.switch_to(test);
        let cond = self.expr(cond);
        let iteration = self.new_block();
        let exit = self.new_block();
        self.branch(cond, iteration, exit);
        self.switch_to(iteration);
        self.loops.push((test, exit));
        self.stmts(&body.stmts);
        self.loops.pop();
        self.terminate(ir::Terminator::Goto(test));
        self.switch_to(exit);
    }

    /// The blocks that `continue` and `break` go to in the innermost loop.
    fn innermost_loop(&self) -> (ir::BlockId, ir::BlockId) {
        *self
            .loops
            .last()
            .expect("`break` and `continue` are inside loops in a checked program")
    }
}
