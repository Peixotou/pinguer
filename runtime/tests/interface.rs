//! The runtime interface (ABI.md §5) tested in child processes, since its
//! functions end the process.
//!
//! This test has no harness: run without the environment variable
//! `PINGUER_RT_SCENARIO`, it starts itself once per scenario with the
//! variable set, as a generated program would run: `pinguer_rt_start`,
//! the scenario's calls, `pinguer_rt_finish`, and the C library's `exit`
//! with its result, as when a C `main` returns. It then checks the child's
//! standard output, standard error and exit status.
// The test calls the interface as generated code does, through its unsafe
// functions, and prints its own results.
#![allow(unsafe_code, clippy::print_stdout, clippy::print_stderr)]

use std::io::{Read as _, Write as _};
use std::process::{Command, ExitCode, Output, Stdio};

use pinguer_runtime::abi::*;

const SCENARIO: &str = "PINGUER_RT_SCENARIO";

/// Prints a string through the interface.
fn print_str(text: &[u8]) {
    // SAFETY: `text` has `text.len()` readable bytes during the call.
    unsafe {
        pinguer_rt_print_str(text.as_ptr(), text.len() as u64);
    }
}

/// Reports a trap through the interface, with a location if one is given.
fn trap(kind: u32, location: Option<(&[u8], u32, u32)>) -> ! {
    let (file, line, column) = location.unwrap_or((&b""[..], 0, 0));
    // SAFETY: `file` has `file.len()` readable bytes during the call.
    unsafe { pinguer_rt_trap(kind, file.as_ptr(), file.len() as u64, line, column) }
}

/// Runs the scenario `name` in this process, as a generated program would.
fn child(name: &str) -> i32 {
    pinguer_rt_start();
    match name {
        "nothing" => {}
        "every type" => {
            pinguer_rt_print_bool(1);
            pinguer_rt_print_newline();
            pinguer_rt_print_bool(0);
            pinguer_rt_print_newline();
            pinguer_rt_print_i64(i64::MIN);
            pinguer_rt_print_newline();
            pinguer_rt_print_i64(i64::MAX);
            pinguer_rt_print_newline();
            pinguer_rt_print_i64(i64::from(i8::MIN));
            pinguer_rt_print_newline();
            pinguer_rt_print_u64(u64::MAX);
            pinguer_rt_print_newline();
            pinguer_rt_print_u64(u64::from(u8::MAX));
            pinguer_rt_print_newline();
            pinguer_rt_print_f32(0.1);
            pinguer_rt_print_newline();
            pinguer_rt_print_f64(0.1 + 0.2);
            pinguer_rt_print_newline();
            pinguer_rt_print_f64(-0.0);
            pinguer_rt_print_newline();
            pinguer_rt_print_f64(1e16);
            pinguer_rt_print_newline();
            pinguer_rt_print_f64(f64::NAN);
            pinguer_rt_print_newline();
            pinguer_rt_print_f64(f64::NEG_INFINITY);
            pinguer_rt_print_newline();
            pinguer_rt_print_char(0xE9);
            pinguer_rt_print_char(0x1F427);
            pinguer_rt_print_char(0);
            pinguer_rt_print_newline();
            // An empty string, at a null address.
            // SAFETY: a length of 0 needs no readable bytes.
            unsafe {
                pinguer_rt_print_str(std::ptr::null(), 0);
            }
            print_str("a\0b ol\u{e1} \u{1F427}".as_bytes());
            pinguer_rt_print_newline();
        }
        "order" => {
            for i in 0..100_000u64 {
                match i % 3 {
                    0 => pinguer_rt_print_u64(i),
                    1 => print_str(b"line"),
                    _ => pinguer_rt_print_f64(i as f64 / 4.0),
                }
                pinguer_rt_print_newline();
            }
        }
        "large string" => print_str(&large()),
        "much output" => {
            let chunk = vec![b'x'; 64 * 1024];
            for _ in 0..256 {
                print_str(&chunk);
            }
        }
        "trap" | "trap at" | "trap with a failed flush" => {
            print_str(b"before");
            if name == "trap with a failed flush" {
                // Waits until the parent has closed the reading end of
                // standard output, so that flushing "before" fails.
                let _ = std::io::stdin().read(&mut [0]);
            }
            let location = (name == "trap at").then_some(("m\u{e9}dia.pgr".as_bytes(), 3, 9));
            trap(1, location);
        }
        "every trap" => {
            let kind = std::env::var("PINGUER_RT_KIND")
                .ok()
                .and_then(|kind| kind.parse().ok())
                .unwrap_or(0);
            trap(kind, None);
        }
        "invalid bool" => pinguer_rt_print_bool(2),
        "invalid char" => pinguer_rt_print_char(0x11_0000),
        "null string" => {
            // SAFETY: deliberately broken: the runtime rejects a null
            // address before reading it.
            unsafe {
                pinguer_rt_print_str(std::ptr::null(), 3);
            }
        }
        "long string" => {
            // SAFETY: deliberately broken: the runtime rejects the length
            // before reading anything.
            unsafe {
                pinguer_rt_print_str(b"x".as_ptr(), u64::MAX);
            }
        }
        "unknown trap" => trap(9, None),
        #[cfg(unix)]
        "default SIGPIPE" => {
            restore_default_sigpipe();
            pinguer_rt_start();
            let chunk = vec![b'x'; 64 * 1024];
            for _ in 0..256 {
                print_str(&chunk);
            }
        }
        _ => return 2,
    }
    pinguer_rt_finish()
}

