# 0041. Debug compilation

- Status: Accepted
- Date: 2026-12-05

## Context

COMPILATION_MODEL.md section 4 requires unoptimized debug compilation and
an optimized release mode. The driver implemented only `clang -O2`.
The maintainer approved exposing the missing mode during the independent
compiler audit, while preserving the production default.

## Decision

* `pinguer build --debug` and `pinguer run --debug` select `clang -O0`.
  Without the flag, both commands continue to select `-O2`.
* The flag takes no value and may occur once, before or after the source
  path. It is not accepted by `check` or the `debug` inspection commands.
* Driver callers can select `Optimization::Debug` or `Release` through
  `build_with_optimization` and `clang_args_with_optimization`. The existing
  `build` and `clang_args` APIs keep their release defaults.
* Both modes use identical lowering, runtime linkage, trap checks and
  artifact isolation. They differ only in the LLVM optimization level.
  This flag does not select the Rust profile of the compiler or promise
  source-level debugger information.

## Alternatives considered

* Changing the default to `-O0` would change the established build behavior.
* Exposing arbitrary LLVM optimization flags would expand the CLI without
  helping the two modes required by v0.1.
* Overloading the existing `debug` command would confuse compilation with
  the token, syntax-tree and IR inspection commands.

## Consequences

The CLI tests build and run with the flag and reject duplicates or an
inline value. Driver tests check the precise clang argument difference for
every target. Native differential tests compare observable behavior at
`-O0`, `-O2` and `-O3`; `-O3` remains a test harness setting, not a CLI mode.
