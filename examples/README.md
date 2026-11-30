# Examples

Pinguer 0.1.0-dev cannot compile programs yet. These files show the v0.1
language described in the [specification](../specifications/LANGUAGE_SPECIFICATION.md);
they can be checked for errors, and inspected with the lexer and the parser:

```sh
cargo run -p pinguer_cli -- check examples/hello.pgr
cargo run -p pinguer_cli -- debug tokens examples/hello.pgr
cargo run -p pinguer_cli -- debug ast examples/hello.pgr
```

Their syntax trees are checked by the snapshot tests in
`compiler/parser/tests/examples.rs`, and `cli/tests/cli.rs` checks that
`pinguer check` accepts them.

| File | Shows |
|---|---|
| [hello.pgr](hello.pgr) | Imports and the entry point |
| [fibonacci.pgr](fibonacci.pgr) | Functions, recursion, loops, mutable variables |
