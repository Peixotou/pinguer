# 0040. The unit literal `()`

- Status: Accepted
- Date: 2026-12-05
- Refines: [ADR-0027](0027-parser-architecture.md) and
  [ADR-0028](0028-ast-representation.md)

## Context

TYPE_SYSTEM.md describes `()` as the value of the unit type, also named
`void`. The grammar previously required an expression between parentheses,
so it rejected `()` even though unit values could already be obtained from
function calls, bound, passed and returned. The maintainer approved an
explicit unit literal to reconcile this inconsistency.

## Decision

* `()` is a primary expression of type `()`, also named `void`. It denotes
  the single unit value and is a valid constant expression.
* Its two delimiter tokens may be separated by whitespace or comments.
  Line breaks inside the parentheses are insignificant under the existing
  lexical rules. `()` is a literal leaf; `(())` is a parenthesized unit
  literal. Only the latter adds a grouping level to the nesting limit.
* The AST records `Literal::Unit`, and constant evaluation records the unit
  value explicitly. Lowering uses the existing PIR unit constant. It
  allocates no local or LLVM value for unit, preserving the current
  parameter and return conventions.
* Existing type rules continue to apply: identity conversions to `()` or
  `void` are valid; conversions between unit and another type are invalid.
  Unit is not printable and has no equality, ordering, arithmetic, bitwise
  or logical operators. A unit literal alone is not a call statement.
* This decision adds no tuple syntax. `(,)`, `(value,)` and
  `(first, second)` remain invalid in v0.1. Missing closing parentheses
  retain the existing delimiter diagnostics and recovery.

## Alternatives considered

* Document that only unit-returning calls can produce a unit value. This
  would retain the discrepancy between unit's value notation and the
  expression grammar and make unit constants impossible to write.
* Treat `()` as an empty parenthesized expression. A grouping node requires
  a child, and inventing an omitted expression would complicate the AST
  and error recovery without representing a distinct value.

## Consequences

Unit values can be written directly in constant and binding initializers,
arguments and returns. Empty calls such as `f()` are unchanged: their
parentheses are a call suffix, whereas `f(())` supplies one unit argument.
Compiler representations gain a unit literal/value variant; no runtime
function, runtime ABI change, diagnostic code or dependency is needed.
