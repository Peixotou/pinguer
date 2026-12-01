//! Functions: their locals and blocks, built in the order of execution.

use std::collections::HashMap;

use pinguer_ast as ast;
use pinguer_ir as ir;
use pinguer_semantic::SymbolId;
use pinguer_source::Span;

use crate::{Context, symbol};

/// Lowers a function.
pub(crate) fn lower(cx: &Context<'_>, func: &ast::Func) -> ir::Function {
    let ret = func
        .ret
        .as_ref()
        .map_or(ir::Ty::Unit, |ret| cx.type_of(ret.id));
    let mut builder = Builder {
        cx,
        locals: Vec::new(),
        blocks: vec![Pending::default()],
        current: 0,
        bindings: HashMap::new(),
        loops: Vec::new(),
        ret,
    };
    let mut params = 0;
    for param in &func.params {
        let ty = cx.type_of(param.ty.id);
        // A parameter of type `()` has no value to pass.
        let binding = if ty == ir::Ty::Unit {
            Binding::Unit
        } else {
            params += 1;
            Binding::Local(builder.new_local(ty))
        };
        builder
            .bindings
            .insert(symbol(cx.analysis, param.id), binding);
    }
    builder.stmts(&func.body.stmts);
    // The end of the body, if reachable, returns from a unit function;
    // analysis has proved that it is not reachable in another.
    let end = if ret == ir::Ty::Unit {
        ir::Terminator::Return(None)
    } else {
        ir::Terminator::Unreachable
    };
    builder.terminate(end);
    ir::Function {
        name: func.name.name.clone(),
        params,
        ret,
        locals: builder.locals,
        blocks: builder
            .blocks
            .into_iter()
            .map(|block| ir::Block {
                insts: block.insts,
                terminator: block.terminator.unwrap_or(ir::Terminator::Unreachable),
            })
            .collect(),
    }
}

/// A block being built.
#[derive(Default)]
struct Pending {
    insts: Vec<ir::Inst>,
    terminator: Option<ir::Terminator>,
}

/// What a local binding of the source is in PIR.
#[derive(Clone, Copy)]
pub(crate) enum Binding {
    /// A local.
    Local(ir::Local),
    /// Nothing: a binding of type `()`, whose value is `()`.
    Unit,
}

/// Builds the PIR of a function.
pub(crate) struct Builder<'a> {
    pub(crate) cx: &'a Context<'a>,
    locals: Vec<ir::Ty>,
    blocks: Vec<Pending>,
    current: usize,
    pub(crate) bindings: HashMap<SymbolId, Binding>,
    /// For each enclosing loop, the blocks that `continue` and `break` go
    /// to.
    pub(crate) loops: Vec<(ir::BlockId, ir::BlockId)>,
    pub(crate) ret: ir::Ty,
}

impl Builder<'_> {
    /// A new local of type `ty`, which is not `()`.
    pub(crate) fn new_local(&mut self, ty: ir::Ty) -> ir::Local {
        let local = ir::Local(u32::try_from(self.locals.len()).expect("locals fit in u32"));
        self.locals.push(ty);
        local
    }

    /// A new, empty block.
    pub(crate) fn new_block(&mut self) -> ir::BlockId {
        self.blocks.push(Pending::default());
        ir::BlockId(u32::try_from(self.blocks.len() - 1).expect("blocks fit in u32"))
    }

    /// Continues in `block`.
    pub(crate) fn switch_to(&mut self, block: ir::BlockId) {
        self.current = block.0 as usize;
    }

    /// Returns `true` if the current block has its terminator.
    pub(crate) fn terminated(&self) -> bool {
        self.blocks
            .get(self.current)
            .is_some_and(|block| block.terminator.is_some())
    }

    /// Adds an instruction to the current block. After a terminator, code
    /// cannot be reached: it goes to a new block that nothing jumps to.
    pub(crate) fn emit(&mut self, inst: ir::Inst) {
        if self.terminated() {
            let block = self.new_block();
            self.switch_to(block);
        }
        if let Some(block) = self.blocks.get_mut(self.current) {
            block.insts.push(inst);
        }
    }

    /// Ends the current block, unless it is already ended.
    pub(crate) fn terminate(&mut self, terminator: ir::Terminator) {
        if let Some(block) = self.blocks.get_mut(self.current)
            && block.terminator.is_none()
        {
            block.terminator = Some(terminator);
        }
    }

    /// The block being built, if it can still be continued: `None` after a
    /// terminator.
    pub(crate) fn open_block(&self) -> Option<ir::BlockId> {
        (!self.terminated())
            .then(|| ir::BlockId(u32::try_from(self.current).expect("blocks fit in u32")))
    }

    /// Ends each of `blocks` with a jump to `target`.
    pub(crate) fn goto_from(&mut self, blocks: &[ir::BlockId], target: ir::BlockId) {
        for block in blocks {
            if let Some(block) = self.blocks.get_mut(block.0 as usize) {
                block.terminator = Some(ir::Terminator::Goto(target));
            }
        }
    }

    /// Ends the current block with a branch on `cond`; with a jump if
    /// `cond` is a constant.
    pub(crate) fn branch(&mut self, cond: ir::Operand, then: ir::BlockId, otherwise: ir::BlockId) {
        let terminator = match cond {
            ir::Operand::Const(ir::Const::Bool(true)) => ir::Terminator::Goto(then),
            ir::Operand::Const(ir::Const::Bool(false)) => ir::Terminator::Goto(otherwise),
            cond => ir::Terminator::Branch {
                cond,
                then,
                otherwise,
            },
        };
        self.terminate(terminator);
    }

    /// Assigns `value`, of type `ty`, to a new local and returns it.
    pub(crate) fn assign(&mut self, value: ir::Value, ty: ir::Ty) -> ir::Operand {
        let local = self.new_local(ty);
        self.emit(ir::Inst::Assign(local, value));
        ir::Operand::Local(local)
    }

    /// Ends the current block with a trap of kind `trap` at `span` if
    /// `cond` holds, and continues after it otherwise.
    pub(crate) fn trap_if(&mut self, cond: ir::Operand, trap: ir::Trap, span: Span) {
        let fail = self.new_block();
        let next = self.new_block();
        self.branch(cond, fail, next);
        self.switch_to(fail);
        let location = self.cx.location(span);
        self.terminate(ir::Terminator::Trap(trap, location));
        self.switch_to(next);
    }
}
