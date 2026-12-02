# Compiler Architecture

This document describes how the Pinguer compiler is structured, which parts
exist today and how the planned parts will fit in. The observable behaviour
of compilation is specified in
[COMPILATION_MODEL.md](../../specifications/COMPILATION_MODEL.md); the
reasoning behind the structure is in the [ADRs](../adr/README.md).

## 1. Pipeline

```text
                ┌────────────────────┐
 .pgr file ───▶ │ pinguer_source     │ SourceMap, FileId, Span, line index   [implemented]
                └─────────┬──────────┘
                          ▼
                ┌────────────────────┐
                │ pinguer_lexer      │ Vec<Token>                            [implemented]
                └─────────┬──────────┘
                          ▼
                ┌────────────────────┐
                │ pinguer_parser     │ pinguer_ast::File with NodeIds,       [implemented]
                │                    │ syntax error recovery
                └─────────┬──────────┘
                          ▼
                ┌────────────────────┐
                │ pinguer_semantic   │ name resolution, type checking,       [implemented]
                │                    │ constants, control flow → side tables
                └─────────┬──────────┘
                          ▼
                          ▼  pinguer_driver: Program, only without errors [implemented]
                ┌────────────────────┐
                │ pinguer_lower      │ PIR (pinguer_ir): typed CFG per       [implemented]
                │                    │ function, explicit checks and traps
                └─────────┬──────────┘
                          ▼
                ┌────────────────────┐
                │ pinguer_codegen    │ textual LLVM IR (.ll)                 [implemented]
                └─────────┬──────────┘
                          ▼
                     clang (external): optimize, assemble, link → executable
                          ▲
                     pinguer_runtime: static library linked into it        [implemented]

 Every stage reports to pinguer_diagnostics (Diagnostic, Diagnostics, renderers) [implemented]
 pinguer_driver runs the stages in order, finds clang and the runtime,    [implemented]
 and builds executables for the CLI
```

Stages of a conventional multi-IR compiler pipeline that are **not** separate
components in v0.1, and why ([ADR-0004](../adr/0004-intermediate-representations.md)):

| Conventional stage | v0.1 treatment |
|---|---|
| Token stream | `Vec<Token>`; no separate abstraction is needed. |
| Name resolution, semantic analysis, type checking | One crate, `pinguer_semantic`, whose passes produce side tables keyed by node IDs ([ADR-0031](../adr/0031-semantic-analysis-architecture.md)). |
| High-level IR | Not needed yet; the typed AST serves. Introduced with desugaring-heavy features. |
| Mid-level IR | PIR. |
| Low-level IR | LLVM IR. |
| Optimization | LLVM's pipeline (`clang -O2`). PIR-level passes are added only when a concrete need appears. |
| Object file, linker | Delegated to `clang` ([ADR-0003](../adr/0003-llvm-via-textual-ir-and-clang.md)). |

## 2. Crate map

Existing crates:

| Directory | Crate | Status | Depends on |
|---|---|---|---|
| `compiler/source` | `pinguer_source` | Implemented | — |
| `compiler/diagnostics` | `pinguer_diagnostics` | Implemented | source |
| `compiler/lexer` | `pinguer_lexer` | Implemented | source, diagnostics |
| `compiler/ast` | `pinguer_ast` | Implemented: syntax tree, node IDs, text rendering ([ADR-0028](../adr/0028-ast-representation.md)) | source |
| `compiler/parser` | `pinguer_parser` | Implemented: tokens to AST, recovery and limits ([ADR-0027](../adr/0027-parser-architecture.md) to [ADR-0030](../adr/0030-parser-resource-limits.md)) | source, diagnostics, lexer, ast |
| `compiler/semantic` | `pinguer_semantic` | Implemented: name resolution, type checking, constant evaluation and control-flow checks, recorded in symbols and side tables keyed by node IDs ([ADR-0031](../adr/0031-semantic-analysis-architecture.md) to [ADR-0035](../adr/0035-control-flow-analysis.md)) | source, diagnostics, ast |
| `compiler/ir` | `pinguer_ir` | Implemented: PIR, its text and its validation ([ADR-0038](../adr/0038-pir.md)) | — |
| `compiler/lower` | `pinguer_lower` | Implemented: lowering of a checked program to PIR, with a check before every operation that can trap ([ADR-0038](../adr/0038-pir.md)) | source, ast, semantic, ir |
| `compiler/codegen` | `pinguer_codegen` | Implemented: PIR to the text of an LLVM IR module ([ADR-0039](../adr/0039-code-generation.md)) | ir |
| `compiler/driver` | `pinguer_driver` | Implemented: the pipeline, the checked `Program`, targets and artifact paths ([ADR-0037](../adr/0037-compiler-driver.md)), finding `clang` ([ADR-0026](../adr/0026-locating-and-invoking-clang.md)) and the runtime library, and building executables | source, diagnostics, lexer, ast, parser, semantic, ir, lower, codegen |
| `runtime` | `pinguer_runtime` | Implemented: the C interface of ABI.md §5, output buffering, number formatting, trap and write-error reports, termination; built as a static library ([ADR-0036](../adr/0036-runtime-architecture.md)) | — |
| `cli` | `pinguer_cli` (binary `pinguer`) | Implemented for v0.1: `check`, `build`, `run` and the `debug` commands; the other planned commands report that they are unavailable | driver and the front-end stages |

