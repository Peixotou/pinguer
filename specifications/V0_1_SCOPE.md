# Pinguer v0.1 Scope

Status: Normative. This document defines the boundary of the first release.
It also tracks implementation status, which is updated as work progresses.

The first release favours correctness over breadth: a small language that is
fully specified, fully implemented and thoroughly tested.

## 1. In scope for v0.1 (Normative v0.1)

| Feature | Specification | Implementation status |
|---|---|---|
| UTF-8 source files, `.pgr` extension | [LEXICAL_STRUCTURE.md](LEXICAL_STRUCTURE.md) | **Implemented** (loading and validation) |
| Lexical analysis | [LEXICAL_STRUCTURE.md](LEXICAL_STRUCTURE.md) | **Implemented** |
| Source locations and spans | [COMPILATION_MODEL.md](COMPILATION_MODEL.md) | **Implemented** |
| Diagnostics (human and JSON) | [docs/architecture/DIAGNOSTICS.md](../docs/architecture/DIAGNOSTICS.md) | **Implemented** (infrastructure; lexical, syntax and semantic diagnostics) |
| Parsing to an AST with error recovery | [GRAMMAR.ebnf](GRAMMAR.ebnf) | **Implemented** |
| Name resolution | [LANGUAGE_SPECIFICATION.md §5](LANGUAGE_SPECIFICATION.md#5-declarations-and-bindings-normative-v01) | **Implemented** |
| Static type checking with local inference | [TYPE_SYSTEM.md](TYPE_SYSTEM.md) | **Implemented** |
| Primitive types: `bool`, `i8`–`i64`, `u8`–`u64`, `int`, `f32`, `f64`, `char`, `string`, `()` | [TYPE_SYSTEM.md](TYPE_SYSTEM.md) | **Front end implemented** (checked by `pinguer check`; no code generation yet) |
| `let`, `var`, `const` | [LANGUAGE_SPECIFICATION.md §5](LANGUAGE_SPECIFICATION.md#5-declarations-and-bindings-normative-v01) | **Front end implemented** (checked by `pinguer check`; no code generation yet); constants are evaluated |
| Functions, calls, recursion | [LANGUAGE_SPECIFICATION.md §6](LANGUAGE_SPECIFICATION.md#6-functions-normative-v01) | **Front end implemented** (checked by `pinguer check`; no code generation yet) |
| Arithmetic, bitwise, comparison and logical expressions | [TYPE_SYSTEM.md §6](TYPE_SYSTEM.md#6-operators) | **Front end implemented** (checked by `pinguer check`; no code generation yet); evaluated in constant expressions |
| Checked conversions with `as` | [TYPE_SYSTEM.md §7](TYPE_SYSTEM.md#7-conversions) | **Front end implemented** (checked by `pinguer check`; no code generation yet); evaluated in constant expressions |
| `if` / `else`, `while`, `break`, `continue`, `return` | [LANGUAGE_SPECIFICATION.md §7](LANGUAGE_SPECIFICATION.md#7-control-flow-normative-v01) | **Front end implemented** (checked by `pinguer check`; no code generation yet), including missing returns and loop control |
| Immutable string literals, string equality | [TYPE_SYSTEM.md](TYPE_SYSTEM.md#strings) | **Front end implemented** (checked by `pinguer check`; no code generation yet) |
| Traps for overflow, division by zero, invalid conversions | [ERROR_HANDLING.md](ERROR_HANDLING.md#2-traps-normative-v01) | Detected at compile time in constant expressions, and in function bodies where certain to execute ([ADR-0033](../docs/adr/0033-constant-evaluation.md)); reported and terminated by the runtime ([ADR-0036](../docs/adr/0036-runtime-architecture.md)); the run-time checks need code generation |
| `import std.io`; `io.print`, `io.println` | [STANDARD_LIBRARY.md](STANDARD_LIBRARY.md) | **Front end and runtime implemented** (checked by `pinguer check`; output, formatting and write errors in the runtime; no code generation yet) |
| Typed intermediate representation (PIR) | [COMPILATION_MODEL.md](COMPILATION_MODEL.md) | Not started |
| Native executables through LLVM | [COMPILATION_MODEL.md](COMPILATION_MODEL.md) | Not started (toolchain path validated, see ADR-0003) |
| CLI: `version`, `help`, `check`, `build`, `run` | [docs/architecture/CLI.md](../docs/architecture/CLI.md) | `version`, `help`, `check`, `debug tokens` and `debug ast` implemented |
| Automated tests and cross-platform CI | [docs/architecture/TESTING_STRATEGY.md](../docs/architecture/TESTING_STRATEGY.md) | Implemented for existing components |
| Build documentation | [docs/BUILDING.md](../docs/BUILDING.md) | Implemented |

## 2. Explicitly out of scope for v0.1

These features are specified only as **Planned**, **Experimental**, **Proposal**
or **Unresolved** and must
not be presented as available:

* structs, enums, algebraic data types and `match`;
* generics and interfaces;
* `Option`, `Result`, `T?`, `try`, `??` and `?.`;
* `**`, `|>`, `i128`, `u128`, `byte`, attributes and the fundamental
  library functions (`assert`, `panic`, …), which are Planned for later
  versions ([FEATURE_MATRIX.md](FEATURE_MATRIX.md));
* arrays, slices, tuples and collections;
* heap allocation, ownership transfer and references;
* closures and function types as values;
* string concatenation, formatting and interpolation;
* multi-file programs, user modules and packages;
* `async`/`await`, threads, actors;
* `unsafe` code and foreign function interfaces;
* compile-time execution beyond constant expressions, macros and attributes;
* the JIT, WebAssembly, bytecode, embedded and GPU backends;
* the formatter, linter, documentation generator, language server, debugger
  support and package manager.

## 3. Release criteria for v0.1.0

v0.1.0 is released when all of the following hold:

1. Every row in section 1 is implemented.
2. Every normative rule in the specification has at least one positive and,
   where applicable, one negative test.
3. Every diagnostic code has a test that triggers it.
4. The compiler does not panic on any input in the test corpus or during a
   fuzzing campaign of at least 24 CPU-hours on the lexer and parser.
5. The CI matrix (Windows, Linux, macOS; x86-64 and ARM64 where runners are
   available) is green.
6. Compiled test programs produce the expected output and exit status on every
   CI platform.
7. The documentation describes only behaviour that exists.
