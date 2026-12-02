# Examples

These files show the v0.1 language described in the
[specification](../specifications/LANGUAGE_SPECIFICATION.md). After
`cargo build --workspace`, and with `clang` 16 or newer
([BUILDING.md](../docs/BUILDING.md)), they can be run, built, checked for
errors and inspected at every stage of the compiler:

```sh
cargo run -p pinguer_cli -- run examples/fibonacci.pgr
cargo run -p pinguer_cli -- build examples/hello.pgr
cargo run -p pinguer_cli -- check examples/hello.pgr
cargo run -p pinguer_cli -- debug tokens examples/hello.pgr
cargo run -p pinguer_cli -- debug ast examples/hello.pgr
cargo run -p pinguer_cli -- debug pir examples/hello.pgr
cargo run -p pinguer_cli -- debug llvm examples/hello.pgr
```

Their syntax trees and their PIR are checked by the snapshot tests in
`compiler/parser/tests/examples.rs` and `compiler/lower/tests/examples.rs`;
`cli/tests/cli.rs` checks that `pinguer check` accepts them, and
`cli/tests/build.rs` runs the Fibonacci example and checks its output.

| File | Shows |
|---|---|
| [hello.pgr](hello.pgr) | Imports and the entry point |
| [fibonacci.pgr](fibonacci.pgr) | Functions, recursion, loops, mutable variables |
