# 0034. Semantic error propagation

- Status: Accepted
- Date: 2026-11-28

## Context

One mistake should produce one diagnostic. An undefined name, an unknown
type or a literal out of range would otherwise make every expression that
uses the result report a type mismatch, and the error nodes of a tree that
the parser recovered would be reported again. Independent mistakes must
still all be reported ([COMPILER_ARCHITECTURE.md §3.2](../architecture/COMPILER_ARCHITECTURE.md#32-error-recovery)).

## Decision

* **An error type.** An expression, type or symbol whose type cannot be
  determined because of a reported problem gets the error type. It is not
  the unit type and not a never type: it means "already reported".
* **No diagnostics about the error type.** Every check accepts the error
  type silently: a mismatch, an invalid operand, a call or an argument
  involving it is not reported, and an operation with an error operand has
  the error type unless its result type does not depend on the operands,
  as for comparisons and logical operators, which are `bool`.
* **Error nodes** of the syntax tree have been reported by the lexer or the
  parser (ADR-0029); the analysis skips them and gives them the error type.
* **Symbols keep their declared type.** A binding whose initializer has an
  error keeps its annotated type, so later uses are still checked; without
  an annotation it gets the error type. A function's signature comes from
  its declaration alone, so errors in its body do not affect its callers.
* **Constants.** A constant whose initializer cannot be evaluated has no
  value; references to it are typed but not folded, and constant
  expressions that use it are not evaluated further.
* **What is still reported**: problems that do not involve an erroneous
  part, in the same expression or elsewhere. In `f(undefined, 1.5)` with
  `f(a: int, b: int)`, both the undefined name and the `1.5` are reported.

## Alternatives considered

* **Stopping a function at its first error**: hides independent errors in
  the rest of the function.
* **Typing an erroneous expression as `int`**: makes later code report
  mismatches that are only consequences.

## Consequences

* The command-line driver runs the analysis only on files without lexical
  or syntax errors, as COMPILATION_MODEL.md §3 requires, but the analysis
  accepts any tree the parser produces, so tools can run it on code being
  edited.
* A program without diagnostics has no error types in its tables.
