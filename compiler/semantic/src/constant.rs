//! Top-level constants (ADR-0033, pass 3).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, codes};
use pinguer_source::Span;

use crate::{Analyzer, SymbolId, SymbolKind, Type};

/// A top-level constant declaration.
struct Constant<'a> {
    symbol: SymbolId,
    binding: &'a ast::Binding,
    /// The constants that its initializer refers to, as indexes into the
    /// list of constants, with the span of each reference, in source order.
    deps: Vec<(usize, Span)>,
}

impl<'a> Analyzer<'a> {
    /// Checks the initializers of the top-level constants in dependency
    /// order, so that the type of a constant is known wherever it is used,
    /// whatever the order of the declarations.
    ///
    /// The order comes from the strongly connected components of the graph
    /// of references between constants, found by Tarjan's algorithm with an
    /// explicit stack: a chain of constants of any length needs no
    /// recursion, and the cost is linear in the number of constants and
    /// references. A component is complete only after every component it
    /// refers to, and one with more than one constant, or with a constant
    /// that refers to itself, is a cycle.
    pub(crate) fn constants(&mut self, file: &'a ast::File) {
        const NONE: usize = usize::MAX;
        let mut index_of = vec![NONE; self.symbols.len()];
        let mut constants = Vec::new();
        for item in &file.items {
            if let (ast::ItemKind::Const(binding), Some(symbol)) =
                (&item.kind, self.symbol_of[item.id.index()])
            {
                index_of[symbol.index()] = constants.len();
                constants.push(Constant {
                    symbol,
                    binding,
                    deps: Vec::new(),
                });
            }
        }
        for constant in &mut constants {
            constant.deps = names(&constant.binding.value)
                .into_iter()
                .filter_map(|name| {
                    let id = self.top.get(&*name.name)?;
                    let index = index_of[id.index()];
                    (index != NONE).then_some((index, name.span))
                })
                .collect();
        }

        let count = constants.len();
        // The order in which the search reached each constant, and the
        // earliest constant still on the stack reachable from it.
        let mut order = vec![NONE; count];
        let mut low = vec![NONE; count];
        let mut on_stack = vec![false; count];
        let mut stack = Vec::new();
        // The constants being searched, each with its next reference.
        let mut path: Vec<(usize, usize)> = Vec::new();
        let mut reached = 0;
        for root in 0..count {
            if order[root] != NONE {
                continue;
            }
            path.push((root, 0));
            order[root] = reached;
            low[root] = reached;
            reached += 1;
            stack.push(root);
            on_stack[root] = true;
            while let Some(&mut (v, ref mut next)) = path.last_mut() {
                if let Some(&(w, _)) = constants[v].deps.get(*next) {
                    *next += 1;
                    if order[w] == NONE {
                        path.push((w, 0));
                        order[w] = reached;
                        low[w] = reached;
                        reached += 1;
                        stack.push(w);
                        on_stack[w] = true;
                    } else if on_stack[w] {
                        low[v] = low[v].min(order[w]);
                    }
                    continue;
                }
                path.pop();
                if let Some(&(parent, _)) = path.last() {
                    low[parent] = low[parent].min(low[v]);
                }
                if low[v] == order[v] {
                    let mut members = Vec::new();
                    while let Some(w) = stack.pop() {
                        on_stack[w] = false;
                        members.push(w);
                        if w == v {
                            break;
                        }
                    }
                    self.component(&constants, &mut members);
                }
            }
        }
    }

