# Command-Line Interface

Implementation: `cli/` (crate `pinguer_cli`, binary `pinguer`).
Decision record: [ADR-0010](../adr/0010-cli-exposes-only-implemented-commands.md).

## 1. Available in 0.1.0-dev

| Command | Description |
|---|---|
| `pinguer help`, `pinguer --help`, `pinguer -h`, `pinguer` | Print usage. |
| `pinguer version`, `pinguer --version`, `pinguer -V` | Print `pinguer 0.1.0-dev`. |
| `pinguer check <file> [--diagnostic-format human\|json]` | Report the errors of a source file without generating code: lexical, syntax and semantic errors. Prints nothing when there are none. |
| `pinguer build <file> [-o <path>] [--clang <path>] [--diagnostic-format human\|json]` | Compile a program free of errors into a native executable for the platform the compiler runs on (§5). |
| `pinguer run <file> [--clang <path>] [--diagnostic-format human\|json]` | Build a program into a temporary directory and run it; `pinguer` exits with the program's status. |
| `pinguer debug tokens <file> [--diagnostic-format human\|json]` | Print the token stream of a file, one token per line, followed by any diagnostics. For compiler development; the output format is **not stable**. |
| `pinguer debug ast <file> [--diagnostic-format human\|json]` | Print the syntax tree of a file, one node per line, followed by any diagnostics. For compiler development; the output format is **not stable**. |
| `pinguer debug pir <file> [--diagnostic-format human\|json]` | Print the PIR of a program free of errors, followed by any warnings; a file with errors prints only its diagnostics. For compiler development; the output format is **not stable**. |
| `pinguer debug llvm <file> [--diagnostic-format human\|json]` | Print the LLVM IR module that the compiler generates from a program free of errors for the platform it runs on, followed by any warnings; a file with errors prints only its diagnostics. For compiler development; the output format is **not stable**. |

`check` runs semantic analysis (name resolution, type checking, control
flow and constant evaluation) only on a file without lexical or syntax
errors: after those, it would mostly report consequences of the parser's
recovery, such as uses of names whose declarations could not be parsed.
Its exit status is 0 when the file has no errors and 1 when it has some;
a usage error exits with status 2 (§4).

`debug tokens` output, one line per token, tab-separated:

```text
1:1	Keyword(Import)	"import"
1:8	Ident	"std"
```

The columns are the start position (`line:column`), the token kind and the
token text as a quoted, escaped string.

`debug ast` output, one line per node, children indented by two spaces:

```text
File @1:1-6:1 nodes=8
  Import #0 @1:1-1:14 std.io
  Func #1 @3:1-5:2 main
    Block #2 @3:13-5:2
```

Each line holds the node kind, its ID, its span as
`@line:column-line:column` (the end just past the node) and its data. String
and character values are quoted and escaped. Some lines are parts of a
node rather than nodes, and have no ID: `Op` lines, the operators of a
chain, between its operands, and the `Branch` and `Else` lines of an `if`
statement. Error nodes are `ErrorItem`, `ErrorStmt` and `ErrorExpr`. The
tree is printed even when the file has errors, so that error recovery can
be inspected, and the exit status is then 1.

`debug pir` output, the PIR ([ADR-0038](../adr/0038-pir.md)) that code
generation will start from, one function after another:

```text
program "hello.pgr", main f0

func f0 main() -> () {
bb0:
    print "Hello, Pinguer!"
    print newline
    return
}
```

Each function lists its parameters, its other locals and its blocks. A
block holds instructions and ends with a terminator (`goto`, `branch`,
`return`, `trap <kind> at <line>:<column>` or `unreachable`). Constants
carry their type (`1_i64`, `0.5_f64`). The PIR exists only for a program
that the front end accepted (ADR-0037), so a file with errors prints only
its diagnostics, with exit status 1.

`debug llvm` prints the LLVM IR module that `clang` would compile
([ADR-0039](../adr/0039-code-generation.md)): its target triple, the
string constants, one internal function per Pinguer function and the C
`main` that calls the runtime around the Pinguer `main`. On a platform
that is not a target of this version it reports `P6001`.

## 2. Planned commands

Each of these is recognised today and exits with status 3 and an explanation.

| Command | Purpose | Planned for |
|---|---|---|
| `new <name>`, `init` | Create a package | After packages exist |
| `test` | Run `@test` functions | After attributes exist |
| `fmt` | Format source code | Tooling milestone |
| `lint` | Additional static checks | Tooling milestone |
| `doc` | Generate documentation | Tooling milestone |
| `add`, `remove` | Manage dependencies | Package manager milestone |

Further planned tooling: a language server (LSP), a VS Code extension,
Debug Adapter Protocol support, a lockfile and
dependency resolver, build caching and cross-compilation
(`--target <triple>`).

## 3. Conventions

