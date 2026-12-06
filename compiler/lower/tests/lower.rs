//! Lowering of checked programs to PIR, compared with the text of the
//! expected PIR. Every lowered program is also validated.

use pinguer_diagnostics::Diagnostics;
use pinguer_source::SourceMap;

/// Checks `text`, which must be free of errors, and lowers it.
fn lower(text: &str) -> pinguer_ir::Program {
    let mut map = SourceMap::new();
    let file = map.add("main.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
    let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
    let analysis = pinguer_semantic::analyze(&tree, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
    let program = pinguer_lower::lower(&tree, &analysis, map.file(file));
    if let Err(invalid) = pinguer_ir::validate(&program) {
        panic!("{invalid}\n{program}");
    }
    program
}

fn assert_pir(text: &str, expected: &str) {
    let program = lower(text);
    assert_eq!(program.to_string(), expected, "\n{program}");
}

#[test]
fn printing_a_string_prints_it_and_a_line_feed() {
    assert_pir(
        "import std.io\n\nfunc main() {\n    io.println(\"Hello, Pinguer!\")\n}\n",
        r#"program "main.pgr", main f0

func f0 main() -> () {
bb0:
    print "Hello, Pinguer!"
    print newline
    return
}
"#,
    );
}

#[test]
fn unit_literals_constants_and_identity_casts_need_no_pir_storage() {
    assert_pir(
        "const UNIT = ()\nfunc identity(value: void) -> () { return value }\nfunc main() {\n    const local = UNIT as void\n    let bound = ()\n    var assigned: () = local\n    assigned = bound as ()\n    identity(())\n    return identity(assigned)\n}\n",
        r#"program "main.pgr", main f1

func f0 identity() -> () {
bb0:
    return
}

func f1 main() -> () {
bb0:
    call f0()
    call f0()
    return
}
"#,
    );
}

#[test]
fn repeated_uses_of_a_string_constant_share_the_lowered_text() {
    let text = "s".repeat(32 * 1024);
    let source = format!(
        "import std.io\nconst S = \"{text}\"\nfunc main() {{\n{}}}\n",
        "io.println(S)\n".repeat(256)
    );
    let program = lower(&source);
    let strings: Vec<_> = program
        .functions
        .iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.insts)
        .filter_map(|inst| match inst {
            pinguer_ir::Inst::Print(pinguer_ir::Operand::Const(pinguer_ir::Const::Str(text))) => {
                Some(text)
            }
            _ => None,
        })
        .collect();
    assert_eq!(strings.len(), 256);
    assert_eq!(&**strings[0], text);
    assert!(
        strings
            .iter()
            .all(|alias| std::sync::Arc::ptr_eq(strings[0], alias))
    );
}

#[test]
fn calls_pass_arguments_and_bindings_get_locals() {
    let text = "import std.io

func choose(flag: bool, a: i32, b: i32) -> i32 {
    if flag {
        return a
    } else if !flag {
        return b
    }
    return 0
}

func main() {
    let x = choose(true, 1, 2)
    var y: i32 = x
    y = choose(false, y, 3)
    io.println(y)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 choose(_0: bool, _1: i32, _2: i32) -> i32 {
    _3: bool
bb0:
    branch _0, bb1, bb2
bb1:
    return _1
bb2:
    _3 = not _0
    branch _3, bb3, bb4
bb3:
    return _2
bb4:
    return 0_i32
}

func f1 main() -> () {
    _0: i32
    _1: i32
    _2: i32
    _3: i32
bb0:
    _0 = call f0(true, 1_i32, 2_i32)
    _1 = _0
    _2 = _1
    _3 = call f0(false, _2, 3_i32)
    _2 = _3
    print _2
    print newline
    return
}
"#,
    );
}

#[test]
fn loops_test_their_condition_before_each_iteration() {
    let text = "func count(limit: i64) {
    var going = true
    while going {
        if !going {
            continue
        }
        going = false
        break
    }
}

func main() {
    count(10)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 count(_0: i64) -> () {
    _1: bool
    _2: bool
bb0:
    _1 = true
    goto bb1
bb1:
    branch _1, bb2, bb3
bb2:
    _2 = not _1
    branch _2, bb4, bb5
bb3:
    return
bb4:
    goto bb1
bb5:
    _1 = false
    goto bb3
}

func f1 main() -> () {
bb0:
    call f0(10_i64)
    return
}
"#,
    );
}

#[test]
fn the_end_of_a_function_that_returns_a_value_is_unreachable() {
    let text = "func forever() -> i64 {
    while true {
        return 1
    }
}

