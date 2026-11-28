# 0032. Expected types and literal typing

- Status: Accepted
- Date: 2026-11-28

## Context

A literal has no type of its own: TYPE_SYSTEM.md §5 gives it the type its
context expects, or `int` (integer literals) and `f64` (floating-point
literals) without one, and makes expected types flow from annotations,
parameter types, return types, assignment targets and "the other operand of
a binary operator". In `x + 1` with `x: u16`, the `1` is a `u16`, and so it
is in `1 + x`, where the literal comes first. The checker therefore needs to
know the type of an operand before it checks the operand to its left.

## Decision

* **Checking with an expected type.** Every expression is checked with an
  optional expected type and returns its type. The expectation is only a
  hint for expressions whose type comes from their context; an expression
  that has a type of its own is checked against the expectation by its
  consumer, which reports a mismatch.
* **Adaptive expressions** are those whose type comes from their context:
  integer and floating-point literals, a prefix `-` or `~` applied to one,
  a parenthesized one, and an arithmetic, bitwise or shift chain all of
  whose operands are adaptive. Every other expression has a type of its own:
  names, calls, conversions, comparisons and logical operators.
* **Operator chains.** In a chain of `+ - * / %`, `& | ^` or `<< >>`, every
  operand has the type of the result (TYPE_SYSTEM.md §6), so the chain is
  checked as a whole: the operands that are not adaptive are checked first,
  in source order, and the first of their types becomes the operand type;
  if all operands are adaptive, the operand type is the expected type when
  it suits the operator, and otherwise the default type of the first
  operand's literal. The adaptive operands are then checked with the
  operand type. The comparison and its two operands are typed the same way,
  without an expected type for the operands, since the result is `bool`.
  This decides types only: evaluation stays the left fold of ADR-0028.
* **Integer literals** take an integer type from the context, `int` without
  one, and are an error in a floating-point context (`let x: f64 = 1`). A
  literal that does not fit its type is an error. A prefix `-` applied
  directly to a literal, without parentheses, makes one negative literal for
  this check, so `-128` fits `i8` and `-(128)` does not.
* **Floating-point literals** take `f32` or `f64` from the context, `f64`
  without one, and are an error in an integer context. The digits are
  converted once, by the standard library's correctly rounded parser, to the
  literal's type, so an `f32` literal is not rounded twice; a literal whose
  value rounds to infinity is an error, while one that rounds to a subnormal
  value or to zero is not.
* **Types in diagnostics.** `int` is an alias of `i64`, not a type of its
  own, so diagnostics name `i64`.

## Alternatives considered

* **Unification with type variables** for literals: more general than v0.1
  needs; local expected types give the same results for the specified rules.
* **Typing chains pairwise from the left**: in `1 + x` the literal would be
  typed before `x` is known and default to `int`, contradicting §5.2.

## Consequences

* `let x: u16 = 1 + 2 * 3` types every literal as `u16`; `let y = x + 1`
  types `1` as `u16`, as does `let y = 1 + x`.
* A chain mixing a floating-point literal with an integer operand is a type
  error at the literal, whatever their order.
