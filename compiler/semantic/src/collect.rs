//! Collection of the top-level declarations (ADR-0031, pass 1).

use pinguer_ast as ast;

use crate::{Analyzer, SymbolKind};

impl<'a> Analyzer<'a> {
    /// Declares every top-level function and constant, so that they are
    /// visible throughout the file whatever their order
    /// (LANGUAGE_SPECIFICATION.md §5.1).
    pub(crate) fn collect(&mut self, file: &'a ast::File) {
        for item in &file.items {
            match &item.kind {
                ast::ItemKind::Func(func) => {
                    self.declare_top(&func.name, SymbolKind::Function, item.id);
                }
                ast::ItemKind::Const(binding) => {
                    self.declare_top(&binding.name, SymbolKind::Const, item.id);
                }
                ast::ItemKind::Import(_) | ast::ItemKind::Error => {}
            }
        }
    }

    fn declare_top(&mut self, name: &'a ast::Ident, kind: SymbolKind, node: ast::NodeId) {
        let id = self.add_symbol(name, kind, node);
        self.top.insert(&name.name, id);
    }
}