func main() {
    let x = forever()
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 forever() -> i64 {
bb0:
    goto bb1
bb1:
    goto bb2
bb2:
    return 1_i64
bb3:
    unreachable
}

func f1 main() -> () {
    _0: i64
    _1: i64
bb0:
    _0 = call f0()
    _1 = _0
    return
}
"#,
    );
}

#[test]
fn values_of_type_unit_have_no_locals() {
    let text = "import std.io

func nothing() {
}

func take(u: void, x: i64) -> i64 {
    return x
}

func main() {
    let u = nothing()
    let v: void = u
    io.println(take(v, 5))
    io.println(take(nothing(), 6))
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f2

func f0 nothing() -> () {
bb0:
    return
}

func f1 take(_0: i64) -> i64 {
bb0:
    return _0
}

func f2 main() -> () {
    _0: i64
    _1: i64
bb0:
    call f0()
    _0 = call f1(5_i64)
    print _0
    print newline
    call f0()
    _1 = call f1(6_i64)
    print _1
    print newline
    return
}
"#,
    );
}

#[test]
fn constants_are_replaced_by_their_values() {
    let text = "import std.io

const GREETING = \"hi\"
const LIMIT: u8 = 200

func main() {
    const MARK = 'x'
    io.print(GREETING)
    io.print(LIMIT)
    io.print(MARK)
    io.println(-5)
    io.println(-2.5)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f0

func f0 main() -> () {
bb0:
    print "hi"
    print 200_u8
    print 'x'
    print -5_i64
    print newline
    print -2.5_f64
    print newline
    return
}
"#,
    );
}

#[test]
fn negating_a_signed_integer_checks_for_the_minimum() {
    let text = "import std.io

func negate(x: i32) -> i32 {
    return -x
}

func main() {
    io.println(negate(1))
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 negate(_0: i32) -> i32 {
    _1: bool
    _2: i32
bb0:
    _1 = eq _0, -2147483648_i32
    branch _1, bb1, bb2
bb1:
    trap integer overflow at 4:12
bb2:
    _2 = neg _0
    return _2
}

func f1 main() -> () {
    _0: i32
bb0:
    _0 = call f0(1_i32)
    print _0
    print newline
    return
}
"#,
    );
}

#[test]
fn integer_arithmetic_checks_for_overflow_and_float_arithmetic_does_not() {
    let text = "import std.io

func area(w: i64, h: i64) -> i64 {
    return w * h + 1
}

func half(x: f64) -> f64 {
    return x * 0.5 - 1.0
}

func main() {
    io.println(area(2, 3))
    io.println(half(3.0))
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f2

func f0 area(_0: i64, _1: i64) -> i64 {
    _2: bool
    _3: i64
    _4: bool
    _5: i64
bb0:
    _2 = overflows mul _0, _1
    branch _2, bb1, bb2
bb1:
    trap integer overflow at 4:14
bb2:
    _3 = mul _0, _1
    _4 = overflows add _3, 1_i64
    branch _4, bb3, bb4
bb3:
    trap integer overflow at 4:18
bb4:
    _5 = add _3, 1_i64
    return _5
}

func f1 half(_0: f64) -> f64 {
    _1: f64
    _2: f64
bb0:
    _1 = mul _0, 0.5_f64
    _2 = sub _1, 1.0_f64
    return _2
}

func f2 main() -> () {
    _0: i64
    _1: f64
bb0:
    _0 = call f0(2_i64, 3_i64)
    print _0
    print newline
    _1 = call f1(3.0_f64)
    print _1
    print newline
    return
}
"#,
    );
}

#[test]
fn integer_division_checks_its_operands_unless_constants_rule_traps_out() {
    let text = "import std.io

func ratio(a: i32, b: i32) -> i32 {
    return a / b
}

func parity(a: u8) -> u8 {
    return a % 2
}

func main() {
    io.println(ratio(7, 2))
    io.println(parity(7))
    io.println(7.0 % 2.0)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f2

func f0 ratio(_0: i32, _1: i32) -> i32 {
    _2: bool
    _3: bool
    _4: bool
    _5: bool
    _6: i32
bb0:
    _2 = eq _1, 0_i32
    branch _2, bb1, bb2
bb1:
    trap division by zero at 4:14
bb2:
    _3 = eq _0, -2147483648_i32
    _4 = eq _1, -1_i32
    _5 = and _3, _4
    branch _5, bb3, bb4
bb3:
    trap integer overflow at 4:14
bb4:
    _6 = div _0, _1
    return _6
}

func f1 parity(_0: u8) -> u8 {
    _1: u8
bb0:
    _1 = rem _0, 2_u8
    return _1
}

func f2 main() -> () {
    _0: i32
    _1: u8
    _2: f64
bb0:
    _0 = call f0(7_i32, 2_i32)
    print _0
    print newline
    _1 = call f1(7_u8)
    print _1
    print newline
    _2 = rem 7.0_f64, 2.0_f64
    print _2
    print newline
    return
}
"#,
    );
}