Planned components. A directory is created together with its first real code
([ADR-0023](../adr/0023-no-placeholder-directories.md)); the
names below are the intended locations, not existing directories.

| Directory | Phase | Role | Depends on |
|---|---|---|---|
| `stdlib` | After v0.1 | Standard library code beyond the compiler's intrinsics; v0.1's `std.io` is `print` and `println`, intrinsics backed by the runtime ([STANDARD_LIBRARY.md](../../specifications/STANDARD_LIBRARY.md)) | — |

A PIR optimizer is deferred: v0.1 relies on LLVM's optimization pipeline.

The **driver** runs the front end for the CLI and gives later stages a
`Program` only when no stage reported an error; the `Program` lowers itself
to PIR and generates LLVM IR. The driver finds `clang` and the runtime
library and builds executables in a private temporary directory
([CLI.md §5](CLI.md#5-building-executables)). The runtime depends on no
compiler crate, and no compiler crate depends on it: it is linked into
programs, and only the driver's tests use it as a library, to compare it
with constant evaluation.

## 3. Cross-cutting design rules

### 3.1 Spans everywhere

Every token, AST node and diagnostic carries a `Span` (file ID plus a byte
range). Spans are 12 bytes and `Copy`. Line and column numbers are computed
only when a diagnostic is rendered.

### 3.2 Error recovery

Each stage reports as many independent errors as possible:

* the lexer produces tokens for invalid input
  ([LEXICAL_STRUCTURE.md §7](../../specifications/LEXICAL_STRUCTURE.md#7-error-recovery));
* the parser synchronizes at statement and item boundaries (`NEWLINE`,
  `;`, `}`, and item keywords at the start of a line) and produces error
  nodes ([ADR-0029](../adr/0029-parser-error-recovery.md));
* semantic analysis gives the *error type* to expressions whose type cannot
  be determined and reports nothing about their uses, which would only be
  consequences of earlier errors
  ([ADR-0034](../adr/0034-semantic-error-propagation.md)); it also analyses
  trees with error nodes, although `pinguer check` runs it only on files
  without lexical or syntax errors.

### 3.3 Determinism

No stage may depend on hash-map iteration order, time, or absolute paths for
its output. Diagnostics are reported in a deterministic order (the lexer sorts
by source position). This underpins reproducible builds and stable test
snapshots.

### 3.4 No panics on user input

Panics are reserved for violated internal invariants (compiler bugs). Any
condition that malformed input can trigger must be a diagnostic. Robustness
tests feed random input to every stage that accepts text
([TESTING_STRATEGY.md](TESTING_STRATEGY.md)).

### 3.5 Backend independence

The front end and PIR know nothing about LLVM. Only `compiler/codegen` emits
LLVM IR. Future backends (WebAssembly, bytecode VM, JIT, embedded, GPU) are
additional consumers of PIR
([COMPILATION_MODEL.md §6](../../specifications/COMPILATION_MODEL.md#6-future-backends-and-modes-proposal)).

### 3.6 Shared with tooling

The formatter and language server will reuse the lexer, parser and semantic
crates. Two consequences for the design of those crates:

* the parser must be able to produce a tree for incomplete code;
* the formatter needs comments, which the lexer currently discards. A
  trivia-preserving mode (or a separate lossless syntax tree, as in
  rust-analyzer) will be decided when the formatter is designed.

## 4. Requirements of the back end (Phase 04B)

PIR lowering and code generation must give every operation the semantics
that constant evaluation gives it (ADR-0033) and that the runtime assumes
(ADR-0036): there is one semantics, which the specification defines.

### 4.1 Input

Lowering receives a `pinguer_driver::Program`, which exists only when no
stage reported an error. It provides, without further analysis:

* the syntax tree, whose node IDs are dense and in pre-order, with no error
  nodes; operator chains are one node each, `first` and the pairs of
  `rest`, folded from the left (ADR-0028);
* `Analysis::type_of` for every expression except callees and the bases of
  member accesses, and for every type written in the source;
* `Analysis::symbol_of` for every name, callee, member access to
  `io.print` or `io.println` (a `Builtin` symbol), assignment statement
  (its target) and declaration; symbols give their kind, type, parameter
  types and, for constants, their value;
* `Program::entry`, the function `main`.

Two forms need care: a prefix `-` applied directly to an integer literal
is one negative literal (TYPE_SYSTEM.md §5.1), whose operand alone may not
fit its type (`-128` in `i8`); and a floating-point literal is parsed
directly at the type of its node. No other information is needed: the
reachability of statements is a property of the control-flow graph that
lowering builds, and the analysis guarantees that every reachable path of
a non-unit function ends with a `return` or in a loop that cannot
complete. Lowering must still end the fall-through after such a loop,
which an unreachable `break` may seem to lead to, for example with LLVM's
`unreachable`.

### 4.2 Operations

* Integer `+`, `-`, `*` and negation trap on results outside the type
  (`integer overflow`); `/` and `%` truncate toward zero, trap on a zero
  divisor (`division by zero`, `remainder by zero`) and on the signed
  minimum divided by −1 (`integer overflow`), `%` included.
* Shifts trap on an amount that is negative or not smaller than the width
  (`shift amount out of range`); `<<` keeps the bits that fit; `>>` is
  arithmetic for signed types and logical for unsigned ones.
* Floating-point arithmetic is IEEE 754 without fast-math flags; `%` is the
  remainder of truncated division (`frem`); comparisons are ordered, except
  `!=`, which is true for NaN.
* Conversions follow TYPE_SYSTEM.md §7: integer to integer and `char` to
  integer trap on values out of range, floating-point to integer truncates
  and traps on NaN and on values out of range, compared with the exact
  powers of two that bound the type (`conversion out of range`); integer to
  floating-point and `f64` to `f32` round to nearest, ties to even.
* Operands and arguments are evaluated from left to right; `&&` and `||`
  evaluate their right operand only when needed.
* `==` and `!=` on strings compare their lengths and bytes, never relying
  on a terminating NUL.
* A trap calls `pinguer_rt_trap` with its kind (ABI.md §5.2), which does
  not return. Optimization must not remove a trap or move it across
  observable behaviour (ERROR_HANDLING.md §2).

### 4.3 Runtime calls and the entry point

* `io.print(x)` calls the `pinguer_rt_print_*` function of `x`'s type,
  with signed integers sign-extended to 64 bits, unsigned ones
  zero-extended, a `bool` as a byte, a `char` as its scalar value and a
  string as its address and byte length; `io.println(x)` then calls
  `pinguer_rt_print_newline`.
* String literals are constant data: their UTF-8 bytes, with their length.
* The generated C `main` calls `pinguer_rt_start`, the Pinguer `main`, and
  returns the result of `pinguer_rt_finish`.
* Stack exhaustion must terminate the process (MEMORY_MODEL.md): frames
  larger than a page need stack probes.

### 4.4 Linking and tools

* An executable links the generated code with the runtime library built
  for its target (`Target::runtime_library`) and with the native libraries
  that Rust's standard library needs there, which
  `rustc --print native-static-libs` lists. Where the compiler finds the
  runtime library is specified with `pinguer build`.
* `clang` is located and run as [ADR-0026](../adr/0026-locating-and-invoking-clang.md)
  requires, without a shell; its failures and the linker's are reported
  with codes in the `P6001`–`P6999` range.
* The default location of executables and the handling of temporary files
  are specified with `pinguer build`; output paths are checked with
  `pinguer_driver::check_output`, and the executable is written to a new
  file and renamed over the output (ADR-0037).
