//! Semantic analysis for Pinguer.
//!
//! [`analyze`] checks the rules of the v0.1 language that the grammar does
//! not express and records what it learns in side tables keyed by the node
//! IDs of the syntax tree, which it does not modify (ADR-0031 in
//! `docs/adr/`).

mod body;
mod collect;
mod constant;
mod entry;
mod eval;
mod expr;
mod ops;
mod scope;
mod signature;
mod symbol;
mod ty;

use std::collections::HashMap;

use pinguer_ast as ast;
use pinguer_diagnostics::Diagnostics;

pub use eval::Value;
pub use symbol::{Builtin, Module, Symbol, SymbolId, SymbolKind};
pub use ty::Type;

/// The result of analysing one file.
#[derive(Debug)]
pub struct Analysis {
    symbols: Vec<Symbol>,
    /// The symbol that each node refers to or declares, indexed by node ID.
    symbol_of: Vec<Option<SymbolId>>,
    /// The type of each expression and type node, indexed by node ID.
    types: Vec<Option<Type>>,
    /// The function `main`, when it is a valid entry point.
    entry: Option<SymbolId>,
}

impl Analysis {
    /// Returns every symbol, in declaration order.
    #[must_use]
    pub fn symbols(&self) -> &[Symbol] {
        &self.symbols
    }

    /// Returns the symbol `id`.
    ///
    /// # Panics
    ///
    /// Panics if `id` does not belong to this analysis.
    #[must_use]
    pub fn symbol(&self, id: SymbolId) -> &Symbol {
        &self.symbols[id.index()]
    }

    /// Returns the symbol that `node` declares, or the one that the name
    /// `node` refers to.
    #[must_use]
    pub fn symbol_of(&self, node: ast::NodeId) -> Option<SymbolId> {
        self.symbol_of.get(node.index()).copied().flatten()
    }

    /// Returns the type of an expression or of a type written in the source.
    #[must_use]
    pub fn type_of(&self, node: ast::NodeId) -> Option<Type> {
        self.types.get(node.index()).copied().flatten()
    }

    /// Returns the function `main` when the program has a valid entry point
    /// (LANGUAGE_SPECIFICATION.md §3).
    #[must_use]
    pub fn entry(&self) -> Option<SymbolId> {
        self.entry
    }
}

/// Analyses `file`, reporting problems to `diagnostics`. The analysis is
/// complete even then (ADR-0034).
#[must_use]
pub fn analyze(file: &ast::File, diagnostics: &mut Diagnostics) -> Analysis {
    let nodes = file.node_count as usize;
    let mut analyzer = Analyzer {
        diagnostics,
        symbols: Vec::new(),
        symbol_of: vec![None; nodes],
        types: vec![None; nodes],
        top: HashMap::new(),
        locals: scope::Locals::default(),
        builtins: [None; 2],
        ret: (Type::Unit, None),
        loops: Vec::new(),
        reach: body::Flow::Continues,
        quiet: false,
        quiet_trap: false,
        certain: false,
        returned: false,
        trapped: false,
        traps: 0,
    };
    analyzer.collect(file);
    analyzer.signatures(file);
    analyzer.constants(file);
    analyzer.bodies(file);
    let entry = analyzer.entry(file);
    Analysis {
        symbols: analyzer.symbols,
        symbol_of: analyzer.symbol_of,
        types: analyzer.types,
        entry,
    }
}

/// The state of an analysis in progress.
struct Analyzer<'a> {
    diagnostics: &'a mut Diagnostics,
    symbols: Vec<Symbol>,
    symbol_of: Vec<Option<SymbolId>>,
    types: Vec<Option<Type>>,
    /// The top-level names: functions, constants and modules.
    top: HashMap<&'a str, SymbolId>,
    /// The local bindings visible in the function being analysed.
    locals: scope::Locals<'a>,
    /// The symbols of the standard library functions used so far.
    builtins: [Option<SymbolId>; 2],
    /// The return type of the function being analysed, and the span where
    /// it is written.
    ret: (Type, Option<pinguer_source::Span>),
    /// The `while` loops that enclose the statement being analysed, from
    /// the outermost, each with how a `break` leaves it: `Ends` if none is
    /// reachable.
    loops: Vec<body::Flow>,
    /// Whether the statement being analysed is reachable
    /// (LANGUAGE_SPECIFICATION.md §7): `Unknown` if only through a loop
    /// whose condition has an error, `Ends` if not.
    reach: body::Flow,
    /// Whether traps found by constant evaluation are not to be reported:
    /// set while a condition is evaluated a second time.
    quiet: bool,
    /// Whether that evaluation trapped.
    quiet_trap: bool,
    /// Whether the statement being analysed is in the body of its function
    /// or in blocks nested in it only through blocks, so that it executes
    /// whenever the function runs unless a `return` comes first.
    certain: bool,
    /// Whether a `return` statement precedes the statement being analysed
    /// in its function.
    returned: bool,
    /// Whether an operation certain to trap precedes the expression being
    /// analysed in its function, so that nothing after it is certain to
    /// execute.
    trapped: bool,
    /// The number of traps reported by constant evaluation.
    traps: usize,
}

impl Analyzer<'_> {
    /// Adds a symbol declared by `node` and records it as what `node`
    /// declares. Its type is set once it is known.
    fn add_symbol(&mut self, name: &ast::Ident, kind: SymbolKind, node: ast::NodeId) -> SymbolId {
        let id = SymbolId::new(self.symbols.len());
        let ty = match kind {
            SymbolKind::Module(_) => Type::Unit,
            _ => Type::Error,
        };
        self.symbols.push(Symbol {
            name: name.name.clone(),
            kind,
            ty,
            params: Box::new([]),
            value: None,
            span: name.span,
            node: Some(node),
        });
        self.symbol_of[node.index()] = Some(id);
        id
    }

    /// Returns the symbol of a standard library function, declared on first
    /// use at the span of the import that made its module available.
    fn builtin(&mut self, builtin: Builtin, module: SymbolId) -> SymbolId {
        let slot = builtin as usize;
        if let Some(id) = self.builtins[slot] {
            return id;
        }
        let id = SymbolId::new(self.symbols.len());
        let name = match builtin {
            Builtin::Print => "print",
            Builtin::Println => "println",
        };
        let span = self.symbols[module.index()].span;
        self.symbols.push(Symbol {
            name: name.into(),
            kind: SymbolKind::Builtin(builtin),
            ty: Type::Unit,
            params: Box::new([]),
            value: None,
            span,
            node: None,
        });
        self.builtins[slot] = Some(id);
        id
    }
}
