//! Seeded integer expressions compared with an independent wide-integer
//! oracle, constant evaluation and native code at several LLVM optimization
//! levels. Generated programs and subprocesses are bounded.

use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use pinguer_driver::{Clang, Target, TempDir};

const SEED: u64 = 0x0050_494E_4755_4552;

/// Drain both pipes while waiting, so neither a compiler diagnostic nor a
/// program's output can fill a pipe and deadlock the test.
fn output(command: &mut Command) -> Output {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("cannot start {command:?}: {error}"));
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).unwrap();
        bytes
    });
    let err = thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).unwrap();
        bytes
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("timed out: {command:?}");
        }
        thread::sleep(Duration::from_millis(5));
    };
    Output {
        status,
        stdout: out.join().unwrap(),
        stderr: err.join().unwrap(),
    }
}

fn checked(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "status: {}; stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    output.stdout
}

struct Tools {
    dir: TempDir,
    target: Target,
    clang: Clang,
    runtime: PathBuf,
}

impl Tools {
    fn new() -> Self {
        let target = Target::host().expect("a supported host");
        let runtime = Path::new(env!("CARGO_BIN_EXE_pinguer"))
            .parent()
            .unwrap()
            .join(target.runtime_library());
        assert!(runtime.is_file(), "run `cargo build --workspace` first");
        Self {
            dir: TempDir::new().unwrap(),
            target,
            clang: pinguer_driver::find_clang(None, target.os).unwrap(),
            runtime,
        }
    }

    fn module(&self, name: &str, source: &str) -> PathBuf {
        let path = self.dir.path().join(format!("{name}.pgr"));
        std::fs::write(&path, source).unwrap();
        let llvm = checked(output(
            Command::new(env!("CARGO_BIN_EXE_pinguer"))
                .args(["debug", "llvm"])
                .arg(&path),
        ));
        let module = path.with_extension("ll");
        std::fs::write(&module, llvm).unwrap();
        module
    }

    fn run(&self, module: &Path, level: &str) -> Output {
        let executable = self.dir.path().join(format!(
            "program-{level}{}",
            self.target.executable_extension()
        ));
        let mut args = pinguer_driver::clang_args(self.target, module, &self.runtime, &executable);
        let option = args.iter_mut().find(|arg| *arg == "-O2").unwrap();
        *option = level.into();
        // A successful platform linker can emit warnings (Apple ld, for
        // example, reports duplicate system libraries). Program output is
        // checked strictly below; tool diagnostics only indicate failure
        // when the compiler/linker returns an unsuccessful status.
        let compiled = output(Command::new(&self.clang.path).args(args));
        assert!(
            compiled.status.success(),
            "clang {level}: {}; stderr: {}",
            compiled.status,
            String::from_utf8_lossy(&compiled.stderr)
        );
        output(&mut Command::new(executable))
    }
}

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// This oracle uses i128 rather than the compiler's type/range/evaluation
/// helpers. Reject overflowing arithmetic; model shift truncation explicitly.
fn oracle(op: &str, a: i128, b: i128, bits: u32, signed: bool) -> Option<i128> {
    let modulus = 1i128 << bits;
    let min = if signed { -modulus / 2 } else { 0 };
    let max = if signed { modulus / 2 - 1 } else { modulus - 1 };
    let value = match op {
        "+" => a.checked_add(b)?,
        "-" => a.checked_sub(b)?,
        "*" => a.checked_mul(b)?,
        "/" | "%" if b == 0 || signed && a == min && b == -1 => return None,
        "/" => a / b,
        "%" => a % b,
        "&" => a & b,
        "|" => a | b,
        "^" => a ^ b,
        ">>" => a >> b,
        "<<" => {
            let value = (a << b) & (modulus - 1);
            if signed && value > max {
                value - modulus
            } else {
                value
            }
        }
        _ => unreachable!("a generated operator"),
    };
    (min..=max).contains(&value).then_some(value)
}

