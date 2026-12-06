//! Lowering of checked programs to PIR (ADR-0038).
//!
//! Lowering follows the syntax tree and the side tables of semantic
//! analysis. It assumes a program without errors, which the driver alone
//! hands on (ADR-0037): finding an error node or an erroneous type means a
//! bug in an earlier stage, and panics.

mod convert;
mod expr;
mod function;
mod ops;
mod stmt;

use std::collections::HashMap;

use pinguer_ast as ast;
use pinguer_ir as ir;
use pinguer_semantic::{Analysis, SymbolId, Type, Value};
use pinguer_source::{SourceFile, Span};

/// Lowers the program `tree`, which semantic analysis (`analysis`) found
/// free of errors, to PIR. `source` is its source file, which names the
/// program and locates its traps.
///
/// # Panics
///
/// If the program has an error.
#[must_use]
pub fn lower(tree: &ast::File, analysis: &Analysis, source: &SourceFile) -> ir::Program {
    let funcs: Vec<(SymbolId, &ast::Func)> = tree
        .items
        .iter()
        .filter_map(|item| match &item.kind {
            ast::ItemKind::Func(func) => Some((symbol(analysis, item.id), func)),
            _ => None,
        })
        .collect();
    let ids = funcs
        .iter()
        .enumerate()
        .map(|(index, (symbol, _))| (*symbol, func_id(index)))
        .collect();
    let cx = Context {
        analysis,
        source,
        functions: ids,
    };
    let functions = funcs
        .iter()
        .map(|(_, func)| function::lower(&cx, func))
        .collect();
    let entry = analysis
        .entry()
        .expect("a checked program has an entry point");
    ir::Program {
        file: source.name().into(),
        functions,
        main: cx.function(entry),
    }
}

/// What lowering a function needs to know about the whole program.
pub(crate) struct Context<'a> {
    pub(crate) analysis: &'a Analysis,
    source: &'a SourceFile,
    functions: HashMap<SymbolId, ir::FuncId>,
}

impl Context<'_> {
    /// The PIR function of a Pinguer function.
    pub(crate) fn function(&self, symbol: SymbolId) -> ir::FuncId {
        *self
            .functions
            .get(&symbol)
            .expect("a called symbol is a function of the file")
    }

    /// The location of the start of `span`, for a trap.
    pub(crate) fn location(&self, span: Span) -> ir::Location {
        let at = self.source.line_col(span.start);
        // A trapping operator starts before EOF. Its zero-based offset is
        // below u32::MAX, so its 1-based coordinates fit the runtime ABI;
        // only an EOF position can need the source manager's extra bit.
        ir::Location {
            line: u32::try_from(at.line).expect("an operator's line fits the runtime ABI"),
            column: u32::try_from(at.column).expect("an operator's column fits the runtime ABI"),
        }
    }

    /// The type of an expression or a type written in the source.
    pub(crate) fn type_of(&self, node: ast::NodeId) -> ir::Ty {
        ty(self
            .analysis
            .type_of(node)
            .expect("a checked expression has a type"))
    }
}

/// The symbol that a declaring node declares or a name refers to.
pub(crate) fn symbol(analysis: &Analysis, node: ast::NodeId) -> SymbolId {
    analysis
        .symbol_of(node)
        .expect("a checked name has a symbol")
}

fn func_id(index: usize) -> ir::FuncId {
    ir::FuncId(u32::try_from(index).expect("functions are fewer than nodes"))
}

/// The PIR type of a Pinguer type.
pub(crate) fn ty(ty: Type) -> ir::Ty {
    match ty {
        Type::Bool => ir::Ty::Bool,
        Type::I8 => ir::Ty::Int(ir::IntTy::I8),
        Type::I16 => ir::Ty::Int(ir::IntTy::I16),
        Type::I32 => ir::Ty::Int(ir::IntTy::I32),
        Type::I64 => ir::Ty::Int(ir::IntTy::I64),
        Type::U8 => ir::Ty::Int(ir::IntTy::U8),
        Type::U16 => ir::Ty::Int(ir::IntTy::U16),
        Type::U32 => ir::Ty::Int(ir::IntTy::U32),
        Type::U64 => ir::Ty::Int(ir::IntTy::U64),
        Type::F32 => ir::Ty::F32,
        Type::F64 => ir::Ty::F64,
        Type::Char => ir::Ty::Char,
        Type::String => ir::Ty::Str,
        Type::Unit => ir::Ty::Unit,
        Type::Error => panic!("the error type in a checked program"),
    }
}

/// The PIR constant of a value of type `ty` computed at compile time.
pub(crate) fn constant(value: &Value, ty: ir::Ty) -> ir::Const {
    match (value, ty) {
        (Value::Unit, ir::Ty::Unit) => ir::Const::Unit,
        (Value::Bool(value), _) => ir::Const::Bool(*value),
        (Value::Int(value), ir::Ty::Int(int)) => ir::Const::Int(*value, int),
        (Value::F32(value), _) => ir::Const::F32(value.to_bits()),
        (Value::F64(value), _) => ir::Const::F64(value.to_bits()),
        (Value::Char(value), _) => ir::Const::Char(*value),
        (Value::String(value), _) => ir::Const::Str(value.clone()),
        (Value::Int(_), _) => panic!("an integer constant of type `{ty}`"),
        (Value::Unit, _) => panic!("a unit constant of type `{ty}`"),
    }
}
