# Testing Strategy

## 1. Principles

* Every implemented component has tests for valid input, malformed input and
  edge cases. A feature without tests is not done.
* Every normative rule in the specification has a test; every diagnostic code
  has a test that triggers it.
* Tests are deterministic. Randomized tests use fixed seeds and print the
  seed on failure.
* Expected output is written out in full in the test (snapshot style), so
  that any change in diagnostics or token streams is a visible diff in review.

## 2. Current test suite (Phase 04)

| Layer | Location | What it covers |
|---|---|---|
| Unit | `compiler/source/src/lib.rs` | Line/column mapping (LF, CRLF, lone CR, multi-byte characters, end of file), checked against a direct definition at every offset of pseudo-random text; BOM removal and offsets after it; line text keeping lone carriage returns; span operations; UTF-8 validation on load; bounded reading (endless sources, wrong size hints, files at and over a reduced limit); English load errors, including directories |
| Unit | `compiler/diagnostics/src/*.rs` | Code registry uniqueness and ranges; the diagnostic limit and suppression notice; human renderer layout (gutters, multiple labels, multiple files, tabs, empty and multi-line spans, cut excerpts of long lines); escaping of every invisible-character range; JSON rendering and escaping, including surrogate pairs |
| Unit | `compiler/lexer/src/token.rs` | Keyword table consistency |
| Integration | `compiler/lexer/tests/lexer.rs` | Every token kind, newline significance rules, every lexical diagnostic, recovery after errors (including `Unknown` tokens for rejected characters), source ordering of diagnostics, the diagnostic limit |
| Unit | `compiler/ast/src/*.rs` | Rendering of every node kind, escaping of names and values, spans; integer values of up to 128 bits; the sizes of expression and statement nodes on 64-bit targets (ADR-0028) |
| Unit | `compiler/parser/src/*.rs` | Token cursor, the line-break filter, literal decoding (bases, separators, escapes, values that do not fit), node numbering and running out of IDs |
| Integration | `compiler/parser/tests/grammar.rs` | One module per production of GRAMMAR.ebnf, or per group of closely related productions, which makes the module list the traceability matrix between the grammar and the tests: the rendered tree of valid input and the diagnostics of malformed input, every `P2xxx` diagnostic except `P2019` (in `limits.rs`) and `P2020` (a unit test in `compiler/parser/src/lib.rs`), recovery at statement and item boundaries, and every pair of adjacent operators checked against OPERATORS.md |
| Integration | `compiler/parser/tests/limits.rs` | The nesting limit for every kind of construct and for a mix of them, at and past the limit; the stack guarantee of ADR-0030 on a 1 MiB thread; 10,000 nesting levels and unclosed delimiters; the depth of the tree bounded by the nesting limit; unlimited lists |
| Snapshot | `compiler/parser/tests/examples.rs` | The trees of the programs in `examples/`, compared with `compiler/parser/tests/snapshots/` |
| Property | `compiler/parser/tests/robustness.rs` | 8,000 pseudo-random token sequences, including rejected characters and comments with line breaks; every truncation and every single-token deletion of the examples; every truncation of 150 expression statements that are not calls, nested in a block; and 2,000 generated valid programs: no panics, dense pre-order node IDs, a diagnostic for every error node (pointing into the node or at the token after it), no two parser diagnostics at the same span, spans that lie within their parent's and after their previous sibling's, a tree depth within the nesting limit, determinism, and no diagnostics for valid programs. In 400 more generated programs, a rejected character inserted before a random token is the only problem reported |
| Unit | `compiler/semantic/src/*.rs` | Type predicates, ranges and names; scopes (declaration, lookup, shadowing and leaving in constant time); the lists of names in cycle diagnostics |
| Integration | `compiler/semantic/tests/analysis.rs` | One module per area of the specification, which makes the module list the traceability matrix between the normative rules and the tests: literal inference and expected types, every operator family, conversions, calls and `io.print`/`println`, statements, assignments and mutability, returns and missing returns, loop control, names, imports and members, duplicates, the entry point, constants and their dependency order and cycles, constant expressions, the evaluation of every operator family and conversion with each trap, and the reporting of traps certain to execute in function bodies. Every `P3xxx` and `P4xxx` diagnostic, with its labels, and the types, symbols and constant values recorded |
| Integration | `compiler/semantic/tests/limits.rs` | The stack guarantee of ADR-0030 for every recursive walk of the analysis: every kind of construct nested 256 levels deep, and a mix of them, on a 1 MiB thread; the values of constants nested at the limit |
| Property | `compiler/semantic/tests/robustness.rs` | 9,000 pseudo-random token sequences, function bodies and constant initializers; every truncation of the examples and every single-token deletion and replacement in them; 1,500 generated programs with random names, types and operators: no panics, determinism of the analysis and its diagnostics, `P3`/`P4` codes with a primary label inside the file, a type for every expression but callees and member bases, and at least 25 distinct diagnostic codes reached |
| Unit | `compiler/ir/src/*.rs` | The text of PIR (every instruction, terminator and constant form, negative zero and NaN), and invariants that validation checks, broken one at a time: the types of assignments, operands, constants, operations, conversions and printing, locals of type `()`, block targets, branch conditions, returns, calls and the signature of `main` |
| Integration | `compiler/lower/tests/lower.rs` | The PIR of small programs, compared with its full text and validated: calls, bindings and `()` values, constants, `if`, `while`, `break` and `continue` in nested loops, shadowing, unreachable ends and code; each check before an operation that can trap (overflow, division and remainder, the signed minimum by −1, shifts, every conversion family) with its location, and the constants that spare one; short-circuit operators; compound assignment |
| Snapshot | `compiler/lower/tests/examples.rs` | The PIR of the programs in `examples/`, compared with `compiler/lower/tests/snapshots/` |
| Unit | `compiler/codegen/src/*.rs` | Escaping of LLVM strings, integer constants as signed decimals of their bits, the mapping of types, stack probes by target |
| Integration | `compiler/codegen/tests/emit.rs` | The LLVM IR of hand-built PIR: the module of a program, parameters, branches, traps and calls, printing with the conversions of the runtime interface, every instruction selected by signedness, IEEE floating-point operations, overflow intrinsics, string equality and every conversion |
| Unit | `compiler/driver/src/*.rs` | Targets: the host, the triple of each of the six v0.1 targets and the rejection of others, executable formats and file names; the search for `clang` with fake environments, files and version outputs (order, no fallback after an explicit choice, rejected versions, every `clang` diagnostic); version parsing; the arguments of `clang` per target; temporary directories; the runtime library's location; a `clang` that cannot start or fails |
| Integration | `compiler/driver/tests/frontend.rs` | The front-end pipeline: valid programs handed on, no analysis after lexical or syntax errors, programs with semantic errors not handed on, diagnostics identical to the stages run one by one, the diagnostic limit; the examples lowered to valid PIR and to an LLVM module for each of the six targets |
| Integration | `compiler/driver/tests/artifact.rs` | Executable names from Unicode names and names that are not valid Unicode; output paths that are the source under another spelling or, on Unix, through a hard or symbolic link, a directory, in a missing directory or without a file name |
| Integration | `compiler/driver/tests/consistency.rs` | Constant values printed with the runtime's formatting as the specification requires; every kind of runtime trap reported by constant evaluation with its code; and integer overflow, division by zero and remainder by zero named alike at compile time and at run time |
| Unit | `runtime/src/*.rs` | Formatting of every printable type: integers against Rust's, every value up to U+110000 as a `char`, floating-point values at both notation thresholds and at their extremes, and 200,000 random values of each type round-tripping; the output buffer with recording and failing sinks; trap and write-error reports; the bytes of a string from a pointer and a length; the sizes of the interface's types |
| Child process | `runtime/tests/interface.rs` | No harness: starts itself once per scenario and calls the C interface as a generated program would; checks standard output, standard error and exit status for every printable type, output order across buffers, large strings, every trap kind with and without a location, a trap whose flush fails, a closed pipe (status 74), broken preconditions (abort), and on Unix `SIGPIPE` and on Linux `/dev/full` |
| Property | `compiler/lexer/tests/robustness.rs` | 9,000 pseudo-random inputs plus deep nesting: no panics, span invariants, newline invariants, determinism, and limited lexing reporting a prefix of unlimited lexing |
| End-to-end | `cli/tests/cli.rs` | Running the `pinguer` binary: version, help, unavailable commands, usage errors in both formats, arguments that are not valid Unicode, token listing, the syntax tree of valid and invalid files, the PIR and the LLVM IR of a valid program and none for invalid ones, `check` on the examples and on files with semantic, syntax and lexical errors and without `main`, deep nesting, a closed standard output, human and JSON diagnostics, the diagnostic limit, missing, non-UTF-8 and directory inputs |
| Compile and run | `cli/tests/build.rs` | Programs built by `pinguer build` and `pinguer run` with the real `clang` and run: their standard output (hello, the Fibonacci example, values of every printed type and format, operations on values known only at run time), each kind of trap with its location, earlier output flushed and status 101, `run` exiting with the program's status, programs with errors not built, invalid output paths, a missing `clang` or runtime library, usage errors. Run on Windows, Linux and macOS in CI |
| Differential | `cli/tests/differential.rs` | Seeded integer expressions across all v0.1 widths compared with an independent i128 oracle, constant evaluation and native execution at `-O0`, `-O2` and `-O3`; float conversion boundaries, short-circuit order, embedded NUL strings and invalid operations trapping before LLVM poison; child processes have timeouts |
| Scalability | `cli/tests/scalability.rs` | Inputs of up to 5 MB: lexical, syntax and semantic diagnostic output independent of input size, narrow excerpts on long lines, exact positions deep inside long Unicode lines and after many lines, a chain of a million operands and a hundred thousand functions parsed completely; checked completely: a constant chain of a million operands, a hundred thousand functions each calling the previous one, a hundred thousand constants in one dependency chain and a hundred thousand local bindings. No timings are asserted. |
| Benchmark | `runtime/benches/output.rs` | Not a test: times the formatting of a million values of each kind and the buffering of a million lines into a discarding sink |
| Benchmark | `cli/benches/scalability.rs` | Not a test: times reading, loading, indexing, lexing, parsing, semantic analysis, rendering and dropping the tree, position lookup, diagnostic rendering and listing separately for inputs from 10 KB to 10 MB, reports median/minimum/maximum samples and an unmatched-delimiter lexer case, and prints the median growth per doubling, the heap bytes and allocations per node of the syntax tree and the bytes per node of the analysis |

