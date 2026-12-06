# Roadmap

Pinguer is developed in phases. Each phase has completion criteria; a phase is
done only when its criteria are met and CI is green. Dates are not promised.

## Toward v0.1.0

### Phase 01 — Foundation (complete)

* Toolchain verification.
* Language specification drafts, initial grammar, v0.1 scope.
* Compiler architecture and ADRs.
* Rust workspace: source management, diagnostics (human and JSON), lexer.
* CLI scaffolding: `help`, `version`, `debug tokens`.
* Tests (unit, integration, property-style, end-to-end) and CI.

### Phase 01.5 — Compiler hardening (implemented; scalability verification pending)

* Linear-time line and column lookup; bounded diagnostic excerpts, a
  diagnostic limit and streamed CLI output.
* Bounded reading of source files; arguments that are not valid Unicode;
  command-line errors in the requested diagnostic format; English file
  errors that keep the operating system's message.
* Lexical rules for control characters and Unicode line separators
  (ADR-0024); precise diagnostics for Unicode escapes and numeric prefixes;
  `Unknown` tokens for every rejected character outside literals.
* Specification consistency fixes; decision records for string
  interpolation (ADR-0025) and `clang` discovery (ADR-0026).
* **Done when:** every fix has regression tests, doubling the input size
  roughly doubles the time of every front-end phase up to 10 MB, diagnostic
  output is bounded, and CI is green on all three platforms.

### Phase 02 — Parser and AST (implemented and tested)

* AST with node IDs and spans; parser for the full v0.1 grammar
  (ADR-0027 to ADR-0030).
* Newline handling rules from ADR-0005; reserved-keyword diagnostics.
* Error recovery at statement and item boundaries.
* A nesting limit with a tested stack bound, and checked node IDs.
* `pinguer debug ast <file>`.
* **Done when:** every production has positive and negative tests, AST
  snapshot tests exist, and the parser survives the robustness corpus.

### Phase 03 — Semantic analysis (implemented and tested)

* Name resolution, scopes, imports of `std.io`.
* Type checking: primitive types, literal typing, operators, `as`,
  definite-return and loop-control checks, constant evaluation.
* `pinguer check <file>`.
* **Done when:** every normative rule in TYPE_SYSTEM.md and
  LANGUAGE_SPECIFICATION.md has tests; every diagnostic has a code and test.

### Phase 04 — PIR, code generation and runtime (complete)

Phase 04 is carried out in two parts, and is done when both are.

#### Phase 04A — Runtime and compiler driver (implemented and tested)

* The runtime support library behind a documented C ABI: buffered standard
  output for `std.io.print`/`println`, number formatting, trap reporting and
  process termination.
* A compiler driver that runs the front end and hands only valid programs
  to later stages; the target and artifact contracts of the back end.
* **Done when:** the runtime's output, traps and termination are tested in
  child processes on Windows, Linux and macOS, and `pinguer check` runs
  through the driver.

#### Phase 04B — PIR, code generation and executables (implemented and tested)

* PIR lowering with explicit overflow checks and trap edges.
* Textual LLVM IR generation; locating and invoking `clang`
  ([ADR-0026](docs/adr/0026-locating-and-invoking-clang.md)); linking with
  the runtime.
* `pinguer build` and `pinguer run`.
* **Done when:** compile-and-run tests (stdout, stderr, exit status, every
  trap) pass on Windows, Linux and macOS.

### Independent compiler audit — before Phase 05 (complete with recorded limits)

* Review the existing frontend, semantic analysis, PIR, backend, runtime,
  driver and their contracts independently of their implementation.
* Reproduce defects, correct them with regressions, and repeat the review
  and quality gates on the final revision.
* Reconcile implementation status and approved specification decisions:
  unit literals (ADR-0040), debug compilation (ADR-0041) and compile-time
  traps (ADR-0042).
* Record measured resource behavior, portability limits and remaining
  verification gaps. This audit does not complete Phase 05, its fuzzing
  budget, or the v0.1.0 release criteria.

Production code and its contracts have been reviewed; corrections and the
approved specification changes have regression coverage and passed CI on
Linux x86-64, Windows x86-64 and macOS ARM64, including a separate clang 16
run on Linux. This is not full release approval: the Phase 01.5 scalability
criterion, Apple clang 15 coverage and the AArch64 large-frame probe gap
remain explicit follow-up work.

### Phase 05 — v0.1 hardening and release (not started)

* Fuzzing of lexer and parser (≥ 24 CPU-hours per target).
* Reproducible-build check, documentation review, release builds.
* **Done when:** the release criteria in
  [V0_1_SCOPE.md](specifications/V0_1_SCOPE.md#3-release-criteria-for-v010) hold.

## After v0.1

Every feature, its classification and its tentative target version are
listed in [specifications/FEATURE_MATRIX.md](specifications/FEATURE_MATRIX.md).
Order is tentative and depends on design validation:

1. **v0.2:** structs, enums, `match`, tuples and arrays; `i128`, `u128`,
   `byte`; `**`; `@test`, `@inline`, `@deprecated`; `assert`, `panic`, `exit`.
2. **v0.3:** ownership model and heap types; `Option`, `Result`, `T?`,
   `try`, `??`, `?.` (`Option` and `Result` built in); closures; `@bench`.
3. **v0.4:** generics and interfaces; multi-file modules and packages;
   `public`/`private`; `|>`; `@derive`, `@export`, `@entry`, `@target`.
4. Tooling: formatter, language server, VS Code extension, test runner.
5. **v0.5+:** concurrency model (decision ADR first); C interoperability and
   `unsafe`; `@packed`, `@align`; compile-time execution; query expressions
   (experimental).
6. Additional backends: WebAssembly, JIT, bytecode VM.

## Open questions

| Question | Blocks | Next step |
|---|---|---|
| Minimum supported Rust and LLVM versions | Release | clang 16 and Apple clang 15 are required (ADR-0026); CI includes a clang 16 job, while Apple clang 15 remains unverified and the Rust minimum is undeclared |
| AArch64 large-frame stack probes | Stack-exhaustion guarantees | Linux/macOS large frames lack probes under the current minimum-compatible emission policy (ADR-0039); validate a toolchain-compatible protection strategy before claiming full stack safety |
| Ownership model | Heap types after v0.1 | Prototype per [OWNERSHIP_MODEL.md §6](specifications/OWNERSHIP_MODEL.md#6-validation-plan) |
| Concurrency model | Async features | Prototype and ADR ([CONCURRENCY_MODEL.md](specifications/CONCURRENCY_MODEL.md)) |
| Explicit generic argument syntax | Generics | ADR together with the generics design |
| Coverage-guided fuzzing | v0.1.0 release | `cargo-fuzz` targets for lexer and parser (Phase 05) |
| String interpolation syntax (C6) | v0.1.0 release, if the chosen syntax gives a meaning to text that is valid in v0.1 string literals: that text must be rejected first | Maintainer decision; options and consequences in [ADR-0025](docs/adr/0025-string-interpolation-syntax.md) |
| Other pending syntax decisions (C7, C9, C11, C12) | Their target versions | Maintainer decisions; same table |
| `actions/checkout` pinned by tag rather than commit SHA | Supply-chain hardening | Pin by SHA together with automated update tooling |
