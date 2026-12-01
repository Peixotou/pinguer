//! The front end: source text to a checked program
//! (COMPILATION_MODEL.md §3).

use pinguer_ast as ast;
use pinguer_diagnostics::Diagnostics;
use pinguer_semantic::{Analysis, SymbolId};
use pinguer_source::{FileId, SourceMap};

use crate::Target;

/// What the front end produced for one file. It cannot be changed, so a
/// [`Program`] is always the one the stages checked.
#[derive(Debug)]
pub struct Frontend {
    file: FileId,
    tree: ast::File,
    analysis: Option<Analysis>,
    errors: bool,
}

/// Runs the lexer and the parser on `file` and, if they reported no error,
/// semantic analysis: after lexical or syntax errors, it would mostly
/// report consequences of the parser's recovery. Diagnostics are added to
/// `diagnostics` in the order of the stages; errors already in it do not
/// count.
pub fn frontend(map: &SourceMap, file: FileId, diagnostics: &mut Diagnostics) -> Frontend {
    let source = map.file(file);
    let before = diagnostics.error_count();
    let tokens = pinguer_lexer::tokenize(file, source.text(), diagnostics);
    let tree = pinguer_parser::parse(file, source.text(), tokens, diagnostics);
    let analysis = (diagnostics.error_count() == before)
        .then(|| pinguer_semantic::analyze(&tree, diagnostics));
    Frontend {
        file,
        tree,
        analysis,
        errors: diagnostics.error_count() > before,
    }
}

impl Frontend {
    /// The syntax tree, recovered from any syntax errors.
    #[must_use]
    pub fn tree(&self) -> &ast::File {
        &self.tree
    }

    /// The semantic analysis, or `None` if the lexer or the parser
    /// reported an error, after which it is not run.
    #[must_use]
    pub fn analysis(&self) -> Option<&Analysis> {
        self.analysis.as_ref()
    }

    /// Returns `true` if a stage reported an error.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.errors
    }

    /// The checked program, if no stage reported an error; it then has a
    /// valid entry point.
    #[must_use]
    pub fn program(&self) -> Option<Program<'_>> {
        if self.errors {
            return None;
        }
        let analysis = self.analysis.as_ref()?;
        Some(Program {
            file: self.file,
            tree: &self.tree,
            analysis,
            entry: analysis.entry()?,
        })
    }
}

/// A program that every stage of the front end accepted: the only input of
/// code generation (ADR-0037).
#[derive(Clone, Copy, Debug)]
pub struct Program<'a> {
    file: FileId,
    tree: &'a ast::File,
    analysis: &'a Analysis,
    entry: SymbolId,
}

impl<'a> Program<'a> {
    /// The source file of the program.
    #[must_use]
    pub fn file(&self) -> FileId {
        self.file
    }

    /// The syntax tree, without error nodes.
    #[must_use]
    pub fn tree(&self) -> &'a ast::File {
        self.tree
    }

    /// The semantic analysis: the type of every expression, the symbol of
    /// every name and the value of every constant.
    #[must_use]
    pub fn analysis(&self) -> &'a Analysis {
        self.analysis
    }

    /// The function `main`.
    #[must_use]
    pub fn entry(&self) -> SymbolId {
        self.entry
    }

    /// Lowers the program to PIR (ADR-0038), the input of code
    /// generation. `map` must hold the program's source file, which names
    /// the program and locates its traps.
    #[must_use]
    pub fn lower(&self, map: &SourceMap) -> pinguer_ir::Program {
        pinguer_lower::lower(self.tree, self.analysis, map.file(self.file))
    }

    /// Generates the LLVM IR module of the program for `target`
    /// (ADR-0039), from its PIR.
    ///
    /// # Panics
    ///
    /// If lowering produced PIR that is not valid, which is a bug in the
    /// compiler.
    #[must_use]
    pub fn llvm(&self, map: &SourceMap, target: Target) -> String {
        let pir = self.lower(map);
        if let Err(invalid) = pinguer_ir::validate(&pir) {
            panic!("internal compiler error: {invalid}");
        }
        pinguer_codegen::emit(&pir, target.triple())
    }
}
