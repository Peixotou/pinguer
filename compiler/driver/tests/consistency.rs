//! Compile-time evaluation and the runtime agree: a constant's value is
//! printed as the same computation at run time would be, and every kind of
//! trap the runtime reports is one that constant evaluation reports
//! (ADR-0033, ADR-0036).

use pinguer_diagnostics::Diagnostics;
use pinguer_runtime::format;
use pinguer_runtime::report::Trap;
use pinguer_semantic::{Type, Value};
use pinguer_source::SourceMap;

/// Checks `const X... = <initializer>` and returns the value and type of
/// `X`, and the codes of the diagnostics.
fn constant(declaration: &str) -> (Option<Value>, Type, Vec<String>) {
    let text = format!("{declaration}\nfunc main() {{\n}}\n");
    let mut map = SourceMap::new();
    let file = map.add("test.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    let analysis = frontend.analysis().unwrap();
    let symbol = analysis.symbols().iter().find(|s| &*s.name == "X").unwrap();
    let codes = diagnostics
        .iter()
        .map(|d| d.code.map_or_else(String::new, |code| code.to_string()))
        .collect();
    (symbol.value.clone(), symbol.ty, codes)
}

/// The text the runtime prints for `value` of type `ty`, through the
/// formatting of the interface function generated code would call
/// (ABI.md §5.2).
fn printed(value: &Value, ty: Type) -> String {
    let bytes = match value {
        Value::Unit => panic!("the unit value cannot be printed"),
        Value::Bool(b) => format::boolean(*b).to_vec(),
        Value::Int(v) if ty.is_signed() => format::signed(i64::try_from(*v).unwrap())
            .as_bytes()
            .to_vec(),
        Value::Int(v) => format::unsigned(u64::try_from(*v).unwrap())
            .as_bytes()
            .to_vec(),
        Value::F32(v) => format::float32(*v).as_bytes().to_vec(),
        Value::F64(v) => format::float64(*v).as_bytes().to_vec(),
        Value::Char(c) => format::character(u32::from(*c))
            .unwrap()
            .as_bytes()
            .to_vec(),
        Value::String(s) => s.as_bytes().to_vec(),
    };
    String::from_utf8(bytes).unwrap()
}

#[test]
fn constant_values_print_as_specified() {
    for (declaration, expected) in [
        ("const X = 7 / -2", "-3"),
        ("const X = -7 % 2", "-1"),
        ("const X: i8 = -128", "-128"),
        (
            "const X: i64 = -9223372036854775807 - 1",
            "-9223372036854775808",
        ),
        (
            "const X: u64 = 18446744073709551615",
            "18446744073709551615",
        ),
        ("const X: u8 = 200 + 55", "255"),
        ("const X: i16 = -1 >> 3", "-1"),
        ("const X: u8 = 0xFF << 4", "240"),
        ("const X = 0.1 + 0.2", "0.30000000000000004"),
        ("const X: f32 = 0.1 + 0.2", "0.3"),
        ("const X: f32 = 16777217.0", "16777216.0"),
        ("const X = -0.0", "-0.0"),
        ("const X = 1.0 / 0.0", "inf"),
        ("const X = -1.0 / 0.0", "-inf"),
        ("const X = 0.0 / 0.0", "NaN"),
        ("const X = 1e16", "1e16"),
        ("const X = 0.0001", "0.0001"),
        ("const X = 1.0 / 100000.0", "1e-5"),
        ("const X = 2.9 as i32", "2"),
        ("const X = 9007199254740993 as f64", "9007199254740992.0"),
        ("const X = '\\u{e9}' as u8", "233"),
        ("const X = 'p'", "p"),
        ("const X = \"ol\\u{e1}\"", "ol\u{e1}"),
        ("const X = 1 < 2 && !false", "true"),
        ("const X = 0.0 / 0.0 == 0.0 / 0.0", "false"),
    ] {
        let (value, ty, codes) = constant(declaration);
        assert!(codes.is_empty(), "{declaration}: {codes:?}");
        let value = value.unwrap_or_else(|| panic!("{declaration}: no value"));
        assert_eq!(printed(&value, ty), expected, "{declaration}");
    }
}

/// The code with which constant evaluation reports a kind of trap.
fn code(trap: Trap) -> &'static str {
    match trap {
        Trap::IntegerOverflow => "P4020",
        Trap::DivisionByZero | Trap::RemainderByZero => "P4021",
        Trap::ShiftOutOfRange => "P4022",
        Trap::ConversionOutOfRange => "P4023",
    }
}

#[test]
fn every_runtime_trap_is_one_constant_evaluation_reports() {
    let mut covered = Vec::new();
    for (trap, declaration) in [
        (Trap::IntegerOverflow, "const X: i8 = 127 + 1"),
        (Trap::IntegerOverflow, "const X: i8 = -128 / -1"),
        (Trap::DivisionByZero, "const X = 1 / 0"),
        (Trap::RemainderByZero, "const X = 1 % 0"),
        (Trap::ShiftOutOfRange, "const X: u8 = 1 << 8"),
        (Trap::ConversionOutOfRange, "const X = 256 as u8"),
        (Trap::ConversionOutOfRange, "const X = (0.0 / 0.0) as i32"),
        (Trap::ConversionOutOfRange, "const X = '\u{1F427}' as u8"),
    ] {
        let (value, _, codes) = constant(declaration);
        assert_eq!(codes, [code(trap)], "{declaration}");
        assert_eq!(value, None, "{declaration}");
        covered.push(trap);
    }
    for trap in Trap::ALL {
        assert!(covered.contains(&trap), "{trap:?}");
    }
}

#[test]
fn compile_time_and_run_time_reports_name_traps_alike() {
    let message = |declaration: &str| {
        let text = format!("{declaration}\nfunc main() {{\n}}\n");
        let mut map = SourceMap::new();
        let file = map.add("test.pgr", text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let _ = pinguer_driver::frontend(&map, file, &mut diagnostics);
        diagnostics.as_slice()[0].message.clone()
    };
    assert!(message("const X: i8 = 127 + 1").starts_with(Trap::IntegerOverflow.name()));
    assert_eq!(message("const X = 1 / 0"), Trap::DivisionByZero.name());
    assert_eq!(message("const X = 1 % 0"), Trap::RemainderByZero.name());
}