* Results go to standard output; diagnostics and errors go to standard error.
* Command-line errors (usage errors and "not available" messages) are
  diagnostics too and follow `--diagnostic-format` whenever the format can be
  determined: the last well-formed `--diagnostic-format` option anywhere on
  the command line, before the first malformed one, applies even to a
  command that does not accept the option. Otherwise they are printed in the
  human format. Exit statuses do not depend on the format.
* One invocation reports at most 100 diagnostics, those that come first in
  the source. If there are more, they are counted and summarized by a final
  `P0004` note ("N more diagnostics not shown"), in both diagnostic formats.
  The closing
  `error: aborting due to N previous errors` line and the exit status count
  every error, including suppressed ones. The limit bounds the output and the
  memory spent on diagnostics for inputs with millions of errors.
* A closed standard output (for example when piping into `head`) is not
  reported as an error.
* `help` and `version` take no arguments; extra arguments are a usage error.
* Every argument that starts with `-` is treated as an option. Reading source
  from standard input (`-`) is not supported, and a file whose name starts
  with `-` must be written with a path prefix (`./-name.pgr`). There is no
  `--` end-of-options marker yet.
* Arguments are read as operating-system strings. A file name that is not
  valid Unicode (bytes that are not UTF-8 on Linux, an unpaired surrogate on
  Windows) is passed to the operating system unchanged. Anywhere a command,
  option or option value is expected, such an argument is a usage error
  (status 2), and messages show its invalid parts as U+FFFD.

## 4. Exit status

| Status | Meaning |
|---|---|
| 0 | Success. |
| 1 | The input contains errors; diagnostics were printed. |
| 2 | The command line is invalid. |
| 3 | The command is planned but not available in this version. |
| 4 | The program has no errors but could not be built: `clang`, the runtime library or a file of the build failed (P6001–P6009). |

`pinguer run` exits with the status of the program it ran (101 after a
trap, 74 after a failed write to standard output), or with 128 plus the
number of the signal that ended it on Unix-like systems.

## 5. Building executables

`pinguer build` and `pinguer run` run the front end, lower the program to
PIR, generate LLVM IR for the platform the compiler runs on
([ADR-0039](../adr/0039-code-generation.md)) and have `clang` compile it
at `-O2` by default, or `-O0` with `--debug`, and link it with the runtime library
([ADR-0036](../adr/0036-runtime-architecture.md)). A file with errors is
not built: its diagnostics are printed and the status is 1.

`--debug` takes no value and may occur once, before or after the source
path, for `build` and `run` only. It selects LLVM optimization behavior,
independently of the Rust profile that built the compiler; it does not
promise source-level debugger information. The `debug tokens`, `debug ast`,
`debug pir` and `debug llvm` commands inspect compilation stages and do not
accept this flag ([ADR-0041](../adr/0041-debug-compilation.md)).

* **The executable** of `build` is written to `-o <path>`, or else to
  the current directory under the name of the source file without its
  extension, with `.exe` on Windows. A path that names the source file, a
  directory or a file in a directory that does not exist is refused
  (P6008). The executable is linked inside a newly created, exclusively owned
  directory next to the output and renamed over it, so a failed build leaves an existing file unchanged;
  another existing file is replaced. `run` builds into a new temporary
  directory, removed after the program ends, unless `pinguer` itself is
  interrupted first.
* **`clang`** is found as [ADR-0026](../adr/0026-locating-and-invoking-clang.md)
  specifies: `--clang <path>`, else the variable `PINGUER_CLANG`, each of
  which must name a usable `clang` (P6003, P6004); else `clang` through
  `PATH`, then `%ProgramFiles%\LLVM\bin\clang.exe` on Windows,
  `xcrun --find clang` and the Homebrew prefixes on macOS, and `clang-40`
  down to `clang-16` on Linux. clang 16 or Apple clang 15 or newer is
  required (P6002 lists what was searched).
* **The runtime library** (`pinguer_runtime.lib` on Windows,
  `libpinguer_runtime.a` elsewhere) is the file named by `PINGUER_RUNTIME`,
  or else the one next to the `pinguer` executable (P6006). In a source
  checkout, `cargo build --workspace` builds both into `target/debug`.
* **Temporary files** for LLVM IR go to a new directory in the system's
  temporary directory. The executable is staged in another new directory
  beside the output, on the same file system for the final rename. Both
  directories are exclusively created, readable only by their owner on
  Unix-like systems, and removed afterwards. Existing paths are never
  reused for temporary linker output. Nothing runs through a shell.
* `clang` or the linker failing is P6005, with its exit status and
  standard error, including a linker that cannot write the staged
  executable. A temporary
  directory that cannot be created, a module that cannot be written and
  an executable that cannot be renamed over the output are P6007. A
  program that `run` cannot start is P6009. On Windows, Smart App Control
  may refuse to start a program it has not seen before (`os error 4551`);
  the diagnostic then says so.
