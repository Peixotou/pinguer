//! The entry point (ADR-0031, pass 5).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::Span;

use crate::{Analyzer, SymbolId, SymbolKind, Type};

impl<'a> Analyzer<'a> {
    /// Checks that the program has an entry point: a function named `main`
    /// that takes no parameters and returns no value
    /// (LANGUAGE_SPECIFICATION.md §3). Returns its symbol when it is valid.
    pub(crate) fn entry(&mut self, file: &'a ast::File) -> Option<SymbolId> {
        let Some(&id) = self.top.get("main") else {
            let end = Span::new(file.span.file, file.span.end, file.span.end);
            self.diagnostics.push(
                Diagnostic::error("no `main` function")
                    .with_code(codes::MISSING_MAIN)
                    .with_primary(end, "the program has no entry point")
                    .with_note(
                        "a program starts by calling its function `main`, which takes no parameters and returns no value",
                    ),
            );
            return None;
        };
        let symbol = &self.symbols[id.index()];
        let what = match symbol.kind {
            SymbolKind::Function => return self.main_signature(file, id),
            // An unknown module is already reported.
            SymbolKind::Module(None) => return None,
            SymbolKind::Module(Some(_)) => "a module",
            // The other top-level declarations are constants.
            _ => "a constant",
        };
        let span = symbol.span;
        self.diagnostics.push(
            Diagnostic::error("`main` must be a function")
                .with_code(codes::MISSING_MAIN)
                .with_primary(span, format!("`main` is {what}"))
                .with_note("the entry point of a program is its function `main`"),
        );
        None
    }

    /// `main` takes no parameters and returns `()`: nothing calls it with
    /// arguments, and nothing receives its result.
    fn main_signature(&mut self, file: &'a ast::File, id: SymbolId) -> Option<SymbolId> {
        let node = self.symbols[id.index()].node;
        let func = file.items.iter().find_map(|item| match &item.kind {
            ast::ItemKind::Func(func) if Some(item.id) == node => Some(func),
            _ => None,
        })?;
        let mut valid = true;
        if let (Some(first), Some(last)) = (func.params.first(), func.params.last()) {
            valid = false;
            self.diagnostics.push(
                Diagnostic::error("`main` cannot have parameters")
                    .with_code(codes::INVALID_MAIN_SIGNATURE)
                    .with_primary(
                        first.span.to(last.span),
                        "the entry point takes no arguments",
                    ),
            );
        }
        if let Some(ret) = &func.ret {
            match self.types[ret.id.index()].unwrap_or(Type::Error) {
                Type::Unit => {}
                // An unknown type is already reported.
                Type::Error => valid = false,
                ty => {
                    valid = false;
                    self.diagnostics.push(
                        Diagnostic::error("`main` cannot return a value")
                            .with_code(codes::INVALID_MAIN_SIGNATURE)
                            .with_primary(ret.span, format!("declared to return `{ty}`"))
                            .with_note("when `main` returns, the process exits with status 0"),
                    );
                }
            }
        }
        valid.then_some(id)
    }
}