/// Gives `SIGPIPE` its default action, which kills the process, as in a C
/// program; Rust programs, this test included, start with it ignored.
#[cfg(unix)]
fn restore_default_sigpipe() {
    use std::ffi::c_int;
    const SIGPIPE: c_int = 13;
    const SIG_DFL: usize = 0;
    unsafe extern "C" {
        fn signal(signum: c_int, handler: usize) -> usize;
    }
    // SAFETY: `SIG_DFL` for a valid signal number, in a single thread.
    unsafe {
        signal(SIGPIPE, SIG_DFL);
    }
}

fn large() -> Vec<u8> {
    (0..1_000_000u32)
        .map(|i| b"abcdefghijklmnopqrstuvwxyz\n"[(i % 27) as usize])
        .collect()
}

/// Runs the scenario `name` in a child process, with `PINGUER_RT_KIND`
/// set to `kind` if given.
fn run(name: &str, kind: Option<u32>) -> Output {
    let mut command = Command::new(std::env::current_exe().unwrap_or_default());
    command.env(SCENARIO, name);
    if let Some(kind) = kind {
        command.env("PINGUER_RT_KIND", kind.to_string());
    }
    command.output().unwrap_or_else(|error| {
        eprintln!("cannot start the child process: {error}");
        std::process::exit(1)
    })
}

/// Runs the scenario `name` with standard output a pipe whose reading end
/// is closed at once, and then writes a byte to its standard input, which
/// a scenario can wait for.
fn run_with_closed_stdout(name: &str) -> Output {
    let mut child = Command::new(std::env::current_exe().unwrap_or_default())
        .env(SCENARIO, name)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| {
            eprintln!("cannot start the child process: {error}");
            std::process::exit(1)
        });
    drop(child.stdout.take());
    if let Some(mut stdin) = child.stdin.take() {
        // A scenario that does not read it may have ended already.
        let _ = stdin.write_all(b"x");
    }
    let mut stderr = Vec::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_end(&mut stderr);
    }
    let status = child.wait().unwrap_or_else(|error| {
        eprintln!("cannot wait for the child process: {error}");
        std::process::exit(1)
    });
    Output {
        status,
        stdout: Vec::new(),
        stderr,
    }
}

type Check = Result<(), String>;

