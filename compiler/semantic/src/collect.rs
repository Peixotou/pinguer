//! Collection of the top-level declarations (ADR-0031, pass 1).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::Span;

use crate::{Analyzer, Module, SymbolKind};

impl<'a> Analyzer<'a> {
    /// Declares every top-level function, constant and imported module, so
    /// that they are visible throughout the file whatever their order
    /// (LANGUAGE_SPECIFICATION.md §5.1, MODULE_SYSTEM.md §1).
    pub(crate) fn collect(&mut self, file: &'a ast::File) {
        for item in &file.items {
            match &item.kind {
                ast::ItemKind::Func(func) => {
                    self.declare_top(&func.name, SymbolKind::Function, item.id);
                }
                ast::ItemKind::Const(binding) => {
                    self.declare_top(&binding.name, SymbolKind::Const, item.id);
                }
                ast::ItemKind::Import(import) => self.import(import, item.id),
                ast::ItemKind::Error => {}
            }
        }
    }

    /// `import a.b.c` makes the module available as `c` in the whole file.
    /// Only the modules of the standard library exist in v0.1.
    fn import(&mut self, import: &'a ast::Import, node: ast::NodeId) {
        let path: Vec<&str> = import.path.iter().map(|name| &*name.name).collect();
        let module = Module::from_path(&path);
        let (Some(first), Some(last)) = (import.path.first(), import.path.last()) else {
            return;
        };
        let path_span = first.span.to(last.span);
        let kind = SymbolKind::Module(module);
        let Some(&previous) = self.top.get(&*last.name) else {
            if module.is_none() {
                self.unknown_module(&path, path_span);
            }
            let id = self.add_symbol(last, kind, node);
            self.top.insert(&last.name, id);
            return;
        };
        // A name conflict of an unknown module would only repeat that it is
        // unknown.
        let previous = &self.symbols[previous.index()];
        match module {
            None => self.unknown_module(&path, path_span),
            Some(_) if previous.kind == kind => {
                let previous = previous.span;
                self.diagnostics.push(
                    Diagnostic::error(format!("`{}` is imported more than once", path.join(".")))
                        .with_code(codes::DUPLICATE_DECLARATION)
                        .with_primary(path_span, "imported again here")
                        .with_secondary(previous, "first imported here"),
                );
            }
            Some(_) => {
                let previous = previous.span;
                self.duplicate(last, previous);
            }
        }
        self.add_symbol(last, kind, node);
    }

    fn unknown_module(&mut self, path: &[&str], span: Span) {
        self.diagnostics.push(
            Diagnostic::error(format!("unknown module `{}`", path.join(".")))
                .with_code(codes::UNKNOWN_MODULE)
                .with_primary(span, "no such module")
                .with_note("the v0.1 standard library has one module, `std.io`"),
        );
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
