//! Semantic analysis for Pinguer.
//!
//! [`analyze`] checks the rules of the v0.1 language that the grammar does
//! not express and records what it learns in side tables keyed by the node
//! IDs of the syntax tree, which it does not modify (ADR-0031 in
//! `docs/adr/`).

mod body;
mod collect;
mod scope;
mod signature;
mod symbol;
mod ty;

use std::collections::HashMap;

use pinguer_ast as ast;
use pinguer_diagnostics::Diagnostics;

pub use symbol::{Module, Symbol, SymbolId, SymbolKind};
pub use ty::Type;

/// The result of analysing one file.
#[derive(Debug)]
pub struct Analysis {
    symbols: Vec<Symbol>,
    /// The symbol that each node refers to or declares, indexed by node ID.
    symbol_of: Vec<Option<SymbolId>>,
    /// The type of each expression and type node, indexed by node ID.
    types: Vec<Option<Type>>,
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
    /// `node` is refers to.
    #[must_use]
    pub fn symbol_of(&self, node: ast::NodeId) -> Option<SymbolId> {
        self.symbol_of.get(node.index()).copied().flatten()
    }

    /// Returns the type of an expression or of a type written in the source.
    #[must_use]
    pub fn type_of(&self, node: ast::NodeId) -> Option<Type> {
        self.types.get(node.index()).copied().flatten()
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
    };
    analyzer.collect(file);
    analyzer.signatures(file);
    analyzer.bodies(file);
    Analysis {
        symbols: analyzer.symbols,
        symbol_of: analyzer.symbol_of,
        types: analyzer.types,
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
            span: name.span,
            node,
        });
        self.symbol_of[node.index()] = Some(id);
        id
    }
}