Commands:

```sh
cargo build --workspace --locked   # the runtime library, next to `pinguer`
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
cargo bench -p pinguer_cli --bench scalability   # measurements only
```

Ordinary tests never assert timings, which vary between machines and CI
runners; performance is measured by the benchmark and compared by its
growth ratios. Linear work is expected to approach 2 per doubling; actual
measurements, their spread and nonlinear cases must be assessed before
claiming a scalability criterion is met.

## 3. Planned layers

| Layer | When | Approach |
|---|---|---|
| Type-checking tests | Later | A directory of `.pgr` files annotated with expected diagnostics (`// error[P4001]` comments), checked by a harness. Today the integration tests of `compiler/semantic` state the expected diagnostics next to each input |
| Diagnostic snapshots | Phase 03+ | Full rendered output of every diagnostic; today, tests check the code, message and labels of each |
| LLVM IR snapshots | Phase 04 | Generated `.ll` for small programs |
| Fuzzing | Before v0.1.0 | `cargo-fuzz` (libFuzzer) targets for the lexer and parser; at least 24 CPU-hours per target before release |
| Property-based tests | Later | Considered: `proptest` with shrinking, if the dependency is justified. Today the deterministic generators of the robustness tests check the invariants of the lexer, the parser and the analysis |
| Benchmarks | After codegen | Compile-time benchmarks of the whole pipeline, extending the front-end benchmark; run-time benchmarks only with documented methodology. No performance claims without published measurements. |
| Reproducible builds | Phase 04 | Build twice, compare executables |

Windows Application Control can prevent test executables from running; see
[BUILDING.md](../BUILDING.md#windows).

## 4. Continuous integration

`.github/workflows/ci.yml` runs on every push to `main` or to a branch
under `work/`, and on every pull request. A work branch is verified there
before `main` is fast-forwarded to it, which also serves when a
development machine cannot run test executables (BUILDING.md):

* formatting, Clippy (warnings denied) and documentation build on Linux;
* build and full test suite on Linux x86-64, Windows x86-64 and macOS ARM64.

Linux ARM64 and Windows ARM64 runners will be added when they are available
to the repository.

## 5. Milestone completion criteria

A milestone is complete when:

1. its features match the specification;
2. its tests cover positive, negative and edge cases, and all pass on CI;
3. its diagnostics have codes, tests and documentation;
4. the documentation describes only behaviour that exists.
