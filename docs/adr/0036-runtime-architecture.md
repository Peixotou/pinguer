# 0036. Runtime architecture

- Status: Accepted
- Date: 2026-11-30

## Context

A v0.1 program needs a little support code at run time: buffered standard
output for `io.print` and `io.println`, the textual representation of every
printable type ([STANDARD_LIBRARY.md §2](../../specifications/STANDARD_LIBRARY.md#2-the-v01-standard-library-normative-v01)),
the report of traps and write errors, and process termination with the
specified statuses ([ERROR_HANDLING.md §2](../../specifications/ERROR_HANDLING.md#2-traps-normative-v01)).
[ADR-0003](0003-llvm-via-textual-ir-and-clang.md) and
[COMPILATION_MODEL.md §4](../../specifications/COMPILATION_MODEL.md#4-native-code-generation-normative-v01-for-behaviour)
left open whether this code is generated as LLVM IR or written in another
language and linked as a library.

The hardest part is floating-point output: the shortest digits that convert
back to the same value need an algorithm such as Ryū or Grisu with a
fallback, which is impractical to write as hand-generated IR. C's `printf`
does not produce shortest digits and depends on the locale.

v0.1 has no heap, no threads and no objects ([MEMORY_MODEL.md §2](../../specifications/MEMORY_MODEL.md#2-the-v01-memory-model-normative-v01)),
so the runtime has no garbage collector, allocator or object system to
provide.

## Decision

* **A Rust library.** The runtime is the crate `pinguer_runtime` in
  `runtime/`, built as a static library (`staticlib`) that is linked into
  every program, and as an ordinary Rust library for its tests. It is
  shipped with the compiler and versioned with it.
* **A safe core.** Formatting, the output buffer and the reports are safe
  Rust, written as functions of values and byte sinks, so that they are
  unit-tested without starting processes. Number formatting uses the
  standard library's shortest round-trip algorithms, which are
  implemented in Rust and therefore independent of the platform's C
  library and of the locale.
* **One unsafe boundary.** The functions called by generated code are in a
  single module, `abi`, the only one of the library allowed unsafe code
  (its child-process tests also use unsafe code, to call the interface as
  generated code does): an exported,
  unmangled symbol needs `#[unsafe(no_mangle)]`, and the bytes of a
  `string` arrive as a pointer and a length, which only an `unsafe` call
  turns into a slice. The crate denies unsafe code elsewhere instead of
  forbidding it, as ADR-0002 requires for such a crate; every `unsafe`
  block states its precondition. The interface is specified in
  [ABI.md §5](../../specifications/ABI.md).
* **No unwinding.** The exported functions are `extern "C"`, which does not
  unwind: a panic would abort the process. The runtime is written not to
  panic: Clippy's `unwrap_used`, `expect_used` and `panic` lints warn in
  it, and CI, which denies warnings, rejects them.
* **Output.** Standard output is buffered in a fixed 8 KiB buffer owned by
  the runtime, written out when it is full, when the program ends and
  before a trap message. The runtime's own code allocates no memory; the
  standard library's handle on standard output, through which the buffer
  is written, allocates its internal buffer when it is first used.
* **Initialization.** On Unix-like systems the runtime ignores `SIGPIPE`
  when the program starts, so that a write to a closed pipe is a write
  error, reported as STANDARD_LIBRARY.md §2 specifies, rather than a
  termination by a signal. Nothing else needs initialization.
* **Termination.** A program ends normally by returning 0 from the C
  `main` function after the runtime has flushed its output; a trap exits
  with status 101 and a write error with status 74. A call that breaks the
  interface's preconditions, such as a `char` outside the scalar values,
  can only come from a compiler bug: the runtime writes a message naming
  it and aborts.

## Alternatives considered

| Alternative | Why not |
|---|---|
| Runtime generated as LLVM IR by the compiler | Shortest floating-point formatting is a large algorithm; writing and testing it as generated text is impractical. |
| A C library compiled with `clang` | A second implementation language in the repository; its tests would need a C toolchain; `printf` gives neither shortest digits nor locale independence, so the formatting algorithm would still have to be written. |
| A `no_std` Rust library calling the C library directly | Every output and exit call would be `unsafe` foreign code; the standard library already provides them safely. |
| Letting Rust's runtime own `main` | [ABI.md §2](../../specifications/ABI.md#2-calling-convention) has the compiler generate the C `main`, and the generated code must stay independent of Rust's start-up. |

## Consequences

* Linking a program needs the runtime library built for its target and the
  native libraries that Rust's standard library uses there, which
  `rustc --print native-static-libs` lists. Both are concerns of the link
  step in Phase 04B.
* The runtime's behaviour is tested in its own crate, in child processes
  for everything that ends the process, before any code generator exists.
* Constant evaluation in the compiler and the runtime both use Rust's
  floating-point arithmetic and formatting, so compile-time and run-time
  values print alike.
