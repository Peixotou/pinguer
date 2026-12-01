# 0039. Code generation

- Status: Accepted
- Date: 2026-12-01

## Context

[ADR-0003](0003-llvm-via-textual-ir-and-clang.md) emits textual LLVM IR and
runs `clang` to optimize, assemble and link it;
[ADR-0038](0038-pir.md) defines PIR, the input of code generation, whose
checks are already explicit; [ADR-0036](0036-runtime-architecture.md) and
[ABI.md §5](../../specifications/ABI.md) define the runtime interface; and
[COMPILER_ARCHITECTURE.md §4](../architecture/COMPILER_ARCHITECTURE.md)
lists what the back end must do. Phase 04B needs the form of the emitted
module and how values, operations and calls map to LLVM IR.

## Decision

* **Crate.** `pinguer_codegen` (`compiler/codegen`) turns a validated PIR
  program into the text of one LLVM IR module for a target triple. It
  depends only on `pinguer_ir`, needs no LLVM library and does no I/O; the
  driver writes the text and runs `clang`.
* **Module.** `source_filename`, the `target triple` and no `datalayout`:
  `clang` supplies the layout of the triple it compiles for, which a
  hand-written layout could contradict. String constants are `private
  unnamed_addr constant` byte arrays, one per distinct string, and the
  name of the source file is one more, for trap locations.
* **Functions.** Each PIR function is an `internal` function named
  `@f<index>.<name>`, with the `nounwind` attribute: nothing unwinds in
  v0.1. The C `main` calls `pinguer_rt_start`, the Pinguer `main` and
  returns the result of `pinguer_rt_finish` (ABI.md §2, §5.2).
* **Locals.** Each PIR local is an `alloca` in an `entry` block, which
  stores the parameters and jumps to the first PIR block; operands are
  loaded where they are used. LLVM's `mem2reg` turns them into registers,
  so code generation needs no SSA construction of its own.
* **Values.** `bool` is `i1`, integers are `iN` whatever their signedness,
  `f32` and `f64` are `float` and `double`, `char` is `i32`, `string` is
  `{ ptr, i64 }` and `()` has no value (ABI.md §1). Floating-point
  constants are written as the hexadecimal bits of a `double`, exactly;
  integers as signed decimals of their width.
* **Operations.** Signedness, which PIR types carry, selects `sdiv` or
  `udiv`, `srem` or `urem`, `ashr` or `lshr`, signed or unsigned
  comparisons and the overflow intrinsics (`llvm.sadd.with.overflow` and
  its siblings). Integer arithmetic has no `nsw` or `nuw` flags, so it
  wraps as PIR specifies; floating-point operations have no fast-math
  flags; ordered comparisons are used, except `!=`, which is `une`.
  `trunc` is `llvm.trunc`; conversions are `sext`, `zext`, `trunc`,
  `sitofp`, `uitofp`, `fptosi`, `fptoui`, `fpext` and `fptrunc`, chosen by
  the types and the signedness of the source. String equality calls an
  internal helper that compares the lengths, then the bytes with
  `memcmp` only if they are equal and not zero.
* **Runtime calls.** Printing converts the value as ABI.md §5.1 requires
  (`bool` to `i8 zeroext`, integers sign- or zero-extended to 64 bits, a
  string as its pointer and length) and calls the `pinguer_rt_print_*`
  function of its type. A trap calls `pinguer_rt_trap` with its kind, the
  file name and the line and column, followed by `unreachable`. Runtime
  functions are declared `nounwind`, and `pinguer_rt_trap` `noreturn`.
* **Stack probes.** On x86-64 Linux and macOS, every function has
  `"probe-stack"="inline-asm"`, so that a frame larger than a page touches
  each page in turn; on Windows, `clang` calls `__chkstk` for such frames
  by default. AArch64 Linux and macOS get no probes: the `clang` versions
  that v0.1 supports do not all implement them there. v0.1 frames hold
  only scalars, and are larger than a page only for functions with
  hundreds of values live at once.
* **Optimization.** `clang` compiles with `-O2`. Traps are calls to an
  external function, which LLVM neither removes nor moves across other
  calls, so optimization keeps the order of output and traps; operations
  that could be undefined (division, shifts, `fptosi`) appear only after
  the checks that guard them, and LLVM does not hoist them above.

## Alternatives considered

* **Emitting SSA directly with `phi` nodes**: smaller unoptimized code,
  but code generation would need dominance analysis, which `mem2reg`
  already provides.
* **A data layout per target in the module**: duplicated knowledge of the
  targets, which `clang` has; a mismatch is reported only as a warning.
* **Constant folding and other optimizations in the code generator**:
  LLVM does them; the code generator stays a translation.
* **Strings passed to internal functions as two arguments**: needed only
  at the C boundary, where ABI.md §5.1 does it.

## Consequences

* Each PIR operation maps to one LLVM instruction or intrinsic call, and
  each check to a comparison and a branch, as ADR-0038 intended.
* The emitted IR is text that tests can compare and that
  `pinguer debug llvm` can print.
* Stack exhaustion in a deep recursion still reaches the guard page and
  terminates the process; on AArch64, a frame larger than a page could
  skip it until stack probes are emitted there too.