#[test]
fn a_remainder_by_a_variable_checks_for_zero_with_its_own_trap() {
    let text = "func wrap(a: u64, b: u64) -> u64 {
    return a % b
}

func main() {
    let x = wrap(7, 3)
}
";
    let program = lower(text).to_string();
    assert!(
        program.contains("    trap remainder by zero at 2:14\n"),
        "{program}"
    );
    assert!(!program.contains("integer overflow"), "{program}");
}

#[test]
fn shifts_check_their_amount_unless_it_is_a_constant_in_range() {
    let text = "import std.io

func shift(a: i16, n: i16) -> i16 {
    return a << n
}

func mask(a: u32) -> u32 {
    return (a >> 4) & 15 | 256 ^ a
}

func main() {
    io.println(shift(1, 3))
    io.println(mask(300))
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f2

func f0 shift(_0: i16, _1: i16) -> i16 {
    _2: bool
    _3: bool
    _4: bool
    _5: i16
bb0:
    _2 = lt _1, 0_i16
    _3 = ge _1, 16_i16
    _4 = or _2, _3
    branch _4, bb1, bb2
bb1:
    trap shift amount out of range at 4:14
bb2:
    _5 = shl _0, _1
    return _5
}

func f1 mask(_0: u32) -> u32 {
    _1: u32
    _2: u32
    _3: u32
    _4: u32
bb0:
    _1 = shr _0, 4_u32
    _2 = and _1, 15_u32
    _3 = xor 256_u32, _0
    _4 = or _2, _3
    return _4
}

func f2 main() -> () {
    _0: i16
    _1: u32
bb0:
    _0 = call f0(1_i16, 3_i16)
    print _0
    print newline
    _1 = call f1(300_u32)
    print _1
    print newline
    return
}
"#,
    );
}

#[test]
fn an_unsigned_shift_amount_cannot_be_negative() {
    let text = "func down(a: u8, n: u8) -> u8 {
    return a >> n
}

func main() {
    let x = down(200, 9)
}
";
    let program = lower(text).to_string();
    assert!(program.contains("    _2 = ge _1, 8_u8\n"), "{program}");
    assert!(
        program.contains("    trap shift amount out of range at 2:14\n"),
        "{program}"
    );
    assert!(!program.contains(" lt "), "{program}");
}

