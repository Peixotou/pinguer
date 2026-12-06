# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed

- Native builds stage linker output in an exclusively owned directory, so
  a failed build cannot overwrite or delete an existing file at a
  predictable temporary path, including the source itself.
- Delimiter recovery in the lexer takes amortized linear time even with
  deeply nested openers followed by many unmatched closing delimiters.
- Constant string aliases and repeated uses share immutable bytes through
  semantic analysis and PIR, avoiding repeated copies of large literals.
- Source coordinates can represent the 1-based EOF position of a
  maximum-sized file without overflowing; byte spans and the runtime ABI
  retain their existing representations.
- LLVM function identifiers from hand-built PIR are escaped, and names
  containing NUL are rejected by structural validation.
- Implementation status, runtime references and outstanding specification
  differences are described consistently across the documentation.

### Added

- The unit literal `()`, including constant expressions, bindings,
  arguments, returns and identity conversions (ADR-0040).
- `pinguer build --debug` and `pinguer run --debug` select unoptimized
  code; the default remains `-O2` (ADR-0041).
- One normative compile-time trap policy for constant initializers and
  ordinary code, preserving evaluation order and short-circuiting
  (ADR-0042).
- Seeded native differential tests against an independent integer oracle at
  `-O0`, `-O2` and `-O3`, including conversion boundaries and trap guards.
- CI coverage for the minimum supported LLVM clang 16 on Linux x86-64.
- Scalability benchmark medians, minima and maxima, with an adversarial
  delimiter case; diagnostic-code and partial-output-write regressions.

- Language specification drafts for v0.1, initial grammar (`GRAMMAR.ebnf`),
  explicit v0.1 scope, `specifications/OPERATORS.md` (precedence and
  semantics of every operator) and `specifications/FEATURE_MATRIX.md`
  (features by classification and target version).
- Compiler architecture documentation and Architecture Decision Records
  0001–0023. ADR-0011 to ADR-0022 record the syntax decisions: composition
  instead of class inheritance, `public`/`private` visibility, prefix `try`
  instead of postfix `?`, leading-dot line continuation, contextual query
  keywords, `i128`/`u128`/`byte`, `**`, `??`/`?.`, `|>`, compiler
  attributes, fundamental library functions, and the feature classification
  labels.
- Rust workspace with the crates `pinguer_source` (source files, spans),
  `pinguer_diagnostics` (diagnostics, human and JSON renderers) and
  `pinguer_lexer` (complete v0.1 lexer, including the tokens `**`, `**=`,
  `??`, `?.` and `|>` and the reserved keywords `public`, `private`, `try`
  and `class`).
- `pinguer` CLI with `help`, `version` and `debug tokens`; planned commands
  report that they are not available yet.
- Unit, integration, property-style and end-to-end tests.
- GitHub Actions CI for Linux, Windows and macOS.
- Project logo.
- ADR-0024: control characters other than tab and line breaks, and
  U+2028 and U+2029, are rejected anywhere in source text (`P1012`).
  ADR-0025 (proposed) records the options for string interpolation (C6);
  ADR-0026 (proposed) the requirements for locating and invoking `clang`.
- A limit of 100 reported diagnostics per invocation; further diagnostics
  are counted and summarized by a `P0004` note in both formats.
- Scalability tests with inputs of up to 5 MB and a front-end benchmark
  (`cargo bench -p pinguer_cli --bench scalability`), which also reports
  the heap bytes and allocations per node of the syntax tree.
- `pinguer_ast`, the syntax tree with node IDs and spans, and its
  deterministic text rendering. Its layout keeps the heap at 62–75 bytes
  and 1.0 allocation per node on the benchmark's 10 MB inputs that parse
  into trees (ADR-0028).
- `pinguer_parser`, a parser for the complete v0.1 grammar: precedence
  climbing with one node per operator chain, literal decoding, the layout
  rules for `{` and `else`, error recovery at statement and item
  boundaries, syntax diagnostics `P2001`–`P2020` and a nesting limit of
  256 with a tested stack bound. ADR-0027 to ADR-0030 record the design.
- `pinguer debug ast <file>`, which prints the syntax tree; its output
  format is not stable.
- Grammar conformance, precedence, limit, snapshot and robustness tests for
  the parser, and parsing phases in the scalability tests and benchmark.
- Generic parameter and type argument lists in declarations are reported
  as not supported (`P2010`); `f<T>(x)`, parsed as comparisons, gets a note.
- Unclosed delimiters closed at the same token are reported as one
  diagnostic, with at most eight marked delimiters and a count.
