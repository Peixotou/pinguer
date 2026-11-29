//! Lexical scopes of local bindings (ADR-0031).

use std::collections::HashMap;

use crate::SymbolId;

/// The local bindings visible at a point of a function body.
///
/// Each name maps to the stack of its visible declarations, innermost last,
/// each with the depth of the scope that declared it; each open scope lists
/// the names it declared, so that leaving it pops exactly those. Declaring,
/// looking up and leaving take constant time per name, whatever the number
/// of bindings and the depth of the nesting.
#[derive(Default)]
pub(crate) struct Locals<'a> {
    names: HashMap<&'a str, Vec<(SymbolId, usize)>>,
    scopes: Vec<Vec<&'a str>>,
}

impl<'a> Locals<'a> {
    pub(crate) fn enter(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub(crate) fn leave(&mut self) {
        for name in self.scopes.pop().unwrap_or_default() {
            if let Some(stack) = self.names.get_mut(name) {
                stack.pop();
                if stack.is_empty() {
                    self.names.remove(name);
                }
            }
        }
    }

    /// Declares `name` in the innermost scope. Returns the declaration that
    /// the same scope already has for it, if any; the new one hides it.
    pub(crate) fn declare(&mut self, name: &'a str, id: SymbolId) -> Option<SymbolId> {
        let depth = self.scopes.len();
        let stack = self.names.entry(name).or_default();
        let previous = stack
            .last()
            .filter(|&&(_, at)| at == depth)
            .map(|&(previous, _)| previous);
        stack.push((id, depth));
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(name);
        }
        previous
    }

    /// Returns the innermost visible declaration of `name`.
    pub(crate) fn lookup(&self, name: &str) -> Option<SymbolId> {
        self.names.get(name)?.last().map(|&(id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(index: usize) -> SymbolId {
        SymbolId::new(index)
    }

    #[test]
    fn inner_scopes_hide_outer_declarations_until_left() {
        let mut locals = Locals::default();
        locals.enter();
        assert_eq!(locals.declare("x", id(0)), None);
        locals.enter();
        assert_eq!(locals.declare("x", id(1)), None, "another scope");
        assert_eq!(locals.lookup("x"), Some(id(1)));
        locals.leave();
        assert_eq!(locals.lookup("x"), Some(id(0)));
        locals.leave();
        assert_eq!(locals.lookup("x"), None);
    }

    #[test]
    fn a_second_declaration_in_one_scope_is_returned() {
        let mut locals = Locals::default();
        locals.enter();
        locals.declare("x", id(0));
        assert_eq!(locals.declare("x", id(1)), Some(id(0)));
        assert_eq!(locals.lookup("x"), Some(id(1)));
        locals.leave();
        assert_eq!(locals.lookup("x"), None);
    }
}