#[test]
fn comparisons_produce_booleans_and_strings_compare_for_equality() {
    let text = "import std.io

func same(a: string, b: string) -> bool {
    return a == b
}

func main() {
    io.println(same(\"pinguer\", \"pinguer\"))
    io.println('a' < 'b')
    io.println(1.5 >= 2.5)
    io.println(3 != 4)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 same(_0: string, _1: string) -> bool {
    _2: bool
bb0:
    _2 = eq _0, _1
    return _2
}

func f1 main() -> () {
    _0: bool
    _1: bool
    _2: bool
    _3: bool
bb0:
    _0 = call f0("pinguer", "pinguer")
    print _0
    print newline
    _1 = lt 'a', 'b'
    print _1
    print newline
    _2 = ge 1.5_f64, 2.5_f64
    print _2
    print newline
    _3 = ne 3_i64, 4_i64
    print _3
    print newline
    return
}
"#,
    );
}

#[test]
fn logical_operators_evaluate_their_right_operand_only_when_needed() {
    let text = "import std.io

func between(x: i64, low: i64, high: i64) -> bool {
    return low <= x && x <= high
}

func either(a: bool, b: bool) -> bool {
    return a || !b
}

func main() {
    io.println(between(5, 1, 10))
    io.println(either(false, true))
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f2

func f0 between(_0: i64, _1: i64, _2: i64) -> bool {
    _3: bool
    _4: bool
    _5: bool
bb0:
    _3 = le _1, _0
    _4 = _3
    branch _3, bb1, bb2
bb1:
    _5 = le _0, _2
    _4 = _5
    goto bb2
bb2:
    return _4
}

func f1 either(_0: bool, _1: bool) -> bool {
    _2: bool
    _3: bool
bb0:
    _2 = _0
    branch _0, bb2, bb1
bb1:
    _3 = not _1
    _2 = _3
    goto bb2
bb2:
    return _2
}

func f2 main() -> () {
    _0: bool
    _1: bool
bb0:
    _0 = call f0(5_i64, 1_i64, 10_i64)
    print _0
    print newline
    _1 = call f1(false, true)
    print _1
    print newline
    return
}
"#,
    );
}

#[test]
fn checks_in_a_right_operand_run_only_when_it_is_evaluated() {
    let text = "func safe(x: i64) -> bool {
    return x != 0 && 10 / x > 1
}

func main() {
    let ok = safe(5)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 safe(_0: i64) -> bool {
    _1: bool
    _2: bool
    _3: bool
    _4: i64
    _5: bool
bb0:
    _1 = ne _0, 0_i64
    _2 = _1
    branch _1, bb1, bb2
bb1:
    _3 = eq _0, 0_i64
    branch _3, bb3, bb4
bb2:
    return _2
bb3:
    trap division by zero at 2:25
bb4:
    _4 = div 10_i64, _0
    _5 = gt _4, 1_i64
    _2 = _5
    goto bb2
}

func f1 main() -> () {
    _0: bool
    _1: bool
bb0:
    _0 = call f0(5_i64)
    _1 = _0
    return
}
"#,
    );
}

#[test]
fn conversions_check_the_range_of_their_target_type() {
    let text = "import std.io

func narrow(x: i64) -> u8 {
    return x as u8
}

func whole(x: f64) -> i32 {
    return x as i32
}

func code(c: char) -> i8 {
    return c as i8
}

func main() {
    io.println(narrow(200))
    io.println(whole(-2.5))
    io.println(code('A'))
    io.println(7 as f32)
    io.println(300 as u16)
    io.println(2.9 as u8)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f3

func f0 narrow(_0: i64) -> u8 {
    _1: bool
    _2: bool
    _3: bool
    _4: u8
bb0:
    _1 = lt _0, 0_i64
    _2 = gt _0, 255_i64
    _3 = or _1, _2
    branch _3, bb1, bb2
bb1:
    trap conversion out of range at 4:12
bb2:
    _4 = convert _0 to u8
    return _4
}

func f1 whole(_0: f64) -> i32 {
    _1: f64
    _2: bool
    _3: bool
    _4: bool
    _5: bool
    _6: i32
bb0:
    _1 = trunc _0
    _2 = ge _1, -2147483648.0_f64
    _3 = lt _1, 2147483648.0_f64
    _4 = and _2, _3
    _5 = not _4
    branch _5, bb1, bb2
bb1:
    trap conversion out of range at 8:12
bb2:
    _6 = convert _1 to i32
    return _6
}

func f2 code(_0: char) -> i8 {
    _1: bool
    _2: i8
bb0:
    _1 = gt _0, '\u{7f}'
    branch _1, bb1, bb2
bb1:
    trap conversion out of range at 12:12
bb2:
    _2 = convert _0 to i8
    return _2
}

func f3 main() -> () {
    _0: u8
    _1: i32
    _2: i8
    _3: f32
    _4: u16
    _5: u8
bb0:
    _0 = call f0(200_i64)
    print _0
    print newline
    _1 = call f1(-2.5_f64)
    print _1
    print newline
    _2 = call f2('A')
    print _2
    print newline
    _3 = convert 7_i64 to f32
    print _3
    print newline
    _4 = convert 300_i64 to u16
    print _4
    print newline
    _5 = convert 2.0_f64 to u8
    print _5
    print newline
    return
}
"#,
    );
}

#[test]
fn conversions_that_cannot_trap_have_no_check() {
    let text = "func widen(x: u8) -> i64 {
    return x as i64
}

func same(x: i64) -> i64 {
    return x as i64
}

func scalar(c: char) -> u32 {
    return c as u32
}

func single(x: f64) -> f32 {
    return x as f32
}

func main() {
    let a = widen(1)
    let b = same(2)
    let c = scalar('a')
    let d = single(0.5)
}
";
    let program = lower(text).to_string();
    assert!(!program.contains("trap"), "{program}");
    assert!(
        program.contains("    _1 = convert _0 to i64\n"),
        "{program}"
    );
    assert!(program.contains("bb0:\n    return _0\n"), "{program}");
    assert!(
        program.contains("    _1 = convert _0 to u32\n"),
        "{program}"
    );
    assert!(
        program.contains("    _1 = convert _0 to f32\n"),
        "{program}"
    );
}

