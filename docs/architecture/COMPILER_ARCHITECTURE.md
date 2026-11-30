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
                │ PIR lowering       │ typed CFG per function                [planned: compiler/ir]
                └─────────┬──────────┘
                          ▼
                ┌────────────────────┐
                │ LLVM codegen       │ textual LLVM IR (.ll)                 [planned: compiler/codegen]
                └─────────┬──────────┘
                          ▼
                     clang (external): optimize, assemble, link → executable
                          ▲
                     pinguer_runtime: static library linked into it        [implemented; linking planned]

 Every stage reports to pinguer_diagnostics (Diagnostic, Diagnostics, renderers) [implemented]
 pinguer_driver runs the front-end stages in order for the CLI             [implemented]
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
| `compiler/driver` | `pinguer_driver` | Implemented: the front-end pipeline, the checked `Program`, targets and artifact paths ([ADR-0037](../adr/0037-compiler-driver.md)) | source, diagnostics, lexer, ast, parser, semantic |
| `runtime` | `pinguer_runtime` | Implemented: the C interface of ABI.md §5, output buffering, number formatting, trap and write-error reports, termination; built as a static library ([ADR-0036](../adr/0036-runtime-architecture.md)) | — |
| `cli` | `pinguer_cli` (binary `pinguer`) | Partially implemented | driver and the front-end stages |

Planned components. A directory is created together with its first real code
([ADR-0023](../adr/0023-no-placeholder-directories.md)); the
names below are the intended locations, not existing directories.

| Directory | Phase | Role | Depends on |
|---|---|---|---|
| `compiler/ir` | 04B | PIR: typed, target-independent control-flow graph ([ADR-0004](../adr/0004-intermediate-representations.md)) | semantic |
| `compiler/codegen` | 04B | PIR to textual LLVM IR, driving `clang` ([ADR-0003](../adr/0003-llvm-via-textual-ir-and-clang.md)) | ir |
| `stdlib` | After v0.1 | Standard library code beyond the compiler's intrinsics; v0.1's `std.io` is `print` and `println`, intrinsics backed by the runtime ([STANDARD_LIBRARY.md](../../specifications/STANDARD_LIBRARY.md)) | — |

A PIR optimizer is deferred: v0.1 relies on LLVM's optimization pipeline.

The **driver** runs the front end for the CLI and gives later stages a
`Program` only when no stage reported an error. The build options, the
location of `clang` and of the runtime library, and temporary files are
added with `pinguer build`, their first user (ADR-0037). The runtime
depends on no compiler crate, and no compiler crate depends on it; only
the driver's tests use it, to compare it with constant evaluation.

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
