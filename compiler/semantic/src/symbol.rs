//! Symbols: what names denote.

use std::num::NonZeroU32;

use pinguer_ast::NodeId;
use pinguer_source::Span;

use crate::{Type, Value};

/// Identifies a symbol of an [`Analysis`](crate::Analysis): an index into
/// its symbols, assigned in the order declarations are met.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId(NonZeroU32);

impl SymbolId {
    /// The symbol at `index`. Stored as `index + 1`, so that an
    /// `Option<SymbolId>` takes no more space than a `SymbolId`.
    pub(crate) fn new(index: usize) -> Self {
        let id = u32::try_from(index + 1).expect("symbols are fewer than nodes");
        Self(NonZeroU32::new(id).expect("index + 1 is not zero"))
    }

    /// Returns the index of the symbol.
    #[must_use]
    pub fn index(self) -> usize {
        self.0.get() as usize - 1
    }
}

/// What kind of entity a symbol is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    /// A function declared with `func`.
    Function,
    /// A constant declared with `const`, at the top level or in a block.
    Const,
    /// An immutable local binding declared with `let`.
    Let,
    /// A mutable local binding declared with `var`.
    Var,
    /// A function parameter, an immutable binding.
    Param,
    /// A module made available by `import`, under the last component of its
    /// path. `None` if the path names no module of the standard library: the
    /// import was reported, and uses of the name are not.
    Module(Option<Module>),
    /// A function of a standard library module.
    Builtin(Builtin),
}

/// A function of the v0.1 standard library (STANDARD_LIBRARY.md §2). The
/// compiler implements it: it accepts one argument of any printable type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// `io.print`
    Print,
    /// `io.println`
    Println,
}

impl Builtin {
    /// Returns the member of `module` called `name`.
    pub(crate) fn member(module: Module, name: &str) -> Option<Builtin> {
        match (module, name) {
            (Module::Io, "print") => Some(Builtin::Print),
            (Module::Io, "println") => Some(Builtin::Println),
            _ => None,
        }
    }
}

/// A module of the v0.1 standard library (STANDARD_LIBRARY.md §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Module {
    /// `std.io`
    Io,
}

impl Module {
    /// Returns the path of the module, as an import writes it.
    #[must_use]
    pub fn path(self) -> &'static str {
        match self {
            Module::Io => "std.io",
        }
    }

    /// Describes the members of the module, for diagnostics.
    pub(crate) fn members(self) -> &'static str {
        match self {
            Module::Io => "the functions `print` and `println`",
        }
    }

    /// Returns the module that an import path names.
    pub(crate) fn from_path(path: &[&str]) -> Option<Module> {
        match path {
            ["std", "io"] => Some(Module::Io),
            _ => None,
        }
    }
}

/// A declared entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    /// The declared name.
    pub name: Box<str>,
    /// What the symbol is.
    pub kind: SymbolKind,
    /// The type of the value the symbol denotes; for a function, its return
    /// type. [`Type::Unit`] for modules.
    pub ty: Type,
    /// The parameter types of a function; empty for every other symbol.
    pub params: Box<[Type]>,
    /// The value of a constant; `None` for every other symbol, and for a
    /// constant whose initializer has an error or traps.
    pub value: Option<Value>,
    /// The span of the name in the declaration.
    pub span: Span,
    /// The declaring node; `None` for the functions of a module, which the
    /// standard library declares.
    pub node: Option<NodeId>,
}
