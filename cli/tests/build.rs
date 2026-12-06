//! End-to-end tests of `pinguer build` and `pinguer run`: real programs
//! compiled by the real `clang`, linked with the runtime library next to
//! `pinguer`, and run.
//!
//! They need a supported `clang` (ADR-0026) and the runtime library, which
//! `cargo build --workspace` places next to `pinguer`. Where application
//! control blocks the programs that `clang` produces (`os error 4551`, as
//! Windows Smart App Control may), the tests that run them fail with that
//! error, which is a problem of the environment, not a result.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A temporary directory, unique to one test, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pinguer-build-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, contents).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `pinguer` with `args` in `dir`, with the variables `env` set.
fn pinguer(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pinguer"));
    command.args(args).current_dir(dir);
    for (name, value) in env {
        command.env(name, value);
    }
    command
        .output()
        .expect("failed to run the pinguer executable")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("output is UTF-8")
}

/// Runs a program that `pinguer build` produced.
fn run_executable(path: &Path) -> Output {
    match Command::new(path).output() {
        Ok(output) => output,
        Err(error) => panic!(
            "cannot run `{}`: {error}{}",
            path.display(),
            if error.raw_os_error() == Some(4551) {
                " (blocked by application control: a problem of the environment, not a test result)"
            } else {
                ""
            }
        ),
    }
}

