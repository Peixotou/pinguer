//! Collection of the top-level declarations (ADR-0031, pass 1).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::Span;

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

    /// Declares a top-level name. A second declaration of the same name is
    /// reported and still becomes a symbol, so that its body is analysed,
    /// but references keep denoting the first one.
    fn declare_top(&mut self, name: &'a ast::Ident, kind: SymbolKind, node: ast::NodeId) {
        let id = self.add_symbol(name, kind, node);
        if let Some(&first) = self.top.get(&*name.name) {
            let first = self.symbols[first.index()].span;
            self.duplicate(name, first);
        } else {
            self.top.insert(&name.name, id);
        }
    }

    /// Reports `name`, declared again in a scope where `first` declares it.
    pub(crate) fn duplicate(&mut self, name: &ast::Ident, first: Span) {
        self.diagnostics.push(
            Diagnostic::error(format!("`{}` is declared more than once", name.name))
                .with_code(codes::DUPLICATE_DECLARATION)
                .with_primary(name.span, "declared again here")
                .with_secondary(first, "first declared here"),
        );
    }
}
