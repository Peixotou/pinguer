# 0033. Constant evaluation

- Status: Accepted
- Date: 2026-11-28

## Context

A `const` initializer is a constant expression evaluated at compile time
with exactly the run-time semantics, and a condition that would trap at run
time is a compile-time error ([METAPROGRAMMING.md §1](../../specifications/METAPROGRAMMING.md#1-constant-expressions-normative-v01),
[LANGUAGE_SPECIFICATION.md §5](../../specifications/LANGUAGE_SPECIFICATION.md#5-declarations-and-bindings-normative-v01)).
Top-level constants are visible throughout the file, so they may refer to
constants declared later, and cyclic definitions are an error.

For ordinary code the two documents differ. TYPE_SYSTEM.md §6.1 and §7 say
that a trapping operation whose operands are constants is a compile-time
error; METAPROGRAMMING.md §1 says that such an operation in reachable code
is a compile-time error "only when it is certain to execute, and otherwise
still traps at run time".

## Decision

* **Constant expressions** are literals, references to constants, and the
  arithmetic, bitwise, shift, comparison and logical operators and `as`
  applied to constant expressions, with parentheses. A call, a module
  member or a reference to a parameter, `let` or `var` binding is not
  constant.
* **Values.** An integer is held as an `i128` with its type, and every
  operation checks its result against the range of that type: overflow is
  never left to Rust's arithmetic, whose behaviour differs between debug
  and release builds. `<<` keeps the bits that fit the type and `>>` is
  arithmetic for signed types and logical for unsigned ones (TYPE_SYSTEM.md
  §6.2). `f32` and `f64` values use Rust's `f32` and `f64` arithmetic, which
  is IEEE 754 binary32 and binary64 with rounding to nearest, ties to even,
  so an `f32` operation is rounded once to `f32`. Booleans, characters and
  strings are held as such.
* **Evaluation** follows the tree: operator chains from left to right
  (ADR-0028), and the right operand of `&&` or `||` only when the left one
  does not decide the result. Type checking covers both operands either way,
  so `false && 1 / 0 == 0` is a valid constant expression whose division is
  never evaluated.
* **Traps** — overflow, division or remainder by zero, the signed minimum
  divided by `-1`, a shift amount out of range, and a conversion of a value
  that the target type cannot represent, NaN included — are compile-time
  errors in constant initializers, reported at the operator.
* **Order.** Top-level constants are evaluated in dependency order, found
  by an iterative depth-first search over the constants each initializer
  refers to, so that a chain of any length needs no recursion. A cycle is
  reported once, at the first constant of the cycle in source order; the
  constants on it get the error type without further diagnostics.
* **Ordinary code** follows METAPROGRAMMING.md §1, the rule specific to
  folding: an operation with constant operands that would trap is a
  compile-time error when it is certain to execute whenever the enclosing
  function runs, and traps at run time otherwise. Certain to execute means:
  in a statement of the function body or of a block nested in it only
  through blocks, reachable (ADR-0035), before any `return`, and not in
  a right operand of `&&`
  or `||`, except among the constant operands that lead a chain of them:
  those are evaluated as at run time, so a right operand among them is
  certain to execute when the operands before it do not decide the result
  (`true && 1 / 0 == 0` is reported, `false && 1 / 0 == 0` is not). The
  condition of an `if` statement's first branch and of a `while` statement
  count as well. Within an expression, subexpressions execute from left to
  right, the operands of a chain as it folds from the left. Branches, loop bodies and later
  conditions do not. Nothing after an operation certain to trap is certain
  to execute, since the trap ends the run: only the first such operation of
  a function is reported.

## Alternatives considered

* **Arbitrary-precision integers**: more than v0.1 needs; `i128` holds every
  value of every v0.1 integer type and the product of two of them.
* **Recursive evaluation of referenced constants on demand**: simple, but a
  long chain of constants would recurse once per constant.
* **Reporting every trap of constant operands as an error, as TYPE_SYSTEM.md
  §6.1 reads**: would reject `if false { let x: i8 = 127 + 1 }`, which
  METAPROGRAMMING.md §1 says traps at run time.

## Consequences

* The reading of the two documents for ordinary code is recorded here and in
  the list of pending decisions; the specification should state one rule.
* PIR lowering does not depend on folding: an operation that is not reported
  traps at run time with the same semantics.
