# Building Pinguer

## Requirements

| Tool | Required for | Notes |
|---|---|---|
| Rust (stable) with `rustfmt` and `clippy` | Building the compiler | Edition 2024 requires Rust 1.85 or newer, and the code uses `let` chains, stable since Rust 1.88. Development and CI use the latest stable release; Phase 01 was verified with Rust 1.100.0. A minimum supported version is not yet tested or declared. |
| Platform C toolchain | Linking the compiler (Rust requirement) | Windows: Visual Studio Build Tools with the "Desktop development with C++" workload. Linux: `cc` (GCC or Clang). macOS: Xcode Command Line Tools. |
| LLVM `clang` | Building Pinguer programs (`pinguer build`, `pinguer run`) and the tests that do | clang 16 or newer, or Apple clang 15 or newer ([ADR-0026](adr/0026-locating-and-invoking-clang.md)). CI uses Ubuntu clang 21.1.8, clang 20.1.8 on Windows and Apple clang 21.0.0; the minimums themselves are not tested yet. Windows: the official LLVM installer, which does not add `clang` to `PATH`; the compiler also looks in `%ProgramFiles%\LLVM\bin`. Linux: the distribution's `clang` package. macOS: the Xcode Command Line Tools. `PINGUER_CLANG` or `--clang` name another one. |

The compiler has no third-party Rust dependencies, so no network access is
needed after the toolchain is installed.

## Build and test

```sh
cargo build --workspace            # debug build
cargo build --workspace --release  # optimized build
cargo test --workspace             # all tests, after `cargo build --workspace`
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The `pinguer` executable is written to `target/debug/pinguer` (or
`target/release/pinguer`; `.exe` on Windows). The runtime library that
programs are linked with ([ADR-0036](adr/0036-runtime-architecture.md))
is written next to it as `libpinguer_runtime.a`, or `pinguer_runtime.lib`
on Windows, where `pinguer build` looks for it; `cargo test` alone does
not build it, and the tests that build programs need it. A copy of
`pinguer` elsewhere finds it through `PINGUER_RUNTIME`.

```sh
cargo run -p pinguer_cli -- --version
cargo run -p pinguer_cli -- run examples/hello.pgr
cargo run -p pinguer_cli -- build examples/fibonacci.pgr -o fibonacci
cargo run -p pinguer_cli -- debug pir examples/hello.pgr
cargo run -p pinguer_cli -- debug llvm examples/hello.pgr
```

## Platform notes

### Windows

* Use the `x86_64-pc-windows-msvc` (or `aarch64-pc-windows-msvc`) Rust
  toolchain, which requires the MSVC build tools.
* The repository's `.gitattributes` keeps text files with LF line endings in
  the working tree on every platform; tests compare exact output and rely on
  it.
* Windows Defender Application Control or Smart App Control can block newly
  built, unsigned executables, including `pinguer.exe`, Cargo's test
  executables and executables produced by `clang` (`os error 4551`). This is
  an environment issue, not a compiler or test failure; `pinguer` reports
  it when it cannot start `clang` or a program. Build inside a trusted
  directory or adjust the policy.
* `clang` links with the MSVC linker, which the Visual Studio Build Tools
  above provide, and with the dynamic C runtime that the runtime library
  was built for.

### Linux and macOS

No additional steps.