    /// Checks the constants of one strongly connected component, all of
    /// whose dependencies outside it are checked. The constants of a cycle
    /// have the error type; the cycle is reported once.
    fn component(&mut self, constants: &[Constant<'a>], members: &mut [usize]) {
        members.sort_unstable();
        let first = members[0];
        let cyclic = members.len() > 1 || constants[first].deps.iter().any(|&(d, _)| d == first);
        if cyclic {
            self.cycle(constants, members);
        }
        for &member in &*members {
            let constant = &constants[member];
            let binding = constant.binding;
            let annotated = binding
                .ty
                .as_ref()
                .map(|ty| self.types[ty.id.index()].unwrap_or(Type::Error));
            let ty = self.initializer(binding, annotated);
            self.require_constant(&binding.value);
            let symbol = constant.symbol.index();
            if cyclic {
                self.symbols[symbol].ty = Type::Error;
            } else {
                self.symbols[symbol].ty = ty;
                self.symbols[symbol].value = self.constant_value(binding, ty);
            }
        }
    }

    /// Reports the parts of a constant initializer that are not constant
    /// expressions (LANGUAGE_SPECIFICATION.md §5, METAPROGRAMMING.md §1):
    /// calls, and references to bindings that are not constants. A name
    /// that is not a value has been reported already. The walk uses an
    /// explicit stack and follows source order.
    pub(crate) fn require_constant(&mut self, expr: &ast::Expr) {
        let mut stack = vec![expr];
        while let Some(expr) = stack.pop() {
            match &expr.kind {
                ast::ExprKind::Call { .. } => self.diagnostics.push(
                    Diagnostic::error("calls are not allowed in constant expressions")
                        .with_code(codes::NOT_CONSTANT)
                        .with_primary(expr.span, "cannot be evaluated at compile time")
                        .with_note(
                            "a constant expression is made of literals, constants, operators and `as`",
                        ),
                ),
                ast::ExprKind::Name(name) => {
                    let Some(id) = self.symbol_of[expr.id.index()] else {
                        continue;
                    };
                    let symbol = &self.symbols[id.index()];
                    let what = match symbol.kind {
                        SymbolKind::Let => "an immutable `let` binding",
                        SymbolKind::Var => "a `var` binding",
                        SymbolKind::Param => "a parameter",
                        _ => continue,
                    };
                    let declared = symbol.span;
                    self.diagnostics.push(
                        Diagnostic::error(format!("`{}` is not a constant", name.name))
                            .with_code(codes::NOT_CONSTANT)
                            .with_primary(
                                expr.span,
                                format!(
                                    "`{}` is {what}, whose value is known only at run time",
                                    name.name
                                ),
                            )
                            .with_secondary(declared, "declared here"),
                    );
                }
                ast::ExprKind::Paren(inner)
                | ast::ExprKind::Unary { operand: inner, .. }
                | ast::ExprKind::Cast { operand: inner, .. } => stack.push(inner),
                ast::ExprKind::Binary { first, rest } => {
                    stack.extend(rest.iter().rev().map(|pair| &pair.operand));
                    stack.push(first);
                }
                ast::ExprKind::Member { .. } | ast::ExprKind::Literal(_) | ast::ExprKind::Error => {}
            }
        }
    }

    /// Reports a cycle at its first constant in source order, and at that
    /// constant's first reference to a constant of the cycle.
    fn cycle(&mut self, constants: &[Constant<'a>], members: &[usize]) {
        let first = &constants[members[0]];
        let name = &self.symbols[first.symbol.index()].name;
        let mut diagnostic =
            Diagnostic::error(format!("constant `{name}` is defined in terms of itself"))
                .with_code(codes::CONSTANT_CYCLE)
                .with_primary(
                    self.symbols[first.symbol.index()].span,
                    "its value depends on itself",
                );
        if let Some(&(dep, span)) = first
            .deps
            .iter()
            .find(|(dep, _)| members.binary_search(dep).is_ok())
        {
            let label = if dep == members[0] {
                format!("`{name}` is used in its own initializer")
            } else {
                let other = &self.symbols[constants[dep].symbol.index()].name;
                format!("`{other}` depends on `{name}`")
            };
            diagnostic = diagnostic.with_secondary(span, label);
        }
        if members.len() > 1 {
            let names: Vec<&str> = members
                .iter()
                .map(|&m| &*self.symbols[constants[m].symbol.index()].name)
                .collect();
            diagnostic = diagnostic.with_note(format!(
                "the constants {} depend on each other",
                list(&names)
            ));
        }
        self.diagnostics.push(diagnostic);
    }
}

/// Lists names for a diagnostic: all of them up to five, and otherwise the
/// first four and how many others there are.
fn list(names: &[&str]) -> String {
    const SHOWN: usize = 4;
    let quote = |name: &&str| format!("`{name}`");
    let join = |names: &[&str]| names.iter().map(quote).collect::<Vec<_>>().join(", ");
    if names.len() > SHOWN + 1 {
        return format!(
            "{} and {} others",
            join(&names[..SHOWN]),
            names.len() - SHOWN
        );
    }
    match names.split_last() {
        Some((last, [])) => quote(last),
        Some((last, rest)) => format!("{} and {}", join(rest), quote(last)),
        None => String::new(),
    }
}

/// The names that `expr` refers to as values, in source order. The walk
/// uses an explicit stack.
fn names(expr: &ast::Expr) -> Vec<&ast::Ident> {
    let mut found = Vec::new();
    let mut stack = vec![expr];
    while let Some(expr) = stack.pop() {
        match &expr.kind {
            ast::ExprKind::Name(name) => found.push(name),
            ast::ExprKind::Paren(inner)
            | ast::ExprKind::Unary { operand: inner, .. }
            | ast::ExprKind::Cast { operand: inner, .. }
            | ast::ExprKind::Member { base: inner, .. } => stack.push(inner),
            ast::ExprKind::Binary { first, rest } => {
                stack.extend(rest.iter().rev().map(|pair| &pair.operand));
                stack.push(first);
            }
            ast::ExprKind::Call { callee, args } => {
                stack.extend(args.iter().rev());
                stack.push(callee);
            }
            ast::ExprKind::Literal(_) | ast::ExprKind::Error => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::list;

    #[test]
    fn lists_name_at_most_five_constants() {
        assert_eq!(list(&["a"]), "`a`");
        assert_eq!(list(&["a", "b"]), "`a` and `b`");
        assert_eq!(
            list(&["a", "b", "c", "d", "e"]),
            "`a`, `b`, `c`, `d` and `e`"
        );
        assert_eq!(
            list(&["a", "b", "c", "d", "e", "f"]),
            "`a`, `b`, `c`, `d` and 2 others"
        );
    }
}
