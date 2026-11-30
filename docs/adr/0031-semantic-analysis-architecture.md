# 0031. Semantic analysis architecture

- Status: Accepted
- Date: 2026-11-28
- Refines: [ADR-0004](0004-intermediate-representations.md) (AST with side tables)

## Context

Phase 03 checks the v0.1 rules that the grammar does not express: name
resolution and scopes ([LANGUAGE_SPECIFICATION.md §5](../../specifications/LANGUAGE_SPECIFICATION.md#5-declarations-and-bindings-normative-v01)),
imports ([MODULE_SYSTEM.md §1](../../specifications/MODULE_SYSTEM.md#1-imports-in-v01-normative-v01)),
types, literals, operators and conversions
([TYPE_SYSTEM.md §1–8](../../specifications/TYPE_SYSTEM.md)), constant
expressions ([METAPROGRAMMING.md §1](../../specifications/METAPROGRAMMING.md#1-constant-expressions-normative-v01)),
control flow and the entry point. ADR-0004 decided that the AST is not
rewritten: semantic results are side tables keyed by node IDs, and
ADR-0028 made the IDs dense, so a table can be a vector indexed by ID.

COMPILER_ARCHITECTURE.md planned `compiler/semantic` and `compiler/types`,
to be merged if the boundary proved artificial. In v0.1 every type is a
primitive: the type representation is one small enum, used only by the
checker and its consumers.

## Decision

* **One crate, `compiler/semantic` (`pinguer_semantic`).** It depends on
  `pinguer_source`, `pinguer_diagnostics` and `pinguer_ast`; it does not
  depend on tokens or on the parser. Types live in it: a separate crate for
  one enum would only add a boundary to maintain.
* **Input and output.** `analyze` takes a parsed file and the diagnostics
  collection and returns an `Analysis`: the symbols, and per-node tables
  of the type of each expression and type node and of the symbol that each
  reference denotes or each declaration declares. Constant values and
  function signatures belong to their symbols. Nothing in it refers to
  LLVM or to any other backend.
* **Passes.**
  1. *Collection*: every top-level item becomes a symbol, so that
     functions and constants are visible throughout the file whatever
     their order; imports are resolved against the standard library;
     duplicate names are reported.
  2. *Signatures*: the types written in parameters, return types and
     constant annotations are resolved.
  3. *Constants*: top-level constant initializers are checked and
     evaluated in dependency order, which also finds cycles.
  4. *Bodies*: one walk over each function body resolves names, assigns
     types, checks mutability and calls, and analyses control flow:
     resolution and typing depend on the same scopes, and local bindings
     are visible only after their declaration, so a single walk in source
     order does both.
  5. *Entry point*: `main` is checked.
* **Symbols.** A `SymbolId` is an index into the analysis's symbol vector,
  assigned in the order declarations are met, so the same input always
  produces the same IDs. A symbol records its kind (function, constant,
  `let`, `var`, parameter, module or standard library function), its name,
  its type and the span and node ID of its declaration.
* **Scopes.** The top level is one map from name to symbol. Local
  bindings are kept in a map from name to a stack of the declarations that
  are visible, each with the depth of the scope that declared it, and each
  scope records the names it declared so that leaving it pops them:
  declaring, looking up and leaving cost constant time per name, whatever
  the number of bindings. Scopes leave no trace in the result; a reference
  records the symbol it resolved to.
* **Determinism.** Maps are only looked up, never iterated to produce
  output. Symbols are numbered in the order in which the passes meet the
  declarations, and diagnostics are reported pass by pass, each pass in
  source order except the constants, which are checked in dependency
  order.
* **Errors.** An analysis with errors still returns complete tables: nodes
  that could not be typed have the error type (ADR-0034).

## Alternatives considered

* **Separate `compiler/types` crate**: no second consumer of the type
  representation exists yet; it can be split out when generics make types a
  subject of their own.
* **A resolution pass before a typing pass**: two walks with the same
  scope logic, and the resolver would have to store scope information for
  the typer.
* **A scope tree with parent links searched upwards**: lookup cost grows
  with the depth and the number of bindings in each scope.
* **Rewriting the AST into a typed tree**: rejected by ADR-0004; the side
  tables keep the tree as the parser produced it.

## Consequences

* PIR lowering reads the tree and the `Analysis` together; every
  expression of a program without errors has a type other than the error
  type, and every name a symbol.
* Adding user-defined types means adding variants to the type
  representation and a type namespace with declarations; the pass order
  stays.
