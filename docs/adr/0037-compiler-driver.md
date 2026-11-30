# 0037. Compiler driver

- Status: Accepted
- Date: 2026-11-30

## Context

The CLI calls the stages of the compiler directly, and
[COMPILER_ARCHITECTURE.md](../architecture/COMPILER_ARCHITECTURE.md) planned
to extract a driver from it when a second consumer appeared. Phase 04B adds
that consumer: code generation must receive only programs that every
earlier stage accepted, and needs to know the target and where its
artifacts go. Phase 04A prepares this without implementing any of the back
end.

## Decision

* **A crate.** `pinguer_driver`, in `compiler/driver`, depends on the
  front-end crates and on nothing of the back end or the runtime.
* **The front end** is one function: it runs the lexer, the parser and,
  when they reported no errors, semantic analysis, reporting into the
  caller's diagnostics, so that their order, the diagnostic limit and the
  output formats stay the CLI's concern. It returns the syntax tree and the
  analysis. From that result, a *program*, the only input of later stages,
  is obtained only when no stage reported an error and the program has a
  valid entry point.
* **Targets.** A target is an architecture and an operating system among
  the six of [COMPILATION_MODEL.md §4](../../specifications/COMPILATION_MODEL.md#4-native-code-generation-normative-v01-for-behaviour):
  x86-64 or ARM64 on Windows (MSVC), Linux (glibc) or macOS. It gives the
  LLVM target triple, the pointer width (64 bits), the byte order (little
  endian), the executable format, and the file names of executables and
  of the runtime library. The host target is the one the compiler was
  built for. A target is a description: which ones programs can be built
  for is established by code generation and its tests in Phase 04B.
* **Artifacts.** An executable is named after the source file, with the
  target's executable extension. An output path is rejected if it names
  the source file, a directory, or a path without a file name, or if its
  directory does not exist; another existing file is replaced, as by other
  compilers. On Unix-like systems the source is recognized under any name,
  hard links included, by its device and inode; on Windows, by its
  canonical path, which does not reveal hard links, since the standard
  library exposes no stable file identity there. So that no undetected
  name of the source is overwritten in place, `build` must write the
  executable to a new file in the output's directory and rename it over
  the output. Names are operating-system strings, so Unicode names and
  names that are not valid Unicode work. Where the executable is written
  by default, and the temporary files of a build, are decided with
  `pinguer build`.
* **Not yet.** There is no session or options type: the options that
  `build` and `run` need (output, target, optimization level) are defined
  with those commands, which are their first users. Locating `clang`
  follows [ADR-0026](0026-locating-and-invoking-clang.md) and is
  implemented with `build`. External programs are then run with an
  argument vector, without a shell, with their exit status checked and
  their standard error quoted in a diagnostic, in the user's environment;
  the compiler never runs a program it built unless asked to by
  `pinguer run`.

## Alternatives considered

* **Keeping the pipeline in the CLI**: nothing would stop a later stage
  from receiving a program with errors, and the front end could only be
  tested through the executable.
* **A session type now** holding options, target, source map and
  diagnostics: its fields would have no users before Phase 04B, and the
  CLI already owns the source map and diagnostics.
* **Detecting the host at run time**: the compiler builds for the target it
  was compiled for unless told otherwise, so the compile-time
  configuration is the host that matters.

## Consequences

* `pinguer check` runs through the driver, with unchanged output.
* Phase 04B adds code generation behind `Program`, the build options, the
  location of `clang` and of the runtime library, and the artifact paths.
