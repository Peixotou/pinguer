# Metaprogramming

Status: section 1 is **Normative (v0.1)**; section 3 is **Planned**
([ADR-0020](../docs/adr/0020-compiler-attributes.md)); the rest is **Proposal**.
Implementation: constant expressions (section 1) are evaluated by semantic
analysis ([ADR-0033](../docs/adr/0033-constant-evaluation.md)); the rest is
not started.

## 1. Constant expressions (Normative v0.1)

`const` declarations are evaluated at compile time:

```pinguer
const KIB = 1024
const MIB = KIB * 1024
const LIMIT: u32 = 10 * MIB as u32
```

### 1.1 Constant initializers

A constant expression may contain literals, including the unit literal `()`,
references to other constants, and the arithmetic, bitwise, shift, logical,
comparison and `as` operators. Function
calls are not allowed in v0.1. Evaluation follows exactly the run-time
semantics of the same expression: operands are evaluated from
left to right, operator chains fold from the left, and `&&` and `||` evaluate
their right operands only when needed. The first evaluated operation that
would trap (overflow, division or remainder by zero, an invalid shift or a
failing conversion) is a compile-time error; evaluation of that initializer
stops there. An operation skipped by short-circuiting does not trap.

Every constant initializer is checked, including a local `const` in an
unreachable statement or a branch that does not execute. Independent
constant initializers can each report an error. Type checking covers every
operand, including those skipped during evaluation.

### 1.2 Traps in ordinary code

In ordinary function bodies, the compiler evaluates constant subexpressions
and reports only the first trap certain to execute in each function. Other
trapping operations retain their run-time checks. This rule applies to
arithmetic, shifts and checked conversions alike
([ADR-0042](../docs/adr/0042-compile-time-trap-rules.md)).

For these diagnostics, v0.1 defines certainty structurally, as in ADR-0033:

* The statement is reachable under
  [LANGUAGE_SPECIFICATION.md section 7](LANGUAGE_SPECIFICATION.md#7-control-flow-normative-v01),
  in the function body or in blocks nested in it only through blocks.
  The condition of the first branch of an `if` and the condition of a
  `while` in such a statement count as well.
* Branch bodies, loop bodies and later `else if` conditions are not certain,
  even when a condition is a constant. A preceding `return` in the same
  function, including one inside a branch or loop, makes later operations
  not certain. No interprocedural termination analysis is performed.
* Within an expression, subexpressions and function arguments are considered
  in evaluation order. For a binary chain, the leading constant operands
  are evaluated together as a left fold. An unknown operand does not permit
  reassociation of the surrounding operations.
* Right operands of `&&` and `||` are not certain, except among the leading
  constant operands of their chain. Those are evaluated in order and with
  short-circuiting; operands after the constant prefix are not certain.
* After the first ordinary-code operation certain to trap, no later
  ordinary-code operation in that function is certain. Other type errors
  and errors in independent constant initializers are still reported.

For example, `let x = 1 / 0` in the function body reports division by zero,
as does `let x = true && 1 / 0 == 0`. The division is skipped in
`let x = false && 1 / 0 == 0`. In `if false { let x = 1 / 0 }` it is not
reported at compile time; if such an operation executes in ordinary code,
it traps at run time. A function is checked regardless of whether another
function calls it.

## 2. Compile-time execution (Proposal)

Inspired by Zig's `comptime`, Pinguer may allow ordinary functions to run at
compile time when all their inputs are known:

```pinguer
const TABLE = comptime buildCrcTable()
```

Requirements before adoption:

* A compile-time interpreter that implements exactly the run-time semantics
  (likely by interpreting PIR), including traps.
* Determinism: compile-time code cannot perform I/O, read the clock or access
  the network, so builds are reproducible.
* Resource limits (steps, memory) with clear diagnostics.

Compile-time execution would later enable const generics and generating
lookup tables without build scripts. `comptime` is a reserved keyword.

## 3. Attributes (Planned)

Attributes attach metadata to declarations, using `@`:

```pinguer
@inline
func fast() {
    // ...
}

@test
func additionWorks() {
    // ...
}

@deprecated("use newApi instead")
func oldApi() {
    // ...
}
```

Decision: [ADR-0020](../docs/adr/0020-compiler-attributes.md).

**Syntax.** `@name` or `@name(arguments)` on the lines before a declaration.
A `NEWLINE` after an attribute is ignored. Several attributes may be stacked.
Attributes apply to declarations only, not to statements or expressions.

**Closed set.** Only the attributes below exist; an unknown attribute, an
attribute on a declaration it does not apply to, or invalid arguments are
compile-time errors. User-defined attributes depend on the macro design.

| Attribute | Applies to | Semantics | Restrictions and conflicts | Target |
|---|---|---|---|---|
| `@test` | functions | A test, run by `pinguer test` and excluded from normal builds. | No parameters; returns nothing or a `Result` whose `Err` fails the test. | v0.2 |
| `@bench` | functions | A benchmark, run by a planned `pinguer bench`. | No parameters. Results are measurements, never claims, unless the methodology is documented. | v0.3 |
| `@inline`, `@inline(always)`, `@inline(never)` | functions | Inlining hint; `always` and `never` are requirements. | `@inline(always)` on a recursive function is an error. Never changes behaviour. | v0.2 |
| `@deprecated(message)` | any declaration | Every use produces a warning with `message`. | Message must be a string literal. | v0.2 |
| `@derive(I, …)` | structs, enums | The compiler generates implementations of the listed interfaces. | Only interfaces declared derivable by the standard library; every field must implement them. | v0.4 |
| `@target(os: "…", arch: "…")` | any item | The item exists only when compiling for a matching target. | Excluded items must still parse but are removed before name resolution; tools must analyse every configuration. | v0.4 |
| `@entry` | one function | That function is the program entry point instead of `main`. | At most one per program; same signature rules as `main`; with `@entry` present, `main` is an ordinary function. | v0.4 |
| `@export(symbol)` | functions | Exported with the C calling convention under the exact `symbol` name. | Signature must use C-compatible types ([INTEROPERABILITY.md](INTEROPERABILITY.md)); duplicate symbols are errors. Distinct from visibility (`public`). | v0.4 |
| `@packed` | structs | No padding between fields. | Fields may be unaligned: borrowing a field is forbidden (reads copy the value), a known pitfall in other languages. | v0.5+ |
| `@align(n)` | structs | Minimum alignment `n` bytes. | `n` must be a power of two not smaller than the natural alignment; conflicts with `@packed` are errors. | v0.5+ |

## 4. Macros (Proposal, low priority)

Macros are powerful but harm readability, tooling and compile times. Pinguer
will try to cover the common uses with other features first:

| Need | Intended feature |
|---|---|
| Formatted output | String interpolation checked by the compiler (syntax pending, C6) |
| Derived implementations (equality, hashing, printing) | `@derive(...)` attributes implemented by the compiler |
| Domain-specific code generation | Compile-time execution |

If macros are added, they must be hygienic and operate on syntax trees, not
on text.

## 5. Reflection (Proposal)

Compile-time reflection (inspecting a type's fields during compile-time
execution) may be provided. Run-time reflection is not planned because it
conflicts with dead-code elimination and predictable binary size.
