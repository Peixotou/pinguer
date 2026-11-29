//! Types written in declarations (ADR-0031, pass 2).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};

use crate::{Analyzer, Type};

impl Analyzer<'_> {
    /// Resolves the parameter and return types of every function, so that
    /// calls can be checked wherever the function is declared, and the
    /// annotations of top-level constants.
    pub(crate) fn signatures(&mut self, file: &ast::File) {
        for item in &file.items {
            let func = match &item.kind {
                ast::ItemKind::Func(func) => func,
                ast::ItemKind::Const(binding) => {
                    if let Some(ty) = &binding.ty {
                        self.ty(ty);
                    }
                    continue;
                }
                ast::ItemKind::Import(_) | ast::ItemKind::Error => continue,
            };
            let params: Box<[Type]> = func.params.iter().map(|p| self.ty(&p.ty)).collect();
            let ret = func.ret.as_ref().map_or(Type::Unit, |ret| self.ty(ret));
            if let Some(id) = self.symbol_of[item.id.index()] {
                let symbol = &mut self.symbols[id.index()];
                symbol.ty = ret;
                symbol.params = params;
            }
        }
    }

    /// Resolves a type written in the source, in the type namespace, and
    /// records it as the type of its node.
    pub(crate) fn ty(&mut self, ty: &ast::Type) -> Type {
        let resolved = match &ty.kind {
            ast::TypeKind::Unit => Type::Unit,
            ast::TypeKind::Name(name) => Type::from_name(&name.name).unwrap_or_else(|| {
                self.unknown_type(name);
                Type::Error
            }),
        };
        self.types[ty.id.index()] = Some(resolved);
        resolved
    }

    fn unknown_type(&mut self, name: &ast::Ident) {
        let mut diagnostic = Diagnostic::error(format!("unknown type `{}`", name.name))
            .with_code(codes::UNKNOWN_TYPE)
            .with_primary(name.span, "not a type");
        let note = match &*name.name {
            "void" => Some("the unit type is written `()`"),
            "float" => Some("the floating-point types are `f32` and `f64`"),
            "i128" | "u128" | "byte" => Some("this type is planned for a later version"),
            _ => None,
        };
        if let Some(note) = note {
            diagnostic = diagnostic.with_note(note);
        }
        self.diagnostics.push(diagnostic);
    }
}