/// A check and its name.
type Named = (&'static str, fn() -> Check);

fn expect(output: &Output, status: Option<i32>, stdout: &[u8], stderr: &str) -> Check {
    let actual = String::from_utf8_lossy(&output.stderr);
    if output.status.code() != status {
        return Err(format!(
            "status {:?}, expected {status:?}; stderr {actual:?}",
            output.status
        ));
    }
    if output.stdout != stdout {
        let shown = String::from_utf8_lossy(&output.stdout);
        let shown: String = shown.chars().take(300).collect();
        return Err(format!("unexpected stdout {shown:?}"));
    }
    if actual != stderr {
        return Err(format!("stderr {actual:?}, expected {stderr:?}"));
    }
    Ok(())
}

fn every_type_is_written_as_specified() -> Check {
    let expected = "true\nfalse\n-9223372036854775808\n9223372036854775807\n-128\n\
        18446744073709551615\n255\n0.1\n0.30000000000000004\n-0.0\n1e16\nNaN\n-inf\n\
        \u{e9}\u{1F427}\0\na\0b ol\u{e1} \u{1F427}\n";
    expect(&run("every type", None), Some(0), expected.as_bytes(), "")
}

fn a_program_that_prints_nothing_succeeds() -> Check {
    expect(&run("nothing", None), Some(0), b"", "")
}

fn output_keeps_its_order_across_buffers() -> Check {
    let mut expected = String::new();
    for i in 0..100_000u64 {
        match i % 3 {
            0 => expected.push_str(&i.to_string()),
            1 => expected.push_str("line"),
            _ => expected.push_str(&String::from_utf8_lossy(
                pinguer_runtime::format::float64(i as f64 / 4.0).as_bytes(),
            )),
        }
        expected.push('\n');
    }
    expect(&run("order", None), Some(0), expected.as_bytes(), "")
}

fn large_strings_are_written_whole() -> Check {
    expect(&run("large string", None), Some(0), &large(), "")
}

fn a_trap_flushes_output_reports_and_exits_with_101() -> Check {
    expect(
        &run("trap", None),
        Some(101),
        b"before",
        "trap: integer overflow\n",
    )?;
    expect(
        &run("trap at", None),
        Some(101),
        b"before",
        "trap: integer overflow at m\u{e9}dia.pgr:3:9\n",
    )
}

fn every_trap_kind_is_named() -> Check {
    for (kind, name) in [
        (1, "integer overflow"),
        (2, "division by zero"),
        (3, "remainder by zero"),
        (4, "shift amount out of range"),
        (5, "conversion out of range"),
    ] {
        expect(
            &run("every trap", Some(kind)),
            Some(101),
            b"",
            &format!("trap: {name}\n"),
        )?;
    }
    Ok(())
}

fn a_trap_after_a_failed_flush_is_still_a_trap() -> Check {
    let output = run_with_closed_stdout("trap with a failed flush");
    expect(&output, Some(101), b"", "trap: integer overflow\n")
}

fn a_closed_pipe_is_a_write_error() -> Check {
    let output = run_with_closed_stdout("much output");
    expect(
        &output,
        Some(74),
        b"",
        "error: writing to standard output failed: broken pipe\n",
    )
}

/// In a C program `SIGPIPE` kills the process; `pinguer_rt_start` makes a
/// closed pipe a write error instead.
#[cfg(unix)]
fn start_turns_sigpipe_into_a_write_error() -> Check {
    let output = run_with_closed_stdout("default SIGPIPE");
    expect(
        &output,
        Some(74),
        b"",
        "error: writing to standard output failed: broken pipe\n",
    )
}

#[cfg(target_os = "linux")]
fn a_full_disk_is_a_write_error() -> Check {
    let full = std::fs::File::create("/dev/full").map_err(|error| format!("/dev/full: {error}"))?;
    let output = Command::new(std::env::current_exe().unwrap_or_default())
        .env(SCENARIO, "every type")
        .stdout(full)
        .output()
        .map_err(|error| format!("cannot start the child process: {error}"))?;
    let stderr = "error: writing to standard output failed: no storage space\n";
    expect(&output, Some(74), b"", stderr)
}

fn broken_preconditions_abort() -> Check {
    for (name, message) in [
        ("invalid bool", "invalid `bool` value 2"),
        ("invalid char", "invalid `char` value 0x110000"),
        ("null string", "`string` of 3 bytes at a null address"),
        (
            "long string",
            "`string` of 18446744073709551615 bytes is longer than any object",
        ),
        ("unknown trap", "unknown trap kind 9"),
    ] {
        let output = run(name, None);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let expected =
            format!("fatal runtime error: {message} (this is a bug in the Pinguer compiler)\n");
        if output.status.success() || matches!(output.status.code(), Some(101 | 74)) {
            return Err(format!("{name}: status {:?}", output.status));
        }
        if !stderr.starts_with(&expected) {
            return Err(format!("{name}: stderr {stderr:?}"));
        }
    }
    Ok(())
}

/// Ends the process as a C `main` returning `status` does, through the C
/// library's `exit`. Unlike `std::process::exit`, it does not flush the
/// standard library's own buffer of standard output, so the output gets
/// out only if the runtime flushed it.
fn c_exit(status: i32) -> ! {
    unsafe extern "C" {
        fn exit(status: std::ffi::c_int) -> !;
    }
    // SAFETY: `exit` has no precondition, and the process has one thread.
    unsafe { exit(status) }
}

fn main() -> ExitCode {
    if let Ok(name) = std::env::var(SCENARIO) {
        c_exit(child(&name));
    }
    // Platform-specific checks are added below, on Unix only.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut checks: Vec<Named> = vec![
        (
            "every type is written as specified",
            every_type_is_written_as_specified,
        ),
        (
            "a program that prints nothing succeeds",
            a_program_that_prints_nothing_succeeds,
        ),
        (
            "output keeps its order across buffers",
            output_keeps_its_order_across_buffers,
        ),
        (
            "large strings are written whole",
            large_strings_are_written_whole,
        ),
        (
            "a trap flushes output, reports and exits with 101",
            a_trap_flushes_output_reports_and_exits_with_101,
        ),
        ("every trap kind is named", every_trap_kind_is_named),
        (
            "a trap after a failed flush is still a trap",
            a_trap_after_a_failed_flush_is_still_a_trap,
        ),
        (
            "a closed pipe is a write error",
            a_closed_pipe_is_a_write_error,
        ),
        ("broken preconditions abort", broken_preconditions_abort),
    ];
    #[cfg(unix)]
    checks.push((
        "start turns SIGPIPE into a write error",
        start_turns_sigpipe_into_a_write_error,
    ));
    #[cfg(target_os = "linux")]
    checks.push(("a full disk is a write error", a_full_disk_is_a_write_error));
    let mut failed = 0;
    for (name, check) in &checks {
        match check() {
            Ok(()) => println!("test {name} ... ok"),
            Err(message) => {
                println!("test {name} ... FAILED: {message}");
                failed += 1;
            }
        }
    }
    println!(
        "\ntest result: {}. {} passed; {failed} failed",
        if failed == 0 { "ok" } else { "FAILED" },
        checks.len() - failed
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
