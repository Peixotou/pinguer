# 0035. Control-flow analysis

- Status: Accepted; amended 2026-11-30 (loops with a constant `true`
  condition)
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
* **Loops.** As in Java, a `while` statement whose condition is a constant
  expression with the value `true` cannot complete unless a reachable
  `break` exits it; a `break` in a nested loop exits only that loop. Every
  other `while` can complete. A `break` is reachable when no earlier
  statement of its block, or of an enclosing block within the loop, cannot
  complete; the branches of an `if` and the body of a `while` are reachable
  when the statement is, whatever their conditions
  (LANGUAGE_SPECIFICATION.md §7). The amendment of 2026-11-30 replaced the
  original rule, under which every `while` could complete, so that a
  function ending with `while true { … }` needed an unreachable `return`
  after it.
* **Erroneous conditions.** Whether a loop can complete is unknown when an
  error was reported in its condition, including a trap certain to
  happen, or when its condition uses a constant that has no value because
  of an error. The statements after it are analysed as reachable, but no
  missing return is reported in consequence (ADR-0034): a missing return
  is reported only when the end of the function is certainly reachable.
  A constant condition whose trap is not reported, because it is not
  certain to happen, is simply not `true`.
* **Missing returns** are reported at the declared return type. The closing
  `}` of the body would be a better place, but the tree does not record
  whether it was written: in a file with syntax errors, the body's span may
  end at another token.
* **Loop context.** `break` and `continue` outside a `while` body are
  reported; inside one, they apply to the innermost loop.
* **No warnings for unreachable code**: the specification has none.

## Alternatives considered

* **Every `while` can complete**, the original rule: needs no constant
  evaluation, but rejects `func f() -> int { while true { return 1 } }`
  without an unreachable `return` after the loop.
* **Only the literal `true`**: purely syntactic, but `while T` with
  `const T = true` would differ from `while true`.
* **Taking `if` conditions into account**: `if true { return }` would end a
  path, but each constant condition would decide what follows it, which
  Java deliberately avoids for `if` so that code can be switched off with a
  constant.
* **A never type on statements**: the same information with a type that no
  expression can have.

## Consequences

* PIR lowering can rely on every path of a non-unit function ending in a
  `return`, and a loop with a constant `true` condition and no reachable
  `break` has no exit edge.
* Unreachable statements are not certain to execute, so traps in them are
  not reported at compile time (ADR-0033).
* Adding `loop`, `panic` or functions returning `never` means adding the
  never type and teaching the analysis about it.