fn executable(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// Checks that the runtime library is next to `pinguer`, where `cargo
/// build --workspace` puts it and `cargo test` alone does not, so that a
/// missing one is reported as such rather than as a failed build.
fn require_runtime() {
    let dir = Path::new(env!("CARGO_BIN_EXE_pinguer")).parent().unwrap();
    let name = if cfg!(windows) {
        "pinguer_runtime.lib"
    } else {
        "libpinguer_runtime.a"
    };
    assert!(
        dir.join(name).is_file(),
        "`{name}` is not in `{}`: run `cargo build --workspace` before `cargo test`",
        dir.display()
    );
}

const HELLO: &str = "import std.io\n\nfunc main() {\n    io.println(\"Hello, Pinguer!\")\n}\n";

#[test]
fn build_writes_an_executable_that_runs_the_program() {
    require_runtime();
    let dir = TempDir::new("hello");
    dir.file("hello.pgr", HELLO);
    let output = pinguer(&dir.0, &["build", "hello.pgr"], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    let program = dir.0.join(executable("hello"));
    assert!(program.is_file());
    // No partial file is left next to it.
    for entry in std::fs::read_dir(&dir.0).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(!name.to_string_lossy().ends_with(".partial"), "{name:?}");
    }
    let run = run_executable(&program);
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(text(&run.stdout), "Hello, Pinguer!\n");
    assert!(run.stderr.is_empty());
}

#[test]
fn debug_build_and_run_preserve_the_programs_output() {
    require_runtime();
    let dir = TempDir::new("debug");
    dir.file("hello.pgr", HELLO);
    let built = pinguer(&dir.0, &["build", "--debug", "hello.pgr"], &[]);
    assert_eq!(built.status.code(), Some(0), "{}", text(&built.stderr));
    let executed = run_executable(&dir.0.join(executable("hello")));
    assert_eq!(executed.status.code(), Some(0));
    assert_eq!(executed.stdout, b"Hello, Pinguer!\n");
    assert!(executed.stderr.is_empty());
    let run = pinguer(&dir.0, &["run", "hello.pgr", "--debug"], &[]);
    assert_eq!(run.status.code(), Some(0), "{}", text(&run.stderr));
    assert_eq!(run.stdout, executed.stdout);
    assert!(run.stderr.is_empty());
}

#[test]
fn build_writes_where_o_says_and_replaces_an_existing_file() {
    require_runtime();
    let dir = TempDir::new("output");
    dir.file("hello.pgr", HELLO);
    std::fs::create_dir(dir.0.join("out")).unwrap();
    let target = dir.file(&format!("out/{}", executable("greet")), "old");
    let path = format!("out/{}", executable("greet"));
    let output = pinguer(&dir.0, &["build", "hello.pgr", "-o", &path], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_ne!(std::fs::read(&target).unwrap(), b"old");
    assert_eq!(text(&run_executable(&target).stdout), "Hello, Pinguer!\n");
}

#[test]
fn run_runs_the_fibonacci_example() {
    require_runtime();
    let dir = TempDir::new("fibonacci");
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/fibonacci.pgr");
    std::fs::copy(example, dir.0.join("fibonacci.pgr")).unwrap();
    let output = pinguer(&dir.0, &["run", "fibonacci.pgr"], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let fibonacci = [
        0, 1, 1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233, 377, 610, 987, 1597, 2584, 4181, 6765,
    ];
    let mut expected: String = fibonacci
        .iter()
        .enumerate()
        .map(|(n, value)| format!("{n}: {value}\n"))
        .collect();
    expected.push_str("true\n");
    assert_eq!(text(&output.stdout), expected);
    assert!(output.stderr.is_empty(), "{}", text(&output.stderr));
}

#[test]
fn values_print_as_the_standard_library_specifies() {
    require_runtime();
    let dir = TempDir::new("values");
    let program = "import std.io

const BIG: u64 = 18446744073709551615

func main() {
    io.println(-9223372036854775808)
    io.println(BIG)
    io.println(-128 as i8)
    io.println(255 as u8)
    io.println(0.1 + 0.2)
    io.println(1e16)
    io.println(0.0001)
    io.println(-0.0)
    io.println(0.1 as f32)
    io.println(7 / 2)
    io.println(-7 / 2)
    io.println(-7 % 2)
    io.println(7.5 % 2.0)
    io.println(-8 >> 1)
    io.println(1 << 62)
    io.println('é')
    io.println('é' as u8)
    io.println(2.9 as i32)
    io.println(-2.9 as i32)
    io.println(\"ab\" == \"ab\")
    io.println(\"ab\" != \"ab\")
    io.println(\"\" == \"\")
    io.println(true && !false)
    io.println(-0.5 as u8)
    io.println(255.9 as u8)
    io.println('\\u{7F}' as i8)
    io.println(-1 << 63)
    io.println(5 % -3)
    io.println(-5 % 3)
    io.println(-7.5 % 2.0)
    io.println(16777217.0 as f32)
    io.print(\"no newline\")
    io.println(\"\")
}
";
    dir.file("values.pgr", program);
    let output = pinguer(&dir.0, &["run", "values.pgr"], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let expected = "\
-9223372036854775808
18446744073709551615
-128
255
0.30000000000000004
1e16
0.0001
-0.0
0.1
3
-3
-1
1.5
-4
4611686018427387904
é
233
2
-2
true
false
true
true
0
255
127
-9223372036854775808
2
-2
-1.5
16777216.0
no newline
";
    assert_eq!(text(&output.stdout), expected);
}

#[test]
fn operations_on_values_known_only_at_run_time_follow_the_specification() {
    require_runtime();
    let dir = TempDir::new("runtime");
    // The values pass through a loop, so that they are not all constants
    // in the source; `clang` may still fold them, with the same results.
    let program = "import std.io

func show(a: i32, b: i32, f: f64, c: char, s: string) {
    io.print(a / b)
    io.print(\" \")
    io.print(a % b)
    io.print(\" \")
    io.print((a as u8) >> 1)
    io.print(\" \")
    io.print(f as i64)
    io.print(\" \")
    io.print(c as u32)
    io.print(\" \")
    io.print(s == \"pinguer\")
    io.print(\" \")
    io.println(-f)
}

func main() {
    var i: i32 = 1
    while i <= 3 {
        show(i * 50, i - 4, 2.5 * (i as f64), 'a', \"pinguer\")
        i += 1
    }
}
";
    dir.file("runtime.pgr", program);
    let output = pinguer(&dir.0, &["run", "runtime.pgr"], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let expected = "\
-16 2 25 2 97 true -2.5
-50 0 50 5 97 true -5.0
-150 0 75 7 97 true -7.5
";
    assert_eq!(text(&output.stdout), expected);
}

/// A program that prints `before`, then evaluates `expr`, which traps, at
/// line 13; the functions make the values unknown to constant evaluation.
fn trap_program(expr: &str) -> String {
    format!(
        "import std.io

func id(x: i64) -> i64 {{
    return x
}}

func fid(x: f64) -> f64 {{
    return x
}}

func main() {{
    io.print(\"before\")
    io.println({expr})
}}

func cid(c: char) -> char {{
    return c
}}
"
    )
}

#[test]
fn traps_report_their_kind_and_location_and_exit_with_101() {
    require_runtime();
    let dir = TempDir::new("traps");
    let cases = [
        ("id(9223372036854775807) + 1", "+", "integer overflow"),
        ("-id(-9223372036854775807 - 1)", "-", "integer overflow"),
        ("10 / id(0)", "/", "division by zero"),
        ("10 % id(0)", "%", "remainder by zero"),
        ("1 << id(64)", "<<", "shift amount out of range"),
        ("id(300) as u8", "id", "conversion out of range"),
        (
            "(fid(0.0) / fid(0.0)) as i32",
            "(",
            "conversion out of range",
        ),
        (
            "(-9223372036854775807 - 1) % id(-1)",
            "%",
            "integer overflow",
        ),
        ("1 << id(-1)", "<<", "shift amount out of range"),
        ("(id(0) as u8) - 1", "-", "integer overflow"),
        ("(fid(256.0) as f32) as u8", "(", "conversion out of range"),
        (r"cid('\u{100}') as u8", "cid", "conversion out of range"),
        ("id(-1) as u64", "id", "conversion out of range"),
    ];
    for (index, (expr, at, kind)) in cases.into_iter().enumerate() {
        let name = format!("trap{index}");
        dir.file(&format!("{name}.pgr"), &trap_program(expr));
        let build = pinguer(&dir.0, &["build", &format!("{name}.pgr")], &[]);
        assert_eq!(
            build.status.code(),
            Some(0),
            "{expr}: {}",
            text(&build.stderr)
        );
        let run = run_executable(&dir.0.join(executable(&name)));
        assert_eq!(run.status.code(), Some(101), "{expr}");
        // Output written before the trap is flushed.
        assert_eq!(text(&run.stdout), "before", "{expr}");
        let column = "    io.println(".len() + expr.find(at).unwrap() + 1;
        assert_eq!(
            text(&run.stderr),
            format!("trap: {kind} at {name}.pgr:13:{column}\n"),
            "{expr}"
        );
    }
}

#[test]
fn run_exits_with_the_status_of_the_program() {
    require_runtime();
    let dir = TempDir::new("run-trap");
    dir.file("trap.pgr", &trap_program("10 / id(0)"));
    let output = pinguer(&dir.0, &["run", "trap.pgr"], &[]);
    assert_eq!(output.status.code(), Some(101));
    assert_eq!(text(&output.stdout), "before");
    assert_eq!(
        text(&output.stderr),
        "trap: division by zero at trap.pgr:13:19\n"
    );
}

#[test]
fn a_program_with_errors_is_not_built() {
    let dir = TempDir::new("errors");
    dir.file("bad.pgr", "func main() {\n    let x: bool = 1\n}\n");
    for command in ["build", "run"] {
        let output = pinguer(&dir.0, &[command, "bad.pgr"], &[]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        assert!(text(&output.stderr).contains("error[P400"), "{command}");
        assert!(output.stdout.is_empty(), "{command}");
    }
    assert!(!dir.0.join(executable("bad")).exists());
}

#[test]
fn an_output_path_that_cannot_be_written_is_reported() {
    let dir = TempDir::new("invalid-output");
    dir.file("hello.pgr", HELLO);
    std::fs::create_dir(dir.0.join("sub")).unwrap();
    for (path, reason) in [
        ("hello.pgr", "the output path is the source file"),
        ("sub", "the output path is a directory"),
        (
            "missing/hello",
            "the directory of the output path does not exist",
        ),
    ] {
        let output = pinguer(&dir.0, &["build", "hello.pgr", "-o", path], &[]);
        assert_eq!(output.status.code(), Some(4), "{path}");
        let stderr = text(&output.stderr);
        assert!(
            stderr.starts_with("error[P6008]: cannot write the executable to `"),
            "{stderr}"
        );
        assert!(stderr.contains(reason), "{stderr}");
    }
    assert_eq!(
        std::fs::read_to_string(dir.0.join("hello.pgr")).unwrap(),
        HELLO
    );
}

#[test]
fn a_clang_or_runtime_that_is_not_there_is_reported() {
    let dir = TempDir::new("toolchain");
    dir.file("hello.pgr", HELLO);
    let missing = dir.0.join("no-such-clang");
    let missing = missing.to_str().unwrap();
    let output = pinguer(&dir.0, &["build", "hello.pgr", "--clang", missing], &[]);
    assert_eq!(output.status.code(), Some(4));
    let stderr = text(&output.stderr);
    assert!(stderr.starts_with("error[P6003]: `"), "{stderr}");
    assert!(
        stderr.contains("(given with `--clang`) could not be started"),
        "{stderr}"
    );
    let output = pinguer(&dir.0, &["run", "hello.pgr"], &[("PINGUER_CLANG", missing)]);
    assert_eq!(output.status.code(), Some(4));
    assert!(text(&output.stderr).contains("(named by `PINGUER_CLANG`)"));
    let output = pinguer(
        &dir.0,
        &["build", "hello.pgr"],
        &[("PINGUER_RUNTIME", "no-such-runtime.lib")],
    );
    assert_eq!(output.status.code(), Some(4));
    let stderr = text(&output.stderr);
    assert!(
        stderr.starts_with("error[P6006]: the runtime library `"),
        "{stderr}"
    );
    assert!(!dir.0.join(executable("hello")).exists());
}

#[test]
fn a_temporary_directory_that_cannot_be_created_is_reported() {
    require_runtime();
    let dir = TempDir::new("no-temp");
    dir.file("hello.pgr", HELLO);
    let missing = dir.0.join("no-such-dir");
    let missing = missing.to_str().unwrap();
    // The system's temporary directory comes from `TMPDIR` on Unix-like
    // systems and from `TMP`, then `TEMP`, on Windows.
    let env = [("TMPDIR", missing), ("TMP", missing), ("TEMP", missing)];
    for command in ["build", "run"] {
        let output = pinguer(&dir.0, &[command, "hello.pgr"], &env);
        assert_eq!(output.status.code(), Some(4), "{command}");
        let stderr = text(&output.stderr);
        assert!(
            stderr.starts_with("error[P6007]: cannot create a temporary directory in `"),
            "{command}: {stderr}"
        );
        assert!(
            stderr.contains("the operating system reported: "),
            "{stderr}"
        );
    }
    assert!(!dir.0.join(executable("hello")).exists());
}

#[test]
fn build_and_run_usage_errors() {
    let dir = TempDir::new("usage");
    for (args, message) in [
        (&["build"][..], "missing source file for `build`"),
        (&["run"], "missing source file for `run`"),
        (&["build", "a.pgr", "-o"], "`-o` requires a value"),
        (
            &["build", "a.pgr", "-o", "x", "-o", "y"],
            "`-o` given more than once",
        ),
        (&["run", "a.pgr", "-o", "x"], "unknown option `-o`"),
        (
            &["build", "a.pgr", "--debug", "--debug"],
            "`--debug` given more than once",
        ),
        (
            &["run", "a.pgr", "--debug=true"],
            "unknown option `--debug=true`",
        ),
        (&["run", "a.pgr", "--clang"], "`--clang` requires a value"),
        (
            &["build", "a.pgr", "b.pgr"],
            "`build` accepts exactly one file",
        ),
    ] {
        let output = pinguer(&dir.0, args, &[]);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            text(&output.stderr).contains(message),
            "{args:?}: {}",
            text(&output.stderr)
        );
    }
}