- `pinguer_semantic`, the semantic analysis of v0.1 programs, recorded in
  symbols and side tables keyed by node IDs: name resolution, with
  top-level declarations visible throughout the file and block scopes;
  `import std.io` and its functions `print` and `println`; type checking
  of literals, typed from their context, operators, conversions, calls,
  bindings, assignments and statements; missing returns, `break` and
  `continue` outside loops and the entry point; and constant evaluation in
  dependency order, with checked integer arithmetic, IEEE 754
  floating-point arithmetic, cycles and traps reported. Expressions whose
  type cannot be determined get an error type, so that their uses are not
  reported again. Traps of constant operands in function bodies are
  reported where they are certain to execute. Diagnostics `P3001`–`P3009`
  and `P4001`–`P4023`; ADR-0031 to ADR-0035 record the design.
- `pinguer check <file>`, which reports the lexical, syntax and semantic
  errors of a file without generating code.
- Behavioural, stack-limit and robustness tests for the analysis,
  `check` tests for the CLI, semantic scalability tests, and a semantic
  phase and per-node memory of the analysis in the benchmark.
- `pinguer_runtime`, the runtime support library (ADR-0036): the C
  interface of `specifications/ABI.md` §5, buffered standard output, the
  textual representation of every printable type, trap reports with exit
  status 101 and write errors with status 74, built as a static library
  and tested in child processes.
- `pinguer_driver`, the compiler driver (ADR-0037): the front-end pipeline
  that `pinguer check` now uses, the checked `Program` for later stages,
  the six v0.1 targets and the naming and checking of executable paths.
- Specified decisions of the maintainer: a `while` loop whose condition is
  a constant `true` cannot complete without a reachable `break`; the
  notation of printed floating-point values; the reports and exit status
  of traps; write errors on standard output.
- Phase 04 is divided into 04A (runtime and driver) and 04B (PIR, code
  generation, `build` and `run`).
- PIR (ADR-0038) in `pinguer_ir`: typed functions of basic blocks with
  explicit locals, checks before every operation that can trap and trap
  terminators with their location; its text and its validation.
- `pinguer_lower`, which lowers a checked program to PIR: constants
  replaced by their values, `()` values without locals, short-circuit
  operators as branches, and checks of overflow, division and remainder,
  shift amounts and conversions, located at the operation.
- `pinguer_codegen` (ADR-0039), which turns PIR into the text of an LLVM
  IR module: internal functions over allocas, a C `main` around the
  runtime, overflow intrinsics, conversions, a string equality helper and
  the calls of the runtime interface.
- Building executables: the driver finds `clang` as ADR-0026, now
  accepted, specifies (`--clang`, `PINGUER_CLANG`, `PATH`, the platforms'
  defaults; clang 16 or Apple clang 15 or newer), and links the program
  with the runtime library and the native libraries it needs, in a
  private temporary directory, replacing the output only on success.
- `pinguer build <file> [-o <path>]` and `pinguer run <file>`, which exits
  with the program's status; exit status 4 when a program without errors
  cannot be built; `pinguer debug pir` and `pinguer debug llvm`.
  Diagnostics `P6001`–`P6009`.
- Compile-and-run tests: programs built with the real `clang` and run on
  Windows, Linux and macOS in CI, checking their output, every kind of
  trap with its location and status 101, and the build errors; PIR
  snapshots of the examples.
- Every v0.1 trap carries the location of its operation
  (ERROR_HANDLING.md §2).

### Fixed

- Line and column lookup, and therefore `debug tokens`, took time
  proportional to the square of the line length; it no longer depends on
  the line length.
- Diagnostics repeated the whole source line: excerpts now show at most 120
  cells around the labels, and the CLI streams its output instead of
  building it in memory.
- Arguments that are not valid Unicode made the CLI panic; they are now
  accepted as file names and are usage errors elsewhere.
- Command-line errors ignored `--diagnostic-format json`.
- File errors embedded the operating system's localized message in the
  English diagnostic, and a directory was reported as "permission denied"
  on Windows.
- Source files were read completely before their size was checked.
- The `P0002` offset in a file with a byte order mark counted the mark.
- A lone carriage return at the end of a file was cut from excerpts.
- `\u{12G4}` was reported as an unterminated escape; uppercase numeric
  prefixes such as `0XFF` as an invalid suffix; a bidirectional character or
  lone carriage return outside literals produced no token.
- Several invisible characters (soft hyphen, variation selectors, tag
  characters and others) were printed verbatim in diagnostics, and escaping
  a character outside the Basic Multilingual Plane produced invalid JSON.
