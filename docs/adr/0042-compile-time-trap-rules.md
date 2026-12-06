# 0042. Compile-time trap rules

- Status: Accepted
- Date: 2026-12-05
- Resolves: the specification conflict recorded by [ADR-0033](0033-constant-evaluation.md)

## Context

TYPE_SYSTEM.md sections 6.1 and 7 described trapping operations with constant
operands as compile-time errors without a reachability qualification.
METAPROGRAMMING.md section 1 qualified ordinary-code errors by certainty of
execution. ADR-0033 recorded the conflict and implemented the latter policy;
its pass design and evaluation order did not settle the normative difference.

The maintainer approved harmonizing these rules during the independent
compiler audit on 2026-12-05. This decision records that approval and adopts
the existing structural policy, without extending branch folding or
interprocedural constant evaluation.

## Decision

* **Constant initializers.** Evaluate every `const` initializer with the
  run-time semantics, preserving left-to-right operand evaluation, left
  folds and logical short-circuiting. Report its first evaluated operation
  that traps and stop evaluating that initializer. A skipped operation
  does not trap. A local constant initializer is evaluated even when its
  declaration occurs in an unreachable statement or an untaken branch.
* **Ordinary code.** Report only the first trapping constant operation
  certain to execute in each function, using ADR-0033's structural
  definition. Function-body statements, blocks nested only through blocks,
  the first `if` condition and a `while` condition qualify when reachable
  under LANGUAGE_SPECIFICATION.md section 7. Branch bodies, loop bodies and
  later conditions do not qualify, even when the branch condition is known.
* **Barriers and order.** A preceding `return`, including a conditional
  one, prevents later operations from being certain. Within expressions,
  preserve evaluation order and the constant prefix of a left-folded
  chain. Right logical operands qualify only among the leading constant
  operands of their chain and only when short-circuiting reaches them.
  No operation after the first ordinary-code trap is certain.
* **Coverage.** Apply the rule equally to arithmetic, shifts and checked
  conversions. Keep run-time checks on operations not rejected at compile
  time. Check every function without assuming it will be called; do not
  evaluate calls at compile time or infer that callees terminate.
* **Independent errors.** Type checking still covers skipped operands.
  Independent constant initializers can report their own traps, including
  after a reported ordinary-code trap in the same function.

METAPROGRAMMING.md section 1 is the normative definition of this policy;
TYPE_SYSTEM.md sections 6.1 and 7 refer to it. This supersedes their former
unqualified ordinary-code wording. ADR-0033 remains the historical record of
the implementation decision and the conflict that existed at that time.

## Alternatives considered

* **Reject every trapping constant operation wherever it appears.** This
  rejects operations skipped by short-circuiting or inside branches that
  may never execute, contradicting the intended evaluation semantics.
* **Leave every ordinary-code trap to run time.** This loses the existing
  early diagnostic for straightforward errors such as `let x = 1 / 0`.
* **Use more precise branch, loop and callee analysis.** This could recognize
  more certain operations, but would change the accepted-program boundary
  and requires another explicit design decision with tests. It is not
  part of this harmonization.

## Consequences

* The two normative documents now state one policy. The existing semantic
  folding, ordering, short-circuit and error-recovery regressions exercise
  it; this decision does not justify changing their expected results.
* Constant evaluation and generated programs continue to use the same
  checked arithmetic, conversion bounds and trap categories.
* The evaluator's `i128` intermediates use checked multiplication. Unlike
  the historical rationale in ADR-0033, not every product of two v0.1
  integer values fits `i128`: `u64::MAX * u64::MAX` does not. Such a result
  also exceeds its v0.1 destination type and is reported as overflow;
  intermediate representability is not assumed.
* This decision does not add a never type, execute functions at compile
  time, change the control-flow rules, or complete the release criteria.
