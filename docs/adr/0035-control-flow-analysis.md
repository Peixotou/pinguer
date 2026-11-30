# 0035. Control-flow analysis

- Status: Accepted
- Date: 2026-11-28

## Context

A function with a non-unit return type must return a value on every path,
and `break` and `continue` are errors outside a loop
([LANGUAGE_SPECIFICATION.md §6–7](../../specifications/LANGUAGE_SPECIFICATION.md#6-functions-normative-v01)).
TYPE_SYSTEM.md §2 gives the compiler an internal never type for expressions
that never produce a value; in v0.1 no expression is such: `return`,
`break` and `continue` are statements, and no function is known never to
return. The specification does not say whether `while true { … }` can
complete.

## Decision

* **Divergence of statements, not a type.** The analysis computes, for each
  statement, whether control can continue after it. `return` cannot;
  `break` and `continue` cannot either, within their loop. A block cannot
  complete if one of its statements cannot; an `if` cannot complete if it
  has an `else` and none of its branches can. Since no expression has the
  never type, the type representation has no variant for it; one is added
  with the first construct that needs it.
* **Loops.** A `while` statement can always complete: its condition is an
  expression, and the analysis does not evaluate it, so `while true` is
  treated like any other loop. A function that ends with one still needs a
  `return` after it.
* **Missing returns** are reported at the declared return type. The closing
  `}` of the body would be a better place, but the tree does not record
  whether it was written: in a file with syntax errors, the body's span may
  end at another token.
* **Loop context.** `break` and `continue` outside a `while` body are
  reported; inside one, they apply to the innermost loop.
* **No warnings for unreachable code**: the specification has none.

## Alternatives considered

* **Treating `while true` without `break` as unable to complete**, as Java
  does: accepts more programs, but makes the analysis depend on constant
  conditions, which the specification does not mention. It remains open
  for the maintainer.
* **A never type on statements**: the same information with a type that no
  expression can have.

## Consequences

* PIR lowering can rely on every path of a non-unit function ending in a
  `return`.
* Adding `loop`, `panic` or functions returning `never` means adding the
  never type and teaching the analysis about it.