#[test]
fn seeded_integer_expressions_match_constants_and_native_code_at_o0_o2_o3() {
    let tools = Tools::new();
    let mut state = SEED;
    let mut source = String::from("import std.io\n");
    let mut body = String::new();
    let mut expected = String::new();
    let mut cases = 0;
    for signed in [true, false] {
        for bits in [8, 16, 32, 64] {
            let ty = format!("{}{bits}", if signed { 'i' } else { 'u' });
            let modulus = 1i128 << bits;
            let min = if signed { -modulus / 2 } else { 0 };
            let max = if signed { modulus / 2 - 1 } else { modulus - 1 };
            let mut values = vec![min, min + 1, 0, 1, max - 1, max];
            for _ in 0..8 {
                let value = i128::from(random(&mut state)) & (modulus - 1);
                values.push(if signed && value > max {
                    value - modulus
                } else {
                    value
                });
            }
            for (index, op) in ["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>"]
                .into_iter()
                .enumerate()
            {
                let function = format!("op_{ty}_{index}");
                writeln!(source, "func {function}(a: {ty}, b: {ty}) -> {ty} {{").unwrap();
                writeln!(source, "return a {op} b\n}}").unwrap();
                for sample in 0..24 {
                    let a = values[random(&mut state) as usize % values.len()];
                    let b = if op == "<<" || op == ">>" {
                        i128::from(random(&mut state) % u64::from(bits))
                    } else if sample < 6 {
                        1
                    } else {
                        values[random(&mut state) as usize % values.len()]
                    };
                    let Some(result) = oracle(op, a, b, bits, signed) else {
                        continue;
                    };
                    writeln!(source, "const C{cases}: {ty} = {a} {op} {b}").unwrap();
                    writeln!(body, "io.println(C{cases})").unwrap();
                    writeln!(body, "io.println({function}({a}, {b}))").unwrap();
                    writeln!(expected, "{result}\n{result}").unwrap();
                    cases += 1;
                }
            }
        }
    }
    assert!(cases > 1000, "the seed must exercise a substantial corpus");
    writeln!(source, "func main() {{\n{body}}}").unwrap();
    let module = tools.module("integers", &source);
    for level in ["-O0", "-O2", "-O3"] {
        assert_eq!(
            checked(tools.run(&module, level)),
            expected.as_bytes(),
            "seed {SEED:#x}, {cases} expressions at {level}"
        );
    }
}

#[test]
fn float_conversion_boundaries_and_short_circuit_preserve_execution_at_all_levels() {
    let tools = Tools::new();
    let source = r#"import std.io
const SMALL: f32 = 1.0000000596046448
const ZERO: u8 = -0.75 as u8
func single(x: f32) -> f32 {
 return x
}

func unsigned(x: f64) -> u8 {
 return x as u8
}
func signed(x: f64) -> i64 {
 return x as i64
}
func mark(x: int) -> bool {
 io.print(x)
 return true
}
func main() {
 io.println(SMALL > 1.0)
 io.println(single(1.0000000596046448) > 1.0)
 io.println(ZERO)
 io.println(unsigned(-0.75))
 io.println(unsigned(255.75))
 io.println(signed(-9223372036854775808.0))
 io.println(false && mark(9) || mark(8))
 io.println("a\0b" == "a\0b")
 io.println("a\0b" != "a\0c")
}
"#;
    let module = tools.module("boundaries", source);
    let expected = b"true\ntrue\n0\n0\n255\n-9223372036854775808\n8true\ntrue\ntrue\n";
    for level in ["-O0", "-O2", "-O3"] {
        assert_eq!(checked(tools.run(&module, level)), expected, "{level}");
    }
}

#[test]
fn invalid_numeric_operations_trap_before_poison_at_all_levels() {
    let tools = Tools::new();
    for (name, declaration, call, trap, column) in [
        (
            "float_upper",
            "func f(x: f64) -> i64 {\nreturn x as i64\n}",
            "f(9223372036854775808.0)",
            "conversion out of range",
            8,
        ),
        (
            "float_nan",
            "func f(x: f64) -> u64 {\nreturn x as u64\n}",
            "f(0.0 / 0.0)",
            "conversion out of range",
            8,
        ),
        (
            "float_infinity",
            "func f(x: f32) -> i32 {\nreturn x as i32\n}",
            "f(1.0 / 0.0)",
            "conversion out of range",
            8,
        ),
        (
            "remainder",
            "func f(x: i8, y: i8) -> i8 {\nreturn x % y\n}",
            "f(-128, -1)",
            "integer overflow",
            10,
        ),
        (
            "shift",
            "func f(x: u64, y: u64) -> u64 {\nreturn x << y\n}",
            "f(1, 64)",
            "shift amount out of range",
            10,
        ),
    ] {
        let source = format!("{declaration}\nfunc main() {{\nlet result = {call}\n}}\n");
        let module = tools.module(name, &source);
        for level in ["-O0", "-O2", "-O3"] {
            let result = tools.run(&module, level);
            assert_eq!(result.status.code(), Some(101), "{name}, {level}");
            assert!(result.stdout.is_empty(), "{name}, {level}");
            let stderr = String::from_utf8(result.stderr).unwrap();
            assert_eq!(
                stderr,
                format!(
                    "trap: {trap} at {}:2:{column}\n",
                    module.with_extension("pgr").display()
                ),
                "{name}, {level}"
            );
        }
    }
}

#[test]
fn unit_literals_preserve_argument_and_return_side_effects_at_all_levels() {
    let tools = Tools::new();
    let source = r#"import std.io
const UNIT = ()
func effect() -> () {
 io.print("effect")
 return ()
}
func returned() -> void {
 return effect()
}
func identity(value: void) -> () {
 return value
}
func consume(value: ()) {
 io.print("consume")
}
func main() {
 let value = identity(returned())
 consume(value)
 var other = ()
 other = UNIT as void
 consume(other)
 io.println("done")
}
"#;
    let module = tools.module("unit", source);
    for level in ["-O0", "-O2", "-O3"] {
        assert_eq!(
            checked(tools.run(&module, level)),
            b"effectconsumeconsumedone\n",
            "{level}"
        );
    }
}