#[test]
fn a_float_conversion_to_an_unsigned_type_starts_its_range_at_zero() {
    let text = "func bytes(x: f32) -> u16 {
    return x as u16
}

func main() {
    let b = bytes(1.5)
}
";
    let program = lower(text).to_string();
    assert!(program.contains("    _1 = trunc _0\n"), "{program}");
    assert!(program.contains("    _2 = ge _1, 0.0_f32\n"), "{program}");
    assert!(
        program.contains("    _3 = lt _1, 65536.0_f32\n"),
        "{program}"
    );
}

#[test]
fn compound_assignment_applies_its_operator_with_its_checks() {
    let text = "func count(n: u8) -> u8 {
    var total: u8 = 0
    total += n
    total <<= 1
    total /= 3
    return total
}

func main() {
    let x = count(5)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 count(_0: u8) -> u8 {
    _1: u8
    _2: bool
    _3: u8
    _4: u8
    _5: u8
bb0:
    _1 = 0_u8
    _2 = overflows add _1, _0
    branch _2, bb1, bb2
bb1:
    trap integer overflow at 3:11
bb2:
    _3 = add _1, _0
    _1 = _3
    _4 = shl _1, 1_u8
    _1 = _4
    _5 = div _1, 3_u8
    _1 = _5
    return _1
}

func f1 main() -> () {
    _0: u8
    _1: u8
bb0:
    _0 = call f0(5_u8)
    _1 = _0
    return
}
"#,
    );
}

#[test]
fn break_and_continue_leave_or_repeat_the_innermost_loop() {
    let text = "func nested() {
    var i = 0
    while i < 3 {
        var j = 0
        while true {
            if j == 2 {
                break
            }
            j += 1
            continue
        }
        i += 1
    }
}

func main() {
    nested()
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 nested() -> () {
    _0: i64
    _1: bool
    _2: i64
    _3: bool
    _4: bool
    _5: i64
    _6: bool
    _7: i64
bb0:
    _0 = 0_i64
    goto bb1
bb1:
    _1 = lt _0, 3_i64
    branch _1, bb2, bb3
bb2:
    _2 = 0_i64
    goto bb4
bb3:
    return
bb4:
    goto bb5
bb5:
    _3 = eq _2, 2_i64
    branch _3, bb7, bb8
bb6:
    _6 = overflows add _0, 1_i64
    branch _6, bb11, bb12
bb7:
    goto bb6
bb8:
    _4 = overflows add _2, 1_i64
    branch _4, bb9, bb10
bb9:
    trap integer overflow at 9:15
bb10:
    _5 = add _2, 1_i64
    _2 = _5
    goto bb4
bb11:
    trap integer overflow at 12:11
bb12:
    _7 = add _0, 1_i64
    _0 = _7
    goto bb1
}

func f1 main() -> () {
bb0:
    call f0()
    return
}
"#,
    );
}

#[test]
fn shadowing_bindings_get_their_own_locals_and_returning_branches_end_nothing() {
    let text = "func pick(x: i64) -> i64 {
    let y = x
    if y > 0 {
        let y = 1
        return y
    } else if y < 0 {
        return -1
    } else {
        return 0
    }
}

func main() {
    let p = pick(-5)
}
";
    assert_pir(
        text,
        r#"program "main.pgr", main f1

func f0 pick(_0: i64) -> i64 {
    _1: i64
    _2: bool
    _3: i64
    _4: bool
bb0:
    _1 = _0
    _2 = gt _1, 0_i64
    branch _2, bb1, bb2
bb1:
    _3 = 1_i64
    return _3
bb2:
    _4 = lt _1, 0_i64
    branch _4, bb3, bb4
bb3:
    return -1_i64
bb4:
    return 0_i64
bb5:
    unreachable
}

func f1 main() -> () {
    _0: i64
    _1: i64
bb0:
    _0 = call f0(-5_i64)
    _1 = _0
    return
}
"#,
    );
}

#[test]
fn code_after_a_return_goes_to_a_block_that_nothing_jumps_to() {
    let text = "import std.io

func early() {
    return
    io.println(1)
}

func main() {
    early()
}
";
    let program = lower(text).to_string();
    assert!(
        program
            .contains("bb0:\n    return\nbb1:\n    print 1_i64\n    print newline\n    return\n}"),
        "{program}"
    );
}
