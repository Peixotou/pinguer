//! Behavioural tests for the semantic analysis, one module per area of the
//! specification.

use pinguer_diagnostics::Diagnostics;
use pinguer_semantic::{Analysis, SymbolKind};
use pinguer_source::SourceMap;

/// The result of analysing one source text.
struct Checked {
    tree: pinguer_ast::File,
    analysis: Analysis,
    /// Codes of the semantic diagnostics, in order.
    codes: Vec<String>,
    /// Their messages.
    messages: Vec<String>,
    /// The source text that each one's primary label covers.
    labelled: Vec<String>,
    /// The source text that each one's secondary labels cover.
    secondary: Vec<Vec<String>>,
}

/// Analyses `text` as [`check_program`] does, appending a `main` function
/// unless the text declares one: tests of anything but the entry point need
/// one to be free of other diagnostics. Appending keeps the node IDs, spans
/// and symbols of `text` unchanged.
fn check(text: &str) -> Checked {
    if text.contains("func main") {
        check_program(text)
    } else {
        check_program(&format!(
            "{text}
func main() {{
}}"
        ))
    }
}

/// Lexes, parses and analyses `text`, which must be free of lexical and
/// syntax errors.
fn check_program(text: &str) -> Checked {
    let mut map = SourceMap::new();
    let file = map.add("test.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
    let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
    assert!(
        diagnostics.is_empty(),
        "{text:?}: {:?}",
        diagnostics.as_slice()
    );
    let analysis = pinguer_semantic::analyze(&tree, &mut diagnostics);
    let snippet = |label: &pinguer_diagnostics::Label| map.snippet(label.span).to_owned();
    Checked {
        codes: diagnostics
            .iter()
            .map(|d| d.code.map_or_else(String::new, |code| code.to_string()))
            .collect(),
        messages: diagnostics.iter().map(|d| d.message.clone()).collect(),
        labelled: diagnostics
            .iter()
            .map(|d| d.main_label().map(snippet).unwrap_or_default())
            .collect(),
        secondary: diagnostics
            .iter()
            .map(|d| {
                d.labels
                    .iter()
                    .filter(|label| label.style == pinguer_diagnostics::LabelStyle::Secondary)
                    .map(snippet)
                    .collect()
            })
            .collect(),
        tree,
        analysis,
    }
}

/// Every expression of `file`, in pre-order.
fn expressions(file: &pinguer_ast::File) -> Vec<&pinguer_ast::Expr> {
    use pinguer_ast::{ExprKind, ItemKind, StmtKind};
    fn expr<'a>(e: &'a pinguer_ast::Expr, out: &mut Vec<&'a pinguer_ast::Expr>) {
        out.push(e);
        match &e.kind {
            ExprKind::Paren(inner)
            | ExprKind::Unary { operand: inner, .. }
            | ExprKind::Cast { operand: inner, .. }
            | ExprKind::Member { base: inner, .. } => expr(inner, out),
            ExprKind::Binary { first, rest } => {
                expr(first, out);
                rest.iter().for_each(|pair| expr(&pair.operand, out));
            }
            ExprKind::Call { callee, args } => {
                expr(callee, out);
                args.iter().for_each(|arg| expr(arg, out));
            }
            ExprKind::Literal(_) | ExprKind::Name(_) | ExprKind::Error => {}
        }
    }
    fn block<'a>(b: &'a pinguer_ast::Block, out: &mut Vec<&'a pinguer_ast::Expr>) {
        for stmt in &b.stmts {
            match &stmt.kind {
                StmtKind::Binding(binding) => expr(&binding.value, out),
                StmtKind::Assign { value, .. } | StmtKind::Expr(value) => expr(value, out),
                StmtKind::Return(value) => value.iter().for_each(|v| expr(v, out)),
                StmtKind::If(if_stmt) => {
                    for branch in &if_stmt.branches {
                        expr(&branch.cond, out);
                        block(&branch.block, out);
                    }
                    if let Some(b) = &if_stmt.else_block {
                        block(b, out);
                    }
                }
                StmtKind::While { cond, body } => {
                    expr(cond, out);
                    block(body, out);
                }
                StmtKind::Block(b) => block(b, out),
                StmtKind::Break | StmtKind::Continue | StmtKind::Error => {}
            }
        }
    }
    let mut out = Vec::new();
    for item in &file.items {
        match &item.kind {
            ItemKind::Func(func) => block(&func.body, &mut out),
            ItemKind::Const(binding) => expr(&binding.value, &mut out),
            ItemKind::Import(_) | ItemKind::Error => {}
        }
    }
    out
}

impl Checked {
    /// Each name expression, in pre-order, with the index of the symbol it
    /// resolved to.
    fn references(&self) -> Vec<(String, Option<usize>)> {
        expressions(&self.tree)
            .into_iter()
            .filter_map(|e| match &e.kind {
                pinguer_ast::ExprKind::Name(name) => Some((
                    name.name.to_string(),
                    self.analysis.symbol_of(e.id).map(|id| id.index()),
                )),
                _ => None,
            })
            .collect()
    }

    /// The index of the `n`-th symbol named `name`, counting from 0.
    fn symbol(&self, name: &str, n: usize) -> usize {
        self.analysis
            .symbols()
            .iter()
            .enumerate()
            .filter(|(_, symbol)| &*symbol.name == name)
            .nth(n)
            .unwrap_or_else(|| panic!("no symbol {name} #{n}"))
            .0
    }
}

impl Checked {
    /// The type recorded for each expression, in pre-order.
    fn types(&self) -> Vec<Option<pinguer_semantic::Type>> {
        expressions(&self.tree)
            .into_iter()
            .map(|e| self.analysis.type_of(e.id))
            .collect()
    }

    /// The type of the first symbol named `name`.
    fn type_of_symbol(&self, name: &str) -> pinguer_semantic::Type {
        self.analysis.symbols()[self.symbol(name, 0)].ty
    }
}

mod unit_literals {
    use super::*;
    use pinguer_semantic::{Type, Value};

    #[test]
    fn unit_constants_bindings_arguments_and_returns_have_the_unit_type() {
        let checked = check_program(
            "const FORWARD: void = LATER\nconst LATER = ()\nconst IDENTITY = FORWARD as () as void\nfunc take(a: void, b: ()) -> void { return a }\nfunc main() {\n    const LOCAL = IDENTITY\n    let inferred = ()\n    var assigned: void = (())\n    assigned = LOCAL\n    take(assigned, ())\n    return ()\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        for name in [
            "FORWARD", "LATER", "IDENTITY", "take", "a", "b", "LOCAL", "inferred", "assigned",
        ] {
            assert_eq!(checked.type_of_symbol(name), Type::Unit, "{name}");
        }
        let constants: Vec<_> = checked
            .analysis
            .symbols()
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::Const)
            .map(|symbol| (&*symbol.name, symbol.value.clone()))
            .collect();
        assert_eq!(
            constants,
            [
                ("FORWARD", Some(Value::Unit)),
                ("LATER", Some(Value::Unit)),
                ("IDENTITY", Some(Value::Unit)),
                ("LOCAL", Some(Value::Unit))
            ]
        );
    }

    #[test]
    fn unit_has_no_printing_comparison_or_nonidentity_conversion() {
        for (text, code) in [
            ("const X: i64 = ()", "P4001"),
            ("const X = () as i64", "P4007"),
            ("const X = 1 as void", "P4007"),
            ("const X = () == ()", "P4005"),
            ("const X = () != ()", "P4005"),
            ("const X = () < ()", "P4005"),
            ("const X = -()", "P4006"),
            ("import std.io\nfunc main() { io.println(()) }", "P4010"),
            ("func main() { () }", "P4011"),
            ("func main() { ()() }", "P4008"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, [code], "{text}: {:?}", checked.messages);
            for symbol in checked
                .analysis
                .symbols()
                .iter()
                .filter(|symbol| symbol.kind == SymbolKind::Const)
            {
                assert!(symbol.value.is_none(), "{text}: {:?}", symbol.value);
            }
        }
    }

    #[test]
    fn unit_literals_preserve_constant_cycles_and_later_trap_diagnostics() {
        assert_eq!(
            check("const A: void = B\nconst B: void = A").codes,
            ["P4018"]
        );
        assert_eq!(
            check("func main() {\nlet unit = ()\nlet bad = 1 / 0\n}").codes,
            ["P4021"]
        );
        assert_eq!(
            check("func make() -> void { return () }\nconst X = make()").codes,
            ["P4019"]
        );
    }
}

mod inference {
    use super::*;
    use pinguer_semantic::Type;

    #[test]
    fn literals_without_context_have_their_default_types() {
        let checked = check(
            "func f() {\n    let a = 1\n    let b = 1.5\n    let c = true\n    let d = 'x'\n    let e = \"s\"\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let expected = [Type::I64, Type::F64, Type::Bool, Type::Char, Type::String];
        assert_eq!(checked.types(), expected.map(Some));
        for (name, ty) in ["a", "b", "c", "d", "e"].iter().zip(expected) {
            assert_eq!(checked.type_of_symbol(name), ty, "{name}");
        }
    }

    #[test]
    fn bindings_without_annotations_take_their_initializers_type() {
        let checked = check(
            "func f(p: u8) {\n    let a = p\n    var b = a\n    const c = 'c'\n    let d = c\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        for (name, ty) in [
            ("a", Type::U8),
            ("b", Type::U8),
            ("c", Type::Char),
            ("d", Type::Char),
        ] {
            assert_eq!(checked.type_of_symbol(name), ty, "{name}");
        }
    }

    #[test]
    fn an_annotation_gives_the_binding_its_type() {
        let checked = check("func f() {\n    let a: u16 = 1\n    let b = a\n}");
        assert_eq!(checked.type_of_symbol("a"), Type::U16);
        assert_eq!(checked.type_of_symbol("b"), Type::U16);
    }

    #[test]
    fn literals_take_the_expected_type_they_can_have() {
        let checked = check(
            "func f() {
    let a: u8 = 1
    let b: f32 = 2.5
    let c: i16 = (3)
}",
        );
        assert_eq!(
            checked.types(),
            [Type::U8, Type::F32, Type::I16, Type::I16].map(Some)
        );
    }

    #[test]
    fn parentheses_have_the_type_of_their_contents() {
        let checked = check("func f() {\n    let a = ((true))\n}");
        assert_eq!(checked.types(), [Some(Type::Bool); 3]);
    }

    #[test]
    fn a_reference_to_an_undefined_name_has_the_error_type() {
        let checked = check("func f() {\n    let a = missing\n}");
        assert_eq!(checked.codes, ["P3004"]);
        assert_eq!(checked.types(), [Some(Type::Error)]);
        assert_eq!(checked.type_of_symbol("a"), Type::Error);
    }
}

mod arithmetic {
    use super::*;
    use pinguer_semantic::Type;

    /// Checks `text` as the body of `func f(a: u8, b: u16, v: u16, x: int,
    /// y: f32)`.
    fn body(text: &str) -> Checked {
        check(&format!(
            "func f(a: u8, b: u16, v: u16, x: int, y: f32) {{\n{text}\n}}"
        ))
    }

    #[test]
    fn every_arithmetic_operator_applies_to_integers_and_floats() {
        for op in ["+", "-", "*", "/", "%"] {
            for (operands, ty) in [
                ("x, x", Type::I64),
                ("y, y", Type::F32),
                ("v, v", Type::U16),
            ] {
                let (l, r) = operands.split_once(", ").unwrap();
                let checked = body(&format!("    let z = {l} {op} {r}"));
                assert!(
                    checked.codes.is_empty(),
                    "{op} {operands}: {:?}",
                    checked.messages
                );
                assert_eq!(checked.type_of_symbol("z"), ty);
            }
        }
    }

    #[test]
    fn literals_take_the_type_of_the_other_operand_in_either_order() {
        for text in [
            "    let r = v + 1",
            "    let r = 1 + v",
            "    let r = 2 * (1 + v) - 3",
        ] {
            let checked = body(text);
            assert!(checked.codes.is_empty(), "{text}: {:?}", checked.messages);
            assert!(
                checked.types().iter().all(|&ty| ty == Some(Type::U16)),
                "{text}: {:?}",
                checked.types()
            );
            assert_eq!(checked.type_of_symbol("r"), Type::U16);
        }
    }

    #[test]
    fn literal_chains_take_the_expected_type() {
        let checked = body("    let r: u16 = 1 + 2 * (4 - 3)");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert!(
            checked.types().iter().all(|&ty| ty == Some(Type::U16)),
            "{:?}",
            checked.types()
        );
        let checked = body("    let r: f32 = 1.5 + 2.5");
        assert!(checked.types().iter().all(|&ty| ty == Some(Type::F32)));
    }

    #[test]
    fn literal_chains_without_context_take_the_first_literals_default() {
        let checked = body("    let i = 1 + 2\n    let d = 1.5 * 2.0");
        assert_eq!(checked.type_of_symbol("i"), Type::I64);
        assert_eq!(checked.type_of_symbol("d"), Type::F64);
    }

    #[test]
    fn operands_of_different_types_are_a_mismatch() {
        let checked = body("    let r = a + b");
        assert_eq!(checked.codes, ["P4001"]);
        assert_eq!(checked.messages, ["expected `u8`, found `u16`"]);
        assert_eq!(checked.labelled, ["b"]);
        assert_eq!(checked.secondary, [vec!["a".to_owned()]]);
        // A floating-point literal never becomes an integer, in either order.
        for text in ["    let r = x + 1.5", "    let r = 1.5 + x"] {
            let checked = body(text);
            assert_eq!(checked.codes, ["P4003"], "{text}");
            assert_eq!(checked.labelled, ["1.5"], "{text}");
        }
    }

    #[test]
    fn a_literal_must_fit_the_type_of_the_other_operand() {
        let checked = body("    let r = v + 70000");
        assert_eq!(checked.codes, ["P4002"]);
        assert_eq!(checked.messages, ["integer literal out of range for `u16`"]);
    }

    #[test]
    fn arithmetic_does_not_apply_to_other_types() {
        for (operands, ty) in [
            ("true, false", "bool"),
            ("\"a\", \"b\"", "string"),
            ("'a', 'b'", "char"),
        ] {
            let (l, r) = operands.split_once(", ").unwrap();
            let checked = body(&format!("    let r = {l} + {r}"));
            assert_eq!(checked.codes, ["P4005"], "{operands}");
            assert_eq!(
                checked.messages,
                [format!("operator `+` cannot be applied to `{ty}`")]
            );
            assert_eq!(checked.labelled, ["+"]);
            assert_eq!(checked.type_of_symbol("r"), Type::Error);
        }
        // One diagnostic, not also a mismatch for the literal.
        assert_eq!(body("    let r = true + 1").codes, ["P4005"]);
    }

    #[test]
    fn the_operator_next_to_the_operand_that_gives_the_type_is_reported() {
        for (text, operator) in [
            ("    let r = 1 + 2 - \"s\"", "-"),
            ("    let r = 1 * 'c' / 2", "*"),
            ("    let r = true + 1 - 2", "+"),
        ] {
            let checked = body(text);
            assert_eq!(checked.codes, ["P4005"], "{text:?}");
            assert_eq!(checked.labelled, [operator], "{text:?}");
            assert!(checked.messages[0].starts_with(&format!("operator `{operator}`")));
        }
    }

    #[test]
    fn erroneous_operands_are_not_reported_again() {
        assert_eq!(body("    let r = missing + 1 + v").codes, ["P3004"]);
        assert_eq!(body("    let r = (true + true) * 2").codes, ["P4005"]);
    }

    #[test]
    fn long_chains_are_typed_operand_by_operand() {
        let terms = vec!["v"; 2000].join(" - ");
        let checked = body(&format!("    let r = {terms} + 1"));
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.type_of_symbol("r"), Type::U16);
    }
}

mod unary {
    use super::*;
    use pinguer_semantic::Type;

    fn body(text: &str) -> Checked {
        check(&format!(
            "func f(a: u8, x: int, y: f64, b: bool) {{\n{text}\n}}"
        ))
    }

    #[test]
    fn prefix_operators_apply_to_their_types() {
        for (text, ty) in [
            ("-x", Type::I64),
            ("-y", Type::F64),
            ("~x", Type::I64),
            ("~a", Type::U8),
            ("!b", Type::Bool),
            ("!!b", Type::Bool),
            ("- -x", Type::I64),
        ] {
            let checked = body(&format!("    let r = {text}"));
            assert!(checked.codes.is_empty(), "{text}: {:?}", checked.messages);
            assert_eq!(checked.type_of_symbol("r"), ty, "{text}");
        }
    }

    #[test]
    fn prefix_operators_do_not_apply_to_other_types() {
        for (text, op, ty) in [
            ("-a", "-", "u8"),
            ("-b", "-", "bool"),
            ("~y", "~", "f64"),
            ("~b", "~", "bool"),
            ("!x", "!", "i64"),
            ("!1", "!", "i64"),
            ("-'c'", "-", "char"),
        ] {
            let checked = body(&format!("    let r = {text}"));
            assert_eq!(checked.codes, ["P4006"], "{text}");
            assert_eq!(
                checked.messages,
                [format!("operator `{op}` cannot be applied to `{ty}`")]
            );
            assert_eq!(checked.labelled, [op], "{text}");
        }
    }

    #[test]
    fn an_unsigned_negative_literal_is_a_negation_of_an_unsigned_value() {
        for text in ["let r: u8 = -1", "let r: u64 = -0"] {
            let checked = body(&format!("    {text}"));
            assert_eq!(checked.codes, ["P4006"], "{text}");
        }
    }

    #[test]
    fn the_operand_takes_the_expected_type() {
        let checked = body("    let r: i8 = -(5)\n    let s: u16 = ~0\n    let t: f32 = -1.5");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.type_of_symbol("s"), Type::U16);
        assert_eq!(checked.type_of_symbol("t"), Type::F32);
        // Only `-` directly before a literal forms a negative literal.
        let checked = body("    let r: i8 = -(128)");
        assert_eq!(checked.codes, ["P4002"]);
    }
}

mod bitwise {
    use super::*;
    use pinguer_semantic::Type;

    fn body(text: &str) -> Checked {
        check(&format!(
            "func f(a: u8, x: int, y: f64, b: bool) {{\n{text}\n}}"
        ))
    }

    #[test]
    fn bitwise_operators_apply_to_integers() {
        for op in ["&", "|", "^"] {
            for (operands, ty) in [
                ("a, a", Type::U8),
                ("x, x", Type::I64),
                ("a, 0xF0", Type::U8),
                ("0xF0, a", Type::U8),
            ] {
                let (l, r) = operands.split_once(", ").unwrap();
                let checked = body(&format!("    let r = {l} {op} {r}"));
                assert!(
                    checked.codes.is_empty(),
                    "{op} {operands}: {:?}",
                    checked.messages
                );
                assert_eq!(checked.type_of_symbol("r"), ty);
            }
        }
        // Literals take the expected type.
        let checked = body("    let r: u16 = 1 | 2 & 3");
        assert!(checked.types().iter().all(|&ty| ty == Some(Type::U16)));
    }

    #[test]
    fn bitwise_operators_do_not_apply_to_bool_or_floats() {
        for (text, op, ty) in [
            ("b & b", "&", "bool"),
            ("b | true", "|", "bool"),
            ("y ^ y", "^", "f64"),
        ] {
            let checked = body(&format!("    let r = {text}"));
            assert_eq!(checked.codes, ["P4005"], "{text}");
            assert_eq!(
                checked.messages,
                [format!("operator `{op}` cannot be applied to `{ty}`")]
            );
        }
    }

    #[test]
    fn a_literal_must_fit_the_other_operand() {
        assert_eq!(body("    let r = a & 0x100").codes, ["P4002"]);
    }
}

mod shifts {
    use super::*;
    use pinguer_semantic::Type;

    #[test]
    fn shifts_apply_to_every_integer_type() {
        for ty in ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"] {
            let checked = check(&format!(
                "func f(v: {ty}, n: {ty}) {{\n    let a = v << n\n    let b = v >> 1\n    let c = 1 << n\n}}"
            ));
            assert!(checked.codes.is_empty(), "{ty}: {:?}", checked.messages);
            let ty = Type::from_name(ty).unwrap();
            for name in ["a", "b", "c"] {
                assert_eq!(checked.type_of_symbol(name), ty);
            }
        }
    }

    #[test]
    fn the_shift_amount_has_the_type_of_the_value() {
        let checked = check("func f(v: u8, n: int) {\n    let a = v << n\n}");
        assert_eq!(checked.codes, ["P4001"]);
        assert_eq!(checked.messages, ["expected `u8`, found `i64`"]);
    }

    #[test]
    fn shifts_do_not_apply_to_other_types() {
        for text in ["1.5 << 2.0", "true >> false", "'a' << 'b'"] {
            let checked = check(&format!("func f() {{\n    let a = {text}\n}}"));
            assert_eq!(checked.codes, ["P4005"], "{text}");
        }
    }

    #[test]
    fn an_amount_out_of_range_is_not_a_type_error() {
        // It traps, or is a constant evaluation error; it is a valid type.
        let checked = check("func f(v: u8) {\n    let a = v << 9\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }
}

mod comparisons {
    use super::*;
    use pinguer_semantic::Type;

    fn body(text: &str) -> Checked {
        check(&format!(
            "func f(a: u8, x: int, y: f64, b: bool, c: char, s: string) {{\n{text}\n}}"
        ))
    }

    #[test]
    fn equality_applies_to_every_primitive_type_and_gives_bool() {
        for op in ["==", "!="] {
            for operand in ["a", "x", "y", "b", "c", "s"] {
                let checked = body(&format!("    let r = {operand} {op} {operand}"));
                assert!(
                    checked.codes.is_empty(),
                    "{operand} {op}: {:?}",
                    checked.messages
                );
                assert_eq!(checked.type_of_symbol("r"), Type::Bool);
            }
        }
    }

    #[test]
    fn ordering_applies_to_numbers_and_characters() {
        for op in ["<", "<=", ">", ">="] {
            for operand in ["a", "x", "y", "c"] {
                let checked = body(&format!("    let r = {operand} {op} {operand}"));
                assert!(
                    checked.codes.is_empty(),
                    "{operand} {op}: {:?}",
                    checked.messages
                );
                assert_eq!(checked.type_of_symbol("r"), Type::Bool);
            }
            for (operand, ty) in [("b", "bool"), ("s", "string")] {
                let checked = body(&format!("    let r = {operand} {op} {operand}"));
                assert_eq!(checked.codes, ["P4005"], "{operand} {op}");
                assert_eq!(
                    checked.messages,
                    [format!("operator `{op}` cannot be applied to `{ty}`")]
                );
                // Still `bool`, so that its uses are not reported.
                assert_eq!(checked.type_of_symbol("r"), Type::Bool);
            }
        }
    }

    #[test]
    fn literals_take_the_other_operands_type() {
        let checked = body("    let r = a < 200\n    let t = 200 > a\n    let u = a == 300");
        assert_eq!(checked.codes, ["P4002"]);
        assert_eq!(checked.labelled, ["300"]);
        // Literals alone compare as their default type.
        let checked = body("    let r = 1 < 2\n    let t = 1.5 == 2.5");
        assert!(checked.codes.is_empty());
        assert_eq!(checked.types()[1..3], [Some(Type::I64); 2]);
    }

    #[test]
    fn operands_of_different_types_are_a_mismatch() {
        let checked = body("    let r = x == y");
        assert_eq!(checked.codes, ["P4001"]);
        assert_eq!(checked.messages, ["expected `i64`, found `f64`"]);
        assert_eq!(body("    let r = c == 1").codes, ["P4001"]);
    }

    #[test]
    fn bitwise_operators_bind_more_tightly_than_comparisons() {
        // `(a & 0x0F) == 0`: both literals are `u8`.
        let checked = body("    let r = a & 0x0F == 0");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.type_of_symbol("r"), Type::Bool);
        assert!(checked.types()[1..].iter().all(|&ty| ty == Some(Type::U8)));
    }
}

mod logical {
    use super::*;
    use pinguer_semantic::Type;

    #[test]
    fn logical_operators_take_and_give_bool() {
        let checked = check("func f(a: bool, b: bool) {\n    let r = a && b || !a && true\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.type_of_symbol("r"), Type::Bool);
    }

    #[test]
    fn every_operand_must_be_bool() {
        let checked = check("func f(a: bool, x: int) {\n    let r = a && x\n    let s = 1 || 2\n}");
        assert_eq!(checked.codes, ["P4001"; 3]);
        assert_eq!(checked.labelled, ["x", "1", "2"]);
        assert_eq!(checked.messages[0], "expected `bool`, found `i64`");
        assert_eq!(checked.type_of_symbol("r"), Type::Bool);
    }

    #[test]
    fn comparisons_bind_more_tightly() {
        let checked = check("func f(x: int, y: f64) {\n    let r = x < 1 && y > 2.0 || x == 0\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }
}

mod conversions {
    use super::*;
    use pinguer_semantic::Type;

    const INTEGERS: [&str; 8] = ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"];

    /// The codes of `let r = v as <to>` with `v: <from>`, and the type of `r`.
    pub(super) fn convert(from: &str, to: &str) -> (Vec<String>, Type) {
        let checked = check(&format!("func f(v: {from}) {{\n    let r = v as {to}\n}}"));
        let ty = checked.type_of_symbol("r");
        (checked.codes, ty)
    }

    #[test]
    fn every_type_converts_to_itself() {
        for ty in ["bool", "i8", "u64", "int", "f32", "f64", "char", "string"] {
            let (codes, result) = convert(ty, ty);
            assert!(codes.is_empty(), "{ty}: {codes:?}");
            assert_eq!(result, Type::from_name(ty).unwrap());
        }
    }

    #[test]
    fn every_integer_type_converts_to_every_integer_type() {
        for from in INTEGERS {
            for to in INTEGERS {
                let (codes, result) = convert(from, to);
                assert!(codes.is_empty(), "{from} as {to}: {codes:?}");
                assert_eq!(result, Type::from_name(to).unwrap());
            }
        }
    }

    #[test]
    fn every_integer_type_converts_to_both_floating_point_types() {
        for from in INTEGERS {
            for to in ["f32", "f64"] {
                let (codes, result) = convert(from, to);
                assert!(codes.is_empty(), "{from} as {to}: {codes:?}");
                assert_eq!(result, Type::from_name(to).unwrap());
            }
        }
    }

    #[test]
    fn both_floating_point_types_convert_to_every_integer_type() {
        for from in ["f32", "f64"] {
            for to in INTEGERS {
                let (codes, result) = convert(from, to);
                assert!(codes.is_empty(), "{from} as {to}: {codes:?}");
                assert_eq!(result, Type::from_name(to).unwrap());
            }
        }
        // A floating-point literal is an `f64`.
        let checked = check("func f() {\n    let r = 1.5 as int\n}");
        assert_eq!(checked.types(), [Some(Type::I64), Some(Type::F64)]);
    }

    #[test]
    fn floating_point_types_convert_to_each_other() {
        for (from, to) in [("f32", "f64"), ("f64", "f32")] {
            let (codes, result) = convert(from, to);
            assert!(codes.is_empty(), "{from} as {to}: {codes:?}");
            assert_eq!(result, Type::from_name(to).unwrap());
        }
    }

    #[test]
    fn characters_convert_to_every_integer_type() {
        for to in INTEGERS {
            let (codes, result) = convert("char", to);
            assert!(codes.is_empty(), "char as {to}: {codes:?}");
            assert_eq!(result, Type::from_name(to).unwrap());
        }
    }

    #[test]
    fn every_other_conversion_is_rejected() {
        let all = [
            "bool", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "char",
            "string",
        ];
        let numeric = |ty: &str| ty.starts_with(['i', 'u', 'f']);
        let allowed = |from: &str, to: &str| {
            from == to
                || (numeric(from) && numeric(to))
                || (from == "char" && to.starts_with(['i', 'u']))
        };
        for from in all {
            for to in all {
                let (codes, _) = convert(from, to);
                if allowed(from, to) {
                    assert!(codes.is_empty(), "{from} as {to}: {codes:?}");
                } else {
                    assert_eq!(codes, ["P4007"], "{from} as {to}");
                }
            }
        }
    }

    #[test]
    fn rejected_conversions_explain_why() {
        let mut map = SourceMap::new();
        let text = "func f(x: int, b: bool, s: string) {\n    let c = x as char\n    let i = b as int\n    let t = s as int\n    let d = 'c' as f64\n}\nfunc main() {\n}";
        let file = map.add("t.pgr", text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
        let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
        let _ = pinguer_semantic::analyze(&tree, &mut diagnostics);
        let notes: Vec<usize> = diagnostics.iter().map(|d| d.notes.len()).collect();
        assert_eq!(notes, [1, 1, 1, 0]);
    }

    #[test]
    fn a_literal_operand_has_its_default_type() {
        let checked = check("func f() {\n    let r = 300 as u8\n}");
        // The conversion traps; the literal, an `i64`, is in range.
        assert_eq!(checked.codes, ["P4023"], "{:?}", checked.messages);
        assert_eq!(checked.types(), [Some(Type::U8), Some(Type::I64)]);
    }

    #[test]
    fn a_conversion_that_is_not_allowed_still_has_its_target_type() {
        let checked = check("func f(b: bool) {\n    let r = b as i32\n    let s: i32 = r + 1\n}");
        assert_eq!(checked.codes, ["P4007"]);
        assert_eq!(
            checked.messages,
            ["cannot convert `bool` to `i32` with `as`"]
        );
        assert_eq!(checked.labelled, ["b as i32"]);
        assert_eq!(checked.type_of_symbol("r"), Type::I32);
    }

    #[test]
    fn conversions_chain_from_the_left() {
        let checked = check("func f(v: u8) {\n    let r = v as i32 as i64\n}");
        assert!(checked.codes.is_empty());
        assert_eq!(checked.type_of_symbol("r"), Type::I64);
    }
}

mod calls {
    use super::*;
    use pinguer_semantic::Type;

    const FUNCTIONS: &str =
        "func f(a: u8, b: string) -> bool {\n    return true\n}\nfunc g() {\n}\nconst C = 1\n";

    fn body(text: &str) -> Checked {
        check(&format!("{FUNCTIONS}func main() {{\n{text}\n}}"))
    }

    #[test]
    fn a_call_has_the_return_type_and_checks_its_arguments() {
        let checked = body("    let r = f(200, \"s\")\n    let u = g()");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.type_of_symbol("r"), Type::Bool);
        assert_eq!(checked.type_of_symbol("u"), Type::Unit);
        // The literal argument takes the parameter type.
        assert!(
            checked.types().contains(&Some(Type::U8)),
            "{:?}",
            checked.types()
        );
    }

    #[test]
    fn arguments_must_have_the_parameter_types() {
        let checked = body("    let r = f(\"s\", 1)\n    let t = f(300, \"s\")");
        assert_eq!(checked.codes, ["P4001", "P4001", "P4002"]);
        assert_eq!(checked.labelled, ["\"s\"", "1", "300"]);
        assert_eq!(checked.messages[0], "expected `u8`, found `string`");
    }

    #[test]
    fn the_number_of_arguments_must_match() {
        for (text, message) in [
            ("    g(1)", "`g` takes 0 arguments, but 1 was given"),
            ("    f(1)", "`f` takes 2 arguments, but 1 was given"),
            (
                "    f(1, \"s\", 3)",
                "`f` takes 2 arguments, but 3 were given",
            ),
        ] {
            let checked = body(text);
            assert_eq!(checked.codes, ["P4009"], "{text}");
            assert_eq!(checked.messages, [message]);
            assert_eq!(checked.secondary[0], [text.trim()[..1].to_owned()]);
        }
    }

    #[test]
    fn only_functions_can_be_called() {
        for (text, message) in [
            ("    C()", "this is a constant, not a function"),
            (
                "    let x = 1\n    x()",
                "this is a variable, not a function",
            ),
            ("    1()", "only functions can be called"),
        ] {
            let checked = body(text);
            assert_eq!(checked.codes, ["P4008"], "{text}");
            assert_eq!(checked.messages, [message]);
        }
        let checked = check("import std.io\nfunc main() {\n    io()\n}");
        assert_eq!(checked.messages, ["this is a module, not a function"]);
    }

    #[test]
    fn calls_may_refer_to_later_and_recursive_functions() {
        let checked = check(
            "func a(n: int) -> int {\n    return b(n) + a(n)\n}\nfunc b(n: int) -> int {\n    return a(n)\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }

    #[test]
    fn arguments_of_reported_callees_are_still_checked() {
        let checked = body("    missing(undefined)");
        assert_eq!(checked.codes, ["P3004", "P3004"]);
    }

    #[test]
    fn calls_of_an_unknown_module_are_not_reported_again() {
        let checked = check("import std.net\nfunc main() {\n    net()\n    net(undefined)\n}");
        assert_eq!(checked.codes, ["P3002", "P3004"]);
    }
}

mod values {
    use super::*;
    use pinguer_semantic::Type;

    #[test]
    fn modules_are_not_values() {
        let checked = check("import std.io\nfunc f() {\n    let x = io\n}");
        assert_eq!(checked.codes, ["P3007"]);
        assert_eq!(checked.messages, ["`io` is a module, not a value"]);
        assert_eq!(checked.type_of_symbol("x"), Type::Error);
    }

    #[test]
    fn functions_are_not_values() {
        for (text, name) in [
            ("func g() {\n}\nfunc f() {\n    let x = g\n}", "g"),
            ("func f() {\n    let x = f + 1\n}", "f"),
            (
                "import std.io\nfunc f() {\n    let x = io.println\n}",
                "println",
            ),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P3008"], "{text:?}");
            assert_eq!(
                checked.messages,
                [format!("`{name}` is a function, not a value")]
            );
        }
    }

    #[test]
    fn an_unknown_module_is_not_reported_again() {
        let checked = check("import std.net\nfunc f() {\n    let x = net\n}");
        assert_eq!(checked.codes, ["P3002"]);
    }
}

mod printing {
    use super::*;
    use pinguer_semantic::Type;

    fn body(text: &str) -> Checked {
        check(&format!(
            "import std.io\nfunc g() {{\n}}\nfunc main() {{\n{text}\n}}"
        ))
    }

    #[test]
    fn every_type_but_unit_can_be_printed() {
        for arg in [
            "true",
            "1",
            "-5",
            "1.5",
            "'c'",
            "\"s\"",
            "1 as u8",
            "2.5 as f32",
        ] {
            for function in ["print", "println"] {
                let checked = body(&format!("    io.{function}({arg})"));
                assert!(
                    checked.codes.is_empty(),
                    "{function}({arg}): {:?}",
                    checked.messages
                );
            }
        }
        // A literal has its default type.
        let checked = body("    io.println(1)");
        assert!(checked.types().contains(&Some(Type::I64)));
    }

    #[test]
    fn unit_cannot_be_printed() {
        let checked = body("    io.println(g())");
        assert_eq!(checked.codes, ["P4010"]);
        assert_eq!(checked.messages, ["`()` cannot be printed by `io.println`"]);
        assert_eq!(checked.labelled, ["g()"]);
    }

    #[test]
    fn print_takes_one_argument() {
        for (text, count) in [
            ("    io.print()", "0 were"),
            ("    io.println(1, 2)", "2 were"),
        ] {
            let checked = body(text);
            assert_eq!(checked.codes, ["P4009"], "{text}");
            assert!(
                checked.messages[0].ends_with(&format!("but {count} given")),
                "{:?}",
                checked.messages
            );
        }
    }

    #[test]
    fn print_without_its_module_is_undefined_with_a_note() {
        let mut map = SourceMap::new();
        let text = "func main() {\n    println(1)\n}";
        let file = map.add("t.pgr", text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
        let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
        let _ = pinguer_semantic::analyze(&tree, &mut diagnostics);
        let reported = diagnostics.as_slice();
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].code.unwrap().to_string(), "P3004");
        assert!(
            reported[0].notes[0].contains("io.println"),
            "{:?}",
            reported[0].notes
        );
    }
}

mod statements {
    use super::*;

    #[test]
    fn calls_are_statements() {
        let checked = check(
            "import std.io\nfunc g() -> int {\n    return 1\n}\nfunc main() {\n    g()\n    (g())\n    io.println(1)\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }

    #[test]
    fn other_expressions_are_not_statements() {
        for text in ["x", "1", "\"s\"", "true", "(x)", "io.println"] {
            let checked = check(&format!(
                "import std.io\nfunc main() {{\n    let x = 1\n    {text}\n}}"
            ));
            let expected: &[&str] = if text == "io.println" {
                &["P3008"]
            } else {
                &["P4011"]
            };
            assert_eq!(checked.codes, expected, "{text}");
        }
    }

    #[test]
    fn reported_expressions_are_not_reported_again() {
        let checked = check("func main() {\n    missing\n}");
        assert_eq!(checked.codes, ["P3004"]);
    }

    #[test]
    fn assigned_values_have_the_variables_type() {
        let checked =
            check("func f(y: u16) {\n    var x: u8 = 1\n    x = 200\n    x = y\n    x = 300\n}");
        assert_eq!(checked.codes, ["P4001", "P4002"]);
        assert_eq!(checked.labelled, ["y", "300"]);
        assert_eq!(checked.secondary[0], ["x"]);
    }

    #[test]
    fn compound_assignments_apply_their_operator() {
        let ok = "func f(n: u8) {\n    var x: u8 = 1\n    x += 1\n    x -= n\n    x *= 2\n    x /= 2\n    x %= 2\n    x &= 1\n    x |= 1\n    x ^= 1\n    x <<= 1\n    x >>= 1\n    var y = 1.5\n    y += 2.0\n}";
        let checked = check(ok);
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let checked = check(
            "func f() {\n    var s = \"a\"\n    s += \"b\"\n    var b = true\n    b &= false\n    var y = 1.5\n    y <<= 1\n}",
        );
        assert_eq!(checked.codes, ["P4005"; 3]);
        assert_eq!(checked.labelled, ["+=", "&=", "<<="]);
        assert_eq!(
            checked.messages[0],
            "operator `+` cannot be applied to `string`"
        );
    }

    #[test]
    fn only_var_bindings_can_be_assigned() {
        let checked = check(
            "func g() {\n}\nconst C = 1\nfunc f(p: int) {\n    var v = 1\n    v = 2\n    let l = 1\n    l = 2\n    p = 2\n    C = 2\n    g = 2\n}",
        );
        assert_eq!(checked.codes, ["P4012"; 4]);
        assert_eq!(checked.labelled, ["l", "p", "C", "g"]);
        assert_eq!(checked.messages[0], "cannot assign to `l`");
        assert_eq!(checked.secondary[0], ["l"]);
    }

    #[test]
    fn a_shadowing_var_can_be_assigned() {
        let checked =
            check("func f() {\n    let x = 1\n    {\n        var x = 2\n        x = 3\n    }\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }

    #[test]
    fn returned_values_have_the_return_type() {
        let checked = check("func f() -> u8 {\n    return 200\n}\nfunc g() {\n    return\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let checked = check(
            "func f() -> u8 {\n    return 300\n}\nfunc g() -> bool {\n    return 1\n}\nfunc h() {\n    return 1\n}",
        );
        assert_eq!(checked.codes, ["P4002", "P4001", "P4001"]);
        assert_eq!(checked.secondary[1], ["bool"]);
        assert_eq!(checked.messages[2], "expected `()`, found `i64`");
    }

    #[test]
    fn a_function_with_a_return_type_returns_a_value() {
        let checked = check("func f() -> int {\n    return\n}");
        assert_eq!(checked.codes, ["P4013"]);
        assert_eq!(
            checked.messages,
            ["`return` without a value in a function that returns `i64`"]
        );
        assert_eq!(checked.secondary, [vec!["int".to_owned()]]);
    }

    #[test]
    fn break_and_continue_need_a_loop() {
        let checked = check(
            "func f(b: bool) {\n    while b {\n        if b {\n            break\n        }\n        {\n            continue\n        }\n        while b {\n            break\n        }\n        continue\n    }\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let checked = check(
            "func f(b: bool) {\n    break\n    if b {\n        continue\n    }\n    while b {\n    }\n    break\n}",
        );
        assert_eq!(checked.codes, ["P4014", "P4015", "P4014"]);
        assert_eq!(checked.messages[0], "`break` outside of a loop");
    }

    #[test]
    fn statements_after_misplaced_loop_control_are_still_analysed() {
        // A trap certain to execute, and a missing return, are reported as
        // they would be without the misplaced statement.
        let checked = check("func main() {\n    break\n    let x = 1 / 0\n}");
        assert_eq!(checked.codes, ["P4014", "P4021"]);
        let checked = check("func f() -> int {\n    continue\n}");
        assert_eq!(checked.codes, ["P4015", "P4016"]);
    }

    #[test]
    fn conditions_must_be_bool() {
        let checked = check(
            "func f(x: int, b: bool) {\n    if b {\n    } else if x < 1 {\n    }\n    while !b {\n    }\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let checked = check(
            "func f(x: int) {\n    if x {\n    } else if 1 {\n    }\n    while \"s\" {\n    }\n}",
        );
        assert_eq!(checked.codes, ["P4001"; 3]);
        assert_eq!(checked.labelled, ["x", "1", "\"s\""]);
        assert_eq!(checked.messages[0], "expected `bool`, found `i64`");
    }
}

mod returns {
    use super::*;

    fn codes(body: &str) -> Vec<String> {
        check(&format!("func f(b: bool) -> int {{\n{body}\n}}")).codes
    }

    #[test]
    fn every_path_of_a_function_with_a_return_type_returns() {
        for body in [
            "    return 1",
            "    if b {\n        return 1\n    } else {\n        return 2\n    }",
            "    if b {\n        return 1\n    } else if !b {\n        return 2\n    } else {\n        return 3\n    }",
            "    {\n        return 1\n    }",
            "    while b {\n    }\n    return 1",
            "    if b {\n        return 1\n    }\n    return 2",
        ] {
            assert!(codes(body).is_empty(), "{body}");
        }
    }

    #[test]
    fn a_path_that_reaches_the_end_is_reported_at_the_return_type() {
        for body in [
            "",
            "    let x = 1",
            "    if b {\n        return 1\n    }",
            "    if b {\n        return 1\n    } else if !b {\n        return 2\n    }",
            "    if b {\n        return 1\n    } else {\n    }",
            // A loop that can complete (see the module `loops`).
            "    while b {\n        return 1\n    }",
            "    while true {\n        if b {\n            break\n        }\n    }",
        ] {
            assert_eq!(codes(body), ["P4016"], "{body}");
        }
        let checked = check("func f() -> u8 {\n}");
        assert_eq!(checked.labelled, ["u8"]);
        assert_eq!(checked.secondary, [Vec::<String>::new()]);
        assert_eq!(
            checked.messages,
            ["`f` can reach its end without returning a value"]
        );
    }

    #[test]
    fn unit_functions_and_erroneous_return_types_need_no_return() {
        let checked = check("func f() {\n}\nfunc g() -> Missing {\n}");
        assert_eq!(checked.codes, ["P3003"]);
    }
}

mod literals {
    use super::*;

    /// Checks `let x: <ty> = <value>` and returns the codes.
    fn binding(ty: &str, value: &str) -> Vec<String> {
        check(&format!("func f() {{\n    let x: {ty} = {value}\n}}")).codes
    }

    #[test]
    fn integer_literals_fit_their_type_up_to_its_maximum() {
        for (ty, max) in [
            ("i8", "127"),
            ("i16", "32767"),
            ("i32", "2147483647"),
            ("i64", "9223372036854775807"),
            ("int", "9223372036854775807"),
            ("u8", "255"),
            ("u16", "65535"),
            ("u32", "4294967295"),
            ("u64", "18446744073709551615"),
        ] {
            assert!(binding(ty, max).is_empty(), "{ty} {max}");
            assert!(binding(ty, "0").is_empty(), "{ty} 0");
            let past: u128 = max.parse::<u128>().unwrap() + 1;
            assert_eq!(binding(ty, &past.to_string()), ["P4002"], "{ty} {past}");
        }
    }

    #[test]
    fn a_negative_literal_fits_down_to_the_minimum() {
        for (ty, min) in [
            ("i8", "128"),
            ("i16", "32768"),
            ("i32", "2147483648"),
            ("i64", "9223372036854775808"),
            ("int", "9223372036854775808"),
        ] {
            assert!(binding(ty, &format!("-{min}")).is_empty(), "{ty} -{min}");
            let past: u128 = min.parse::<u128>().unwrap() + 1;
            assert_eq!(binding(ty, &format!("-{past}")), ["P4002"], "{ty} -{past}");
        }
        let checked = check("func f() {\n    let x = -9223372036854775808\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }

    #[test]
    fn floating_point_literals_must_not_round_to_infinity() {
        for (ty, value) in [
            ("f64", "1.7976931348623157e308"),
            ("f32", "3.4028235e38"),
            ("f64", "4.9e-324"),
            ("f32", "1e-45"),
            ("f64", "1e-400"),
            ("f32", "0.0"),
        ] {
            assert!(binding(ty, value).is_empty(), "{ty} {value}");
        }
        for (ty, value) in [("f64", "1e309"), ("f32", "3.5e38"), ("f32", "1e39")] {
            assert_eq!(binding(ty, value), ["P4004"], "{ty} {value}");
        }
        // Without a context the literal is an `f64`.
        let checked = check(
            "func f() {
    let x = 1e39
    let y = 1e400
}",
        );
        assert_eq!(checked.codes, ["P4004"]);
        assert_eq!(
            checked.messages,
            ["floating-point literal out of range for `f64`"]
        );
    }

    #[test]
    fn every_base_is_checked_by_value() {
        assert!(binding("u8", "0xFF").is_empty());
        assert!(binding("u8", "0b1111_1111").is_empty());
        assert!(binding("u8", "0o377").is_empty());
        assert_eq!(binding("u8", "0x100"), ["P4002"]);
        assert!(binding("u32", "1_000_000").is_empty());
    }

    #[test]
    fn without_context_an_integer_literal_must_fit_int() {
        let checked = check("func f() {\n    let x = 9223372036854775808\n}");
        assert_eq!(checked.codes, ["P4002"]);
        assert_eq!(checked.messages, ["integer literal out of range for `i64`"]);
        let checked = check("func f() {\n    let x = 1234567890123456789012345678901234567890\n}");
        assert_eq!(checked.codes, ["P4002"]);
    }

    #[test]
    fn integer_and_floating_point_literals_do_not_convert() {
        let checked = check("func f() {\n    let a: f64 = 1\n    let b: i32 = 1.5\n}");
        assert_eq!(checked.codes, ["P4003", "P4003"]);
        assert_eq!(
            checked.messages,
            [
                "an integer literal cannot have type `f64`",
                "a floating-point literal cannot have type `i32`"
            ]
        );
        assert_eq!(checked.labelled, ["1", "1.5"]);
    }

    #[test]
    fn an_initializer_of_another_type_is_a_mismatch() {
        let checked = check(
            "func f() {\n    let a: string = 1\n    let b: bool = 'c'\n    let c: char = \"c\"\n}",
        );
        assert_eq!(checked.codes, ["P4001"; 3]);
        assert_eq!(checked.messages[0], "expected `string`, found `i64`");
        assert_eq!(checked.labelled, ["1", "'c'", "\"c\""]);
        assert_eq!(checked.secondary[0], ["string"]);
    }

    #[test]
    fn errors_are_not_reported_again_as_mismatches() {
        let checked = check("func f() {\n    let a: int = missing\n    let b: Point = 1\n}");
        assert_eq!(checked.codes, ["P3004", "P3003"]);
    }
}

mod names {
    use super::*;

    fn refs(names: &[(&str, usize)], checked: &Checked) -> Vec<(String, Option<usize>)> {
        names
            .iter()
            .map(|&(name, n)| (name.to_owned(), Some(checked.symbol(name, n))))
            .collect()
    }

    #[test]
    fn parameters_and_local_bindings_are_resolved() {
        let checked = check(
            "func f(a: int) {\n    let b = a\n    var c = b\n    g(c, a)\n}\nfunc g(x: int, y: int) {\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let expected = refs(
            &[("a", 0), ("b", 0), ("g", 0), ("c", 0), ("a", 0)],
            &checked,
        );
        assert_eq!(checked.references(), expected);
        let kinds: Vec<SymbolKind> = ["a", "b", "c"]
            .iter()
            .map(|name| checked.analysis.symbols()[checked.symbol(name, 0)].kind)
            .collect();
        assert_eq!(kinds, [SymbolKind::Param, SymbolKind::Let, SymbolKind::Var]);
    }

    #[test]
    fn top_level_names_are_visible_before_their_declaration() {
        let checked = check(
            "func f() {\n    g()\n    f()\n    let x = LIMIT\n}\nfunc g() {\n}\nconst LIMIT = 1",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let expected = refs(&[("g", 0), ("f", 0), ("LIMIT", 0)], &checked);
        assert_eq!(checked.references(), expected);
    }

    #[test]
    fn undefined_names_are_reported() {
        let checked =
            check("func f() {\n    let a = missing + other\n    nothing()\n    gone = 1\n}");
        assert_eq!(checked.codes, ["P3004"; 4]);
        assert_eq!(checked.labelled, ["missing", "other", "nothing", "gone"]);
        assert_eq!(checked.messages[0], "undefined name `missing`");
    }

    #[test]
    fn a_binding_is_not_visible_in_its_own_initializer() {
        let checked = check("func f() {\n    let x = x\n}");
        assert_eq!(checked.codes, ["P3004"]);
        // An outer declaration of the same name is what it refers to.
        let checked = check("const x = 1\nfunc f() {\n    let x = x\n    let y = x\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.references(), refs(&[("x", 0), ("x", 1)], &checked));
    }

    #[test]
    fn inner_blocks_may_shadow_and_their_bindings_end_with_them() {
        let text = "func f() {\n    let x = 1\n    {\n        let x = 2\n        let y = x\n    }\n    let z = x\n    if true {\n        let w = 1\n    }\n    while true {\n        let v = w\n    }\n}";
        let checked = check(text);
        assert_eq!(checked.codes, ["P3004"]);
        assert_eq!(checked.labelled, ["w"]);
        let refs = checked.references();
        assert_eq!(refs[0], ("x".to_owned(), Some(checked.symbol("x", 1))));
        assert_eq!(refs[1], ("x".to_owned(), Some(checked.symbol("x", 0))));
    }

    #[test]
    fn locals_hide_top_level_names() {
        let checked = check("func f() {\n    let f = 1\n    let g = f\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let local = checked.symbol("f", 1);
        assert_eq!(checked.references(), [("f".to_owned(), Some(local))]);
    }

    #[test]
    fn assignment_targets_are_resolved() {
        let checked = check("func f() {\n    var x = 1\n    x = 2\n}");
        let pinguer_ast::ItemKind::Func(func) = &checked.tree.items[0].kind else {
            unreachable!()
        };
        let assign = &func.body.stmts[1];
        assert_eq!(
            checked.analysis.symbol_of(assign.id).map(|id| id.index()),
            Some(checked.symbol("x", 0))
        );
    }
}

mod imports {
    use super::*;
    use pinguer_semantic::Module;

    #[test]
    fn std_io_is_available_under_its_last_component() {
        let checked = check("import std.io");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let io = &checked.analysis.symbols()[0];
        assert_eq!(&*io.name, "io");
        assert_eq!(io.kind, SymbolKind::Module(Some(Module::Io)));
    }

    #[test]
    fn other_modules_do_not_exist() {
        for (text, path) in [
            ("import std", "std"),
            ("import io", "io"),
            ("import std.fs", "std.fs"),
            ("import std.io.file", "std.io.file"),
            ("import core.io", "core.io"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P3002"], "{text}");
            assert_eq!(checked.messages, [format!("unknown module `{path}`")]);
            assert_eq!(checked.labelled, [path]);
            assert_eq!(checked.analysis.symbols()[0].kind, SymbolKind::Module(None));
        }
    }

    #[test]
    fn a_module_imported_twice_is_reported_once() {
        let checked = check("import std.io\nimport std.io");
        assert_eq!(checked.codes, ["P3001"]);
        assert_eq!(checked.messages, ["`std.io` is imported more than once"]);
        assert_eq!(checked.secondary, [vec!["io".to_owned()]]);
    }

    #[test]
    fn a_module_name_may_not_also_name_a_declaration() {
        for text in [
            "import std.io\nfunc io() {\n}",
            "const io = 1\nimport std.io",
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P3001"], "{text}");
            assert_eq!(checked.messages, ["`io` is declared more than once"]);
        }
    }

    #[test]
    fn an_unknown_module_is_not_also_reported_as_a_name_conflict() {
        let checked = check("import std.io\nimport net.io");
        assert_eq!(checked.codes, ["P3002"]);
    }
}

mod signatures {
    use super::*;
    use pinguer_semantic::Type;

    #[test]
    fn parameter_and_return_types_are_resolved() {
        let checked = check("func f(a: int, b: u8, c: ()) -> f32 {\n}\nfunc g() {\n}");
        let f = &checked.analysis.symbols()[0];
        assert_eq!(&*f.params, [Type::I64, Type::U8, Type::Unit]);
        assert_eq!(f.ty, Type::F32);
        let g = &checked.analysis.symbols()[1];
        assert!(g.params.is_empty());
        assert_eq!(g.ty, Type::Unit, "no return type means `()`");
    }

    #[test]
    fn written_types_are_recorded_per_node() {
        let checked = check("func f(a: string) -> bool {\n    return true\n}");
        let pinguer_ast::ItemKind::Func(func) = &checked.tree.items[0].kind else {
            unreachable!()
        };
        let ret = func.ret.as_ref().unwrap();
        assert_eq!(checked.analysis.type_of(ret.id), Some(Type::Bool));
        assert_eq!(
            checked.analysis.type_of(func.params[0].ty.id),
            Some(Type::String)
        );
    }

    #[test]
    fn unknown_types_are_reported_and_become_the_error_type() {
        let checked = check("func f(a: Point) -> int32 {\n}");
        assert_eq!(checked.codes, ["P3003", "P3003"]);
        assert_eq!(checked.labelled, ["Point", "int32"]);
        assert_eq!(checked.messages[0], "unknown type `Point`");
        let f = &checked.analysis.symbols()[0];
        assert_eq!(&*f.params, [Type::Error]);
        assert_eq!(f.ty, Type::Error);
    }

    #[test]
    fn names_of_pending_and_planned_types_get_a_note() {
        let mut map = SourceMap::new();
        let text = "func f(b: byte, c: i128) {\n}\nfunc main() {\n}";
        let file = map.add("t.pgr", text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
        let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
        let _ = pinguer_semantic::analyze(&tree, &mut diagnostics);
        let notes: Vec<&str> = diagnostics.iter().map(|d| &*d.notes[0]).collect();
        assert_eq!(
            notes,
            [
                "this type is planned for a later version",
                "this type is planned for a later version"
            ]
        );
    }

    #[test]
    fn type_and_value_names_are_separate() {
        // A function named `int` does not hide the type.
        let checked = check("func int(a: int) -> int {\n    return a\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.analysis.symbols()[0].ty, Type::I64);
    }
}

mod members {
    use super::*;
    use pinguer_semantic::Builtin;

    /// The symbol kind that each member access in `text` resolved to.
    fn members(checked: &Checked) -> Vec<Option<SymbolKind>> {
        expressions(&checked.tree)
            .into_iter()
            .filter(|e| matches!(e.kind, pinguer_ast::ExprKind::Member { .. }))
            .map(|e| {
                checked
                    .analysis
                    .symbol_of(e.id)
                    .map(|id| checked.analysis.symbol(id).kind)
            })
            .collect()
    }

    #[test]
    fn print_and_println_are_members_of_std_io() {
        let checked = check(
            "import std.io\nfunc f() {\n    io.print(1)\n    io.println(2)\n    io.println(3)\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(
            members(&checked),
            [
                Some(SymbolKind::Builtin(Builtin::Print)),
                Some(SymbolKind::Builtin(Builtin::Println)),
                Some(SymbolKind::Builtin(Builtin::Println))
            ]
        );
        // One symbol per function, without a declaring node.
        let builtins: Vec<_> = checked
            .analysis
            .symbols()
            .iter()
            .filter(|s| matches!(s.kind, SymbolKind::Builtin(_)))
            .collect();
        assert_eq!(builtins.len(), 2);
        assert!(builtins.iter().all(|s| s.node.is_none()));
    }

    #[test]
    fn other_members_of_std_io_do_not_exist() {
        let checked = check("import std.io\nfunc f() {\n    io.write(1)\n}");
        assert_eq!(checked.codes, ["P3005"]);
        assert_eq!(checked.labelled, ["write"]);
        assert_eq!(checked.messages, ["module `std.io` has no member `write`"]);
    }

    #[test]
    fn member_access_needs_a_module() {
        for (text, base) in [
            ("func f(a: int) {\n    a.b()\n}", "a"),
            ("func f() {\n    f.g()\n}", "f"),
            ("const C = 1\nfunc f() {\n    C.x()\n}", "C"),
            ("func f() {\n    (1).x()\n}", "(1)"),
            (
                "import std.io\nfunc f() {\n    io.println.x()\n}",
                "io.println",
            ),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P3006"], "{text:?}");
            assert_eq!(checked.labelled, [base], "{text:?}");
        }
    }

    #[test]
    fn members_of_reported_names_are_not_reported_again() {
        for (text, code) in [
            ("func f() {\n    missing.x()\n}", "P3004"),
            ("import std.fs\nfunc f() {\n    fs.read()\n}", "P3002"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, [code], "{text:?}");
        }
    }
}

mod duplicates {
    use super::*;

    #[test]
    fn a_top_level_name_declared_twice_is_reported_at_the_second() {
        for text in [
            "func f() {\n}\nfunc f() {\n}",
            "const X = 1\nconst X = 2",
            "func g() {\n}\nconst g = 1",
            "const h = 1\nfunc h() {\n}",
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P3001"], "{text:?}");
            assert_eq!(checked.secondary, [vec![checked.labelled[0].clone()]]);
            let second = text.rfind(&*checked.labelled[0]).unwrap();
            let duplicate = checked.analysis.symbols()[1].span.start as usize;
            assert_eq!(duplicate, second, "{text:?}");
        }
    }

    #[test]
    fn each_duplicate_is_reported_and_still_becomes_a_symbol() {
        let checked = check("const X = 1\nconst X = 2\nconst X = 3");
        assert_eq!(checked.codes, ["P3001", "P3001"]);
        let x = checked
            .analysis
            .symbols()
            .iter()
            .filter(|s| &*s.name == "X");
        assert_eq!(x.count(), 3);
    }

    #[test]
    fn a_local_name_declared_twice_in_one_scope_is_reported() {
        for (text, duplicate) in [
            ("func f(a: int, a: int) {\n}", "a"),
            // Parameters and the body's top level are one scope.
            ("func f(a: int) {\n    let a = 1\n}", "a"),
            ("func f() {\n    let b = 1\n    var b = 2\n}", "b"),
            (
                "func f() {\n    {\n        const c = 1\n        let c = 2\n    }\n}",
                "c",
            ),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P3001"], "{text:?}");
            assert_eq!(checked.labelled, [duplicate], "{text:?}");
            assert_eq!(checked.secondary, [vec![duplicate.to_owned()]]);
        }
    }

    #[test]
    fn declarations_in_different_scopes_are_not_duplicates() {
        let checked = check(
            "const a = 1\nfunc f(b: int) {\n    let a = 2\n    {\n        let b = 3\n    }\n    if true {\n        let b = 4\n    } else {\n        let b = 5\n    }\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }

    #[test]
    fn the_message_names_the_duplicate() {
        let checked = check("func main() {\n}\nfunc main() {\n}");
        assert_eq!(checked.messages, ["`main` is declared more than once"]);
    }
}

mod collection {
    use super::*;

    #[test]
    fn top_level_functions_and_constants_become_symbols_in_order() {
        let checked = check("const A = 1\nfunc f() {\n}\nconst B = 2");
        let symbols: Vec<(&str, SymbolKind)> = checked
            .analysis
            .symbols()
            .iter()
            .map(|symbol| (&*symbol.name, symbol.kind))
            .collect();
        assert_eq!(
            symbols,
            [
                ("A", SymbolKind::Const),
                ("f", SymbolKind::Function),
                ("B", SymbolKind::Const),
                ("main", SymbolKind::Function)
            ]
        );
    }

    #[test]
    fn each_declaring_item_records_its_symbol() {
        let checked = check("func f() {\n}\nconst X = 1");
        for item in &checked.tree.items {
            let id = checked.analysis.symbol_of(item.id).unwrap();
            let symbol = checked.analysis.symbol(id);
            assert_eq!(symbol.node, Some(item.id));
        }
        let x = &checked.analysis.symbols()[1];
        assert_eq!(&*x.name, "X");
        assert_eq!(x.span.range(), 19..20);
    }
}

mod entry {
    use super::*;

    #[test]
    fn a_program_needs_a_main_function() {
        for text in [
            "",
            "func f() {
}
",
            "// main
const X = 1",
        ] {
            let checked = check_program(text);
            assert_eq!(checked.codes, ["P3009"], "{text:?}");
            assert_eq!(checked.messages, ["no `main` function"]);
            // Reported at the end of the file.
            assert_eq!(checked.labelled, [""]);
            assert_eq!(checked.analysis.entry(), None);
        }
    }

    #[test]
    fn main_must_be_a_function() {
        let checked = check_program("const main = 1");
        assert_eq!(checked.codes, ["P3009"]);
        assert_eq!(checked.messages, ["`main` must be a function"]);
        assert_eq!(checked.labelled, ["main"]);
        assert_eq!(checked.analysis.entry(), None);
    }

    #[test]
    fn an_unknown_module_named_main_is_not_reported_again() {
        let checked = check_program("import std.main");
        assert_eq!(checked.codes, ["P3002"]);
    }

    #[test]
    fn main_cannot_have_parameters() {
        let checked = check_program(
            "func main(a: int, b: bool) {
}",
        );
        assert_eq!(checked.codes, ["P4017"]);
        assert_eq!(checked.messages, ["`main` cannot have parameters"]);
        assert_eq!(checked.labelled, ["a: int, b: bool"]);
        assert_eq!(checked.analysis.entry(), None);
    }

    #[test]
    fn main_cannot_return_a_value() {
        let checked = check_program(
            "func main() -> int {
    return 0
}",
        );
        assert_eq!(checked.codes, ["P4017"]);
        assert_eq!(checked.messages, ["`main` cannot return a value"]);
        assert_eq!(checked.labelled, ["int"]);
        assert_eq!(checked.analysis.entry(), None);
    }

    #[test]
    fn each_problem_of_the_signature_is_reported() {
        let checked = check_program(
            "func main(x: u8) -> bool {
    return true
}",
        );
        assert_eq!(checked.codes, ["P4017", "P4017"]);
        assert_eq!(checked.labelled, ["x: u8", "bool"]);
    }

    #[test]
    fn main_may_write_the_unit_return_type() {
        let checked = check_program(
            "func main() -> () {
}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert!(checked.analysis.entry().is_some());
    }

    #[test]
    fn an_unknown_return_type_is_not_reported_again() {
        let checked = check_program(
            "func main() -> Unknown {
}",
        );
        assert_eq!(checked.codes, ["P3003"]);
        assert_eq!(checked.analysis.entry(), None);
    }

    #[test]
    fn the_entry_point_is_the_function_main() {
        let checked = check_program(
            "func f() {
}
func main() {
}
const X = 1",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let main = checked.analysis.entry().unwrap();
        assert_eq!(main.index(), checked.symbol("main", 0));
        assert_eq!(checked.analysis.symbol(main).kind, SymbolKind::Function);
    }

    #[test]
    fn the_first_of_duplicate_mains_is_the_entry_point() {
        let checked = check_program(
            "func main() {
}
func main(a: int) {
}",
        );
        assert_eq!(checked.codes, ["P3001"]);
        let main = checked.analysis.entry().unwrap();
        assert_eq!(main.index(), checked.symbol("main", 0));
    }
}

mod constants {
    use super::*;
    use pinguer_semantic::Type;

    #[test]
    fn constants_have_their_annotated_or_inferred_types() {
        let checked = check(
            "const A = 1\nconst B: u8 = 2\nconst C = 1.5\nconst D = true\nconst E = 'x'\nconst F = \"s\"\nconst G: f32 = 2.5",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let types: Vec<Type> = ["A", "B", "C", "D", "E", "F", "G"]
            .iter()
            .map(|name| checked.type_of_symbol(name))
            .collect();
        assert_eq!(
            types,
            [
                Type::I64,
                Type::U8,
                Type::F64,
                Type::Bool,
                Type::Char,
                Type::String,
                Type::F32
            ]
        );
    }

    #[test]
    fn a_constant_may_refer_to_a_later_one() {
        let checked = check("const A = B + 1\nconst B: u8 = 2");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.type_of_symbol("A"), Type::U8);
    }

    #[test]
    fn the_example_of_the_specification_is_valid() {
        let checked =
            check("const KIB = 1024\nconst MIB = KIB * 1024\nconst LIMIT: u32 = 10 * MIB as u32");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.type_of_symbol("MIB"), Type::I64);
        assert_eq!(checked.type_of_symbol("LIMIT"), Type::U32);
    }

    #[test]
    fn an_annotation_checks_the_initializer() {
        for (text, code) in [
            ("const A: bool = 1", "P4001"),
            ("const A: u8 = 300", "P4002"),
            ("const A: Unknown = 1", "P3003"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, [code], "{text:?}");
        }
    }

    #[test]
    fn functions_see_the_types_of_constants_declared_anywhere() {
        let checked = check("func f() -> u16 {\n    return N\n}\nconst N: u16 = 3");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let checked = check("func f() -> bool {\n    return N\n}\nconst N = 1");
        assert_eq!(checked.codes, ["P4001"]);
        assert_eq!(checked.messages, ["expected `bool`, found `i64`"]);
    }

    #[test]
    fn a_constant_defined_in_terms_of_itself_is_reported() {
        let checked = check("const A = A + 1");
        assert_eq!(checked.codes, ["P4018"]);
        assert_eq!(
            checked.messages,
            ["constant `A` is defined in terms of itself"]
        );
        // At the declaration, and at the reference.
        assert_eq!(checked.labelled, ["A"]);
        assert_eq!(checked.secondary, [vec!["A".to_owned()]]);
        assert_eq!(checked.type_of_symbol("A"), Type::Error);
    }

    #[test]
    fn a_cycle_is_reported_once_at_its_first_constant() {
        let checked = check("const B = C\nconst A = 1\nconst C = D * 2\nconst D: int = B");
        assert_eq!(checked.codes, ["P4018"]);
        assert_eq!(
            checked.messages,
            ["constant `B` is defined in terms of itself"]
        );
        assert_eq!(checked.secondary, [vec!["C".to_owned()]]);
        for name in ["B", "C", "D"] {
            assert_eq!(checked.type_of_symbol(name), Type::Error, "{name}");
        }
        assert_eq!(checked.type_of_symbol("A"), Type::I64);
    }

    #[test]
    fn uses_of_a_cycle_are_not_reported_again() {
        let checked = check(
            "const A = B\nconst B = A\nconst C = A + 1\nfunc main() {\n    let x: bool = C\n}",
        );
        assert_eq!(checked.codes, ["P4018"]);
    }

    #[test]
    fn errors_in_the_initializers_of_a_cycle_are_still_reported() {
        let checked = check("const A = B * (1 + true)\nconst B = A");
        assert_eq!(checked.codes, ["P4018", "P4005"]);
    }

    #[test]
    fn a_long_chain_of_constants_needs_no_recursion() {
        const COUNT: usize = 50_000;
        let mut text = String::new();
        for i in 0..COUNT {
            text.push_str(&format!("const C{i} = C{} + 1\n", i + 1));
        }
        text.push_str(&format!("const C{COUNT}: u32 = 0\n"));
        let checked = check(&text);
        assert!(checked.codes.is_empty(), "{:?}", &checked.messages[..1]);
        assert_eq!(checked.type_of_symbol("C0"), Type::U32);

        // The same chain closed into one cycle is reported once.
        let mut text = String::new();
        for i in 0..COUNT {
            text.push_str(&format!("const C{i} = C{}\n", (i + 1) % COUNT));
        }
        let checked = check(&text);
        assert_eq!(checked.codes, ["P4018"]);
    }
}

mod constant_expressions {
    use super::*;

    #[test]
    fn calls_are_not_constant() {
        for (text, call) in [
            ("func f() -> int {\n    return 1\n}\nconst A = f()", "f()"),
            (
                "func f() -> int {\n    return 1\n}\nconst A = 1 + f() * 2",
                "f()",
            ),
            ("import std.io\nconst A = io.println(1)", "io.println(1)"),
            // Only the outermost call is reported.
            (
                "func f(a: int) -> int {\n    return a\n}\nconst A = f(f(1))",
                "f(f(1))",
            ),
            (
                "func f() -> int {\n    return 1\n}\nfunc main() {\n    const c = -f()\n}",
                "f()",
            ),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P4019"], "{text:?}");
            assert_eq!(checked.labelled, [call], "{text:?}");
        }
    }

    #[test]
    fn bindings_that_are_not_constants_are_not_constant() {
        for (text, name) in [
            ("func main() {\n    let x = 1\n    const c = x + 1\n}", "x"),
            ("func main() {\n    var v = 1\n    const c = (v)\n}", "v"),
            ("func f(p: int) {\n    const c = p as u8\n}", "p"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P4019"], "{text:?}");
            assert_eq!(checked.messages, [format!("`{name}` is not a constant")]);
            assert_eq!(checked.labelled, [name]);
            assert_eq!(checked.secondary, [vec![name.to_owned()]]);
        }
    }

    #[test]
    fn constants_literals_and_operators_are_constant() {
        let checked = check(
            "const A = 1\nfunc main() {\n    const b = A * 2\n    const c = -(b + A) as f64 > 1.5 && !false\n    let d = b\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }

    #[test]
    fn names_that_are_not_values_are_reported_once() {
        for (text, code) in [
            ("import std.io\nconst A = io.println", "P3008"),
            ("import std.io\nconst A = io", "P3007"),
            ("func f() {\n}\nconst A = f", "P3008"),
            ("const A = missing", "P3004"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, [code], "{text:?}");
        }
    }

    #[test]
    fn only_constant_initializers_must_be_constant() {
        let checked = check(
            "func f() -> int {\n    return 1\n}\nfunc main() {\n    let x = f()\n    var y = x\n    let z = y\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }
}

mod evaluation {
    use super::*;
    use pinguer_semantic::Value;

    impl Checked {
        /// The value of the first symbol named `name`.
        fn value(&self, name: &str) -> Option<Value> {
            self.analysis.symbols()[self.symbol(name, 0)].value.clone()
        }
    }

    #[test]
    fn integer_constants_are_evaluated() {
        let checked = check(
            "const A = 1 + 2 * 3\nconst B: u8 = 255\nconst C = -7 / 2\nconst D = -7 % 2\nconst E = 7 % -2\nconst F: i8 = -128\nconst G = A * A - 1\nconst H = -(A - 10)",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        for (name, value) in [
            ("A", 7),
            ("B", 255),
            ("C", -3),
            ("D", -1),
            ("E", 1),
            ("F", -128),
            ("G", 48),
            ("H", 3),
        ] {
            assert_eq!(checked.value(name), Some(Value::Int(value)), "{name}");
        }
    }

    #[test]
    fn other_literals_are_values() {
        let checked = check("const A = true\nconst B = 'p'\nconst C = \"pinguer\"");
        assert_eq!(checked.value("A"), Some(Value::Bool(true)));
        assert_eq!(checked.value("B"), Some(Value::Char('p')));
        assert_eq!(checked.value("C"), Some(Value::String("pinguer".into())));
    }

    #[test]
    fn string_constant_aliases_share_storage() {
        let text = "a\0é🐧".repeat(1024);
        let escaped = text.replace('\0', "\\0");
        let mut program =
            format!("const S = \"{escaped}\"\nconst FORWARD = ALIAS\nconst ALIAS = S as string\n");
        for index in 0..256 {
            program.push_str(&format!("const A{index} = S\n"));
        }
        program.push_str("func main() {\n    const LOCAL = FORWARD\n}\n");
        let checked = check(&program);
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        let Some(Value::String(original)) = checked.value("S") else {
            panic!("a string constant");
        };
        assert_eq!(&*original, text);
        for symbol in checked.analysis.symbols() {
            if let Some(Value::String(alias)) = &symbol.value {
                assert_eq!(&**alias, text, "{}", symbol.name);
                assert_eq!(alias.as_ptr(), original.as_ptr(), "{}", symbol.name);
            }
        }
    }

    #[test]
    fn string_constant_equality_compares_utf8_bytes() {
        let checked = check(
            "const S = \"a\\0é🐧\"\nconst ALIAS = S\nconst EQUAL = ALIAS == \"a\\0é🐧\"\nconst DIFFERENT = ALIAS != \"a\\0é\"\nconst EMPTY = \"\" == \"\"\nconst NORMALIZED = \"é\" == \"e\\u{301}\"",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        for (name, expected) in [
            ("EQUAL", true),
            ("DIFFERENT", true),
            ("EMPTY", true),
            ("NORMALIZED", false),
        ] {
            assert_eq!(checked.value(name), Some(Value::Bool(expected)), "{name}");
        }
    }

    #[test]
    fn values_flow_between_constants_in_any_order() {
        let checked = check("const A = B + 1\nconst B = C * 2\nconst C: u16 = 20");
        assert_eq!(checked.value("A"), Some(Value::Int(41)));
        let checked = check("const KIB = 1024\nconst MIB = KIB * 1024");
        assert_eq!(checked.value("MIB"), Some(Value::Int(1_048_576)));
    }

    #[test]
    fn local_constants_are_evaluated() {
        let checked = check("const A = 6\nfunc main() {\n    const c = A * 7\n    let d = c\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        assert_eq!(checked.value("c"), Some(Value::Int(42)));
        // Only constants have values.
        assert_eq!(checked.value("d"), None);
    }

    #[test]
    fn overflow_is_reported_at_the_operator() {
        for (text, operator) in [
            ("const A: i8 = 127 + 1", "+"),
            ("const A: u8 = 0 - 1", "-"),
            ("const A = 9223372036854775807 + 1", "+"),
            ("const A = -9223372036854775807 - 2", "-"),
            ("const A: i32 = 65536 * 65536", "*"),
            // Beyond the range of `i128` as well.
            (
                "const A: u64 = 18446744073709551615 * 18446744073709551615",
                "*",
            ),
            ("const A: i8 = -128 / -1", "/"),
            ("const A: i8 = -128 % -1", "%"),
            ("const M: i8 = -128\nconst A = -M", "-"),
            ("func main() {\n    const c: u8 = 200 + 100\n}", "+"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P4020"], "{text:?}");
            assert_eq!(checked.labelled, [operator], "{text:?}");
            if text.contains("const A") {
                assert_eq!(checked.value("A"), None, "{text:?}");
            }
        }
    }

    #[test]
    fn overflow_messages_show_the_operation() {
        let checked = check("const A: i8 = 100 + 28");
        assert_eq!(checked.messages, ["integer overflow in `100 + 28`"]);
        let checked = check("const M: i8 = -128\nconst A = -M");
        assert_eq!(
            checked.messages,
            ["integer overflow in the negation of `-128`"]
        );
    }

    #[test]
    fn division_by_zero_is_reported_at_the_operator() {
        for (text, operator, message) in [
            ("const A = 1 / 0", "/", "division by zero"),
            ("const A = 1 % (2 - 2)", "%", "remainder by zero"),
            ("const Z: u8 = 0\nconst A = 5 / Z", "/", "division by zero"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P4021"], "{text:?}");
            assert_eq!(checked.labelled, [operator], "{text:?}");
            assert_eq!(checked.messages, [message], "{text:?}");
        }
    }

    #[test]
    fn evaluation_stops_at_the_first_trap() {
        let checked = check("const A = 1 / 0 + 1 / 0");
        assert_eq!(checked.codes, ["P4021"]);
        // A constant that traps has no value, and its uses are not reported.
        let checked = check("const A: i8 = 100 + 100\nconst B = A + 1\nconst C = B * 100");
        assert_eq!(checked.codes, ["P4020"]);
        assert_eq!(checked.value("B"), None);
        assert_eq!(checked.value("C"), None);
    }

    #[test]
    fn erroneous_initializers_have_no_value() {
        for text in [
            "const A: bool = 1",
            "func f() -> int {\n    return 1\n}\nconst A = 1 + f()",
            "const A = missing + 1",
            "const A = A + 1",
            "const X: i32 = 1\nconst Y: i64 = 2\nconst A = X + Y",
            // Comparisons that do not apply, which are still `bool`.
            "const A = \"a\" < \"b\"",
            "const A = true < false",
        ] {
            let checked = check(text);
            assert!(!checked.codes.is_empty(), "{text:?}");
            assert_eq!(checked.value("A"), None, "{text:?}");
        }
    }
}

mod bitwise_evaluation {
    use super::*;
    use pinguer_semantic::Value;

    fn value(text: &str) -> Value {
        let checked = check(text);
        assert!(checked.codes.is_empty(), "{text:?}: {:?}", checked.messages);
        let a = checked.symbol("A", 0);
        checked.analysis.symbols()[a].value.clone().unwrap()
    }

    #[test]
    fn bitwise_operators_are_evaluated() {
        for (text, expected) in [
            ("const A = 12 & 10", 8),
            ("const A = 12 | 10", 14),
            ("const A = 12 ^ 10", 6),
            ("const A: i8 = -1 & 0x0F", 15),
            ("const A: i8 = -128 | 1", -127),
            ("const A = ~0", -1),
            ("const A: u8 = ~0", 255),
            ("const A: u16 = ~0x00FF", 0xFF00),
            ("const A: i32 = ~5", -6),
        ] {
            assert_eq!(value(text), Value::Int(expected), "{text:?}");
        }
    }

    #[test]
    fn shifts_are_evaluated() {
        for (text, expected) in [
            ("const A = 1 << 10", 1024),
            // Bits shifted out of the type are lost.
            ("const A: u8 = 0xFF << 4", 0xF0),
            ("const A: i8 = 1 << 7", -128),
            ("const A: i8 = 64 << 1", -128),
            ("const A: u64 = 1 << 63", 1 << 63),
            ("const A: i64 = 3 << 62", -(1 << 62)),
            // `>>` is arithmetic for signed types, logical for unsigned ones.
            ("const A: i8 = -128 >> 7", -1),
            ("const A: i16 = -7 >> 1", -4),
            ("const A: u8 = 0x80 >> 7", 1),
            ("const A = 1024 >> 0", 1024),
        ] {
            assert_eq!(value(text), Value::Int(expected), "{text:?}");
        }
    }

    #[test]
    fn a_shift_amount_out_of_range_is_reported_at_the_operator() {
        for (text, operator) in [
            ("const A: u8 = 1 << 8", "<<"),
            ("const A: i8 = 1 >> 8", ">>"),
            ("const A = 1 << 64", "<<"),
            ("const A = 1 >> -1", ">>"),
            ("const A: u32 = 1 << 32", "<<"),
            ("const N: i16 = 16\nconst A: i16 = 1 << N", "<<"),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P4022"], "{text:?}");
            assert_eq!(checked.labelled, [operator], "{text:?}");
        }
        let checked = check("const A: u8 = 1 << 8");
        assert_eq!(
            checked.messages,
            ["shift amount 8 is out of range for `u8`"]
        );
    }
}

mod float_evaluation {
    use super::*;
    use pinguer_semantic::Value;

    fn values(text: &str) -> Vec<Option<Value>> {
        let checked = check(text);
        assert!(checked.codes.is_empty(), "{text:?}: {:?}", checked.messages);
        checked
            .analysis
            .symbols()
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::Const)
            .map(|symbol| symbol.value.clone())
            .collect()
    }

    #[test]
    fn floating_point_constants_are_evaluated() {
        let values = values(
            "const A = 1.5 + 2.25\nconst B = 0.1 + 0.2\nconst C: f32 = 0.1 + 0.2\nconst D = -2.5 * 4.0\nconst E = 7.5 % 2.0\nconst F = -7.5 % 2.0\nconst G = 1.0 / 4.0 - 0.25",
        );
        assert_eq!(
            values,
            [
                Some(Value::F64(3.75)),
                Some(Value::F64(0.1 + 0.2)),
                Some(Value::F32(0.1f32 + 0.2f32)),
                Some(Value::F64(-10.0)),
                Some(Value::F64(1.5)),
                // The remainder has the sign of the dividend.
                Some(Value::F64(-1.5)),
                Some(Value::F64(0.0)),
            ]
        );
    }

    #[test]
    fn floating_point_arithmetic_never_traps() {
        let values = values(
            "const A = 1.0 / 0.0\nconst B = -1.0 / 0.0\nconst C = 0.0 / 0.0\nconst D = 1e308 * 10.0\nconst E = -0.0\nconst F: f32 = 1.0 % 0.0",
        );
        assert_eq!(values[0], Some(Value::F64(f64::INFINITY)));
        assert_eq!(values[1], Some(Value::F64(f64::NEG_INFINITY)));
        assert!(matches!(values[2], Some(Value::F64(nan)) if nan.is_nan()));
        assert_eq!(values[3], Some(Value::F64(f64::INFINITY)));
        assert!(
            matches!(values[4], Some(Value::F64(zero)) if zero == 0.0 && zero.is_sign_negative())
        );
        assert!(matches!(values[5], Some(Value::F32(nan)) if nan.is_nan()));
    }

    #[test]
    fn f32_operations_round_to_f32() {
        // 2^24 + 1 is not an `f32`.
        let values = values(
            "const A: f32 = 16777217.0\nconst B: f32 = 16777216.0 + 1.0\nconst C = 16777216.0 + 1.0",
        );
        assert_eq!(
            values,
            [
                Some(Value::F32(16_777_216.0)),
                Some(Value::F32(16_777_216.0)),
                Some(Value::F64(16_777_217.0)),
            ]
        );
    }

    #[test]
    fn f32_literals_are_rounded_once() {
        // Just above the midpoint between 1 and the next `f32`: rounded
        // directly it is that next `f32`, but rounded first to the `f64`
        // midpoint and then to `f32`, ties to even, it would be 1.
        let digits = "1.00000005960464477539062501";
        let once: f32 = digits.parse().unwrap();
        let twice = digits.parse::<f64>().unwrap() as f32;
        assert_ne!(once, twice);
        let values = values(&format!("const A: f32 = {digits}"));
        assert_eq!(values, [Some(Value::F32(once))]);
    }
}

mod comparison_evaluation {
    use super::*;
    use pinguer_semantic::{Type, Value};

    fn values(text: &str) -> Vec<Option<Value>> {
        let checked = check(text);
        assert!(checked.codes.is_empty(), "{text:?}: {:?}", checked.messages);
        checked
            .analysis
            .symbols()
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::Const && symbol.ty == Type::Bool)
            .map(|symbol| symbol.value.clone())
            .collect()
    }

    fn bools(text: &str) -> Vec<bool> {
        values(text)
            .into_iter()
            .map(|value| match value {
                Some(Value::Bool(b)) => b,
                other => panic!("{text:?}: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn comparisons_of_every_type_are_evaluated() {
        assert_eq!(
            bools(
                "const A = 1 < 2\nconst B = 2.5 >= 2.5\nconst C = 'a' < 'b'\nconst D = \"pin\" == \"pin\"\nconst E = \"a\" != \"b\"\nconst F = true == false\nconst N: u8 = 200\nconst G = N > 100\nconst H: i8 = -1\nconst I = H <= -2\nconst J: f32 = 0.5\nconst K = J != 0.5"
            ),
            [true, true, true, true, true, false, true, false, false]
        );
    }

    #[test]
    fn floating_point_comparisons_follow_ieee_754() {
        assert_eq!(
            bools(
                "const NAN = 0.0 / 0.0\nconst A = NAN == NAN\nconst B = NAN != NAN\nconst C = NAN < 1.0\nconst D = NAN >= 1.0\nconst E = -0.0 == 0.0\nconst F = 1.0 / 0.0 > 1e308"
            ),
            [false, true, false, false, true, true]
        );
    }

    #[test]
    fn characters_compare_by_scalar_value() {
        assert_eq!(
            bools(
                "const A = 'Z' < 'a'\nconst B = '\\u{e9}' > 'z'\nconst C = '\\u{1F427}' > '\\u{FFFF}'"
            ),
            [true, true, true]
        );
    }

    #[test]
    fn logical_operators_are_evaluated() {
        assert_eq!(
            bools(
                "const A = true && !false\nconst B = false || false\nconst C = !true || 1 < 2\nconst D = false || true && false\nconst E = !(1 == 1)"
            ),
            [true, false, true, false, false]
        );
    }

    #[test]
    fn the_right_operand_is_evaluated_only_when_needed() {
        let checked = check(
            "const T = true\nconst A = false && 1 / 0 == 0\nconst B = T || 1 << 99 == 0\nconst C = false && T && 1 / 0 == 0",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        for (name, value) in [("A", false), ("B", true), ("C", false)] {
            let symbol = &checked.analysis.symbols()[checked.symbol(name, 0)];
            assert_eq!(symbol.value, Some(Value::Bool(value)), "{name}");
        }
        for text in [
            "const A = true && 1 / 0 == 0",
            "const A = false || 1 / 0 == 0",
        ] {
            assert_eq!(check(text).codes, ["P4021"], "{text:?}");
        }
    }
}

mod conversion_evaluation {
    use super::*;
    use pinguer_semantic::Value;

    fn value(text: &str) -> Value {
        let checked = check(text);
        assert!(checked.codes.is_empty(), "{text:?}: {:?}", checked.messages);
        let a = checked.symbol("A", 0);
        checked.analysis.symbols()[a].value.clone().unwrap()
    }

    #[test]
    fn integer_conversions_preserve_the_value() {
        for (text, expected) in [
            ("const A = 255 as u8", Value::Int(255)),
            ("const A = -128 as i8", Value::Int(-128)),
            (
                "const M: u64 = 18446744073709551615\nconst A = M as u64",
                Value::Int(u64::MAX.into()),
            ),
            ("const B: i8 = -5\nconst A = B as i64", Value::Int(-5)),
            (
                "const MIB = 1024 * 1024\nconst A: u32 = 10 * MIB as u32",
                Value::Int(10_485_760),
            ),
        ] {
            assert_eq!(value(text), expected, "{text:?}");
        }
    }

    #[test]
    fn integers_round_to_the_nearest_float() {
        for (text, expected) in [
            ("const A = 16777217 as f32", Value::F32(16_777_216.0)),
            // 2^53 + 1 is halfway between two `f64`; ties go to even.
            (
                "const A = 9007199254740993 as f64",
                Value::F64(9_007_199_254_740_992.0),
            ),
            (
                "const M: u64 = 18446744073709551615\nconst A = M as f32",
                Value::F32(18_446_744_073_709_551_616.0),
            ),
            ("const A = -3 as f64", Value::F64(-3.0)),
        ] {
            assert_eq!(value(text), expected, "{text:?}");
        }
    }

    #[test]
    fn floats_truncate_toward_zero() {
        for (text, expected) in [
            ("const A = 2.9 as i32", 2),
            ("const A = -2.9 as i32", -2),
            ("const A = 255.9 as u8", 255),
            ("const A = -0.5 as u8", 0),
            ("const A = 2147483647.0 as i32", 2_147_483_647),
            (
                "const A = -9223372036854775808.0 as i64",
                i128::from(i64::MIN),
            ),
            ("const X: f32 = -128.9\nconst A = X as i8", -128),
        ] {
            assert_eq!(value(text), Value::Int(expected), "{text:?}");
        }
    }

    #[test]
    fn floats_convert_to_each_other() {
        assert_eq!(value("const A = 1e40 as f32"), Value::F32(f32::INFINITY));
        assert_eq!(value("const A = 0.1 as f32"), Value::F32(0.1));
        assert_eq!(
            value("const X: f32 = 0.1\nconst A = X as f64"),
            Value::F64(f64::from(0.1f32))
        );
        assert_eq!(value("const A = 1.5 as f64"), Value::F64(1.5));
    }

    #[test]
    fn characters_convert_to_their_scalar_value() {
        assert_eq!(value("const A = '\\u{e9}' as u8"), Value::Int(0xE9));
        assert_eq!(value("const A = '\\u{1F427}' as u32"), Value::Int(0x1F427));
        assert_eq!(value("const A = 'A' as i8"), Value::Int(65));
        assert_eq!(value("const A = 'x' as char"), Value::Char('x'));
    }

    #[test]
    fn conversions_of_values_the_target_cannot_represent_are_reported() {
        for (text, message) in [
            ("const A = 256 as u8", "`256` cannot be converted to `u8`"),
            ("const A = -1 as u64", "`-1` cannot be converted to `u64`"),
            (
                "const A = 2147483648 as i32",
                "`2147483648` cannot be converted to `i32`",
            ),
            ("const A = 256.0 as u8", "`256` cannot be converted to `u8`"),
            ("const A = -1.0 as u32", "`-1` cannot be converted to `u32`"),
            (
                "const A = (0.0 / 0.0) as i32",
                "`NaN` cannot be converted to `i32`",
            ),
            (
                "const A = (1.0 / 0.0) as i64",
                "`inf` cannot be converted to `i64`",
            ),
            (
                "const A = (-1.0 / 0.0) as u8",
                "`-inf` cannot be converted to `u8`",
            ),
            (
                "const A = 1e300 as i32",
                "`1e300` cannot be converted to `i32`",
            ),
            (
                "const A = 9223372036854775808.0 as i64",
                "`9223372036854775808` cannot be converted to `i64`",
            ),
            (
                "const A = 18446744073709551615.0 as u64",
                "`18446744073709551616` cannot be converted to `u64`",
            ),
            (
                "const X: f32 = 128.0\nconst A = X as i8",
                "`128` cannot be converted to `i8`",
            ),
            (
                "const A = '\\u{1F427}' as u8",
                "`'\u{1F427}'` cannot be converted to `u8`",
            ),
            (
                "const A = '\\u{100}' as i8",
                "`'\u{100}'` cannot be converted to `i8`",
            ),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P4023"], "{text:?}");
            assert_eq!(checked.messages, [message], "{text:?}");
            let cast = text.rsplit("= ").next().unwrap();
            assert_eq!(checked.labelled, [cast], "{text:?}");
        }
    }

    #[test]
    fn conversions_that_are_not_allowed_have_no_value() {
        let checked = check("const A = true as int");
        assert_eq!(checked.codes, ["P4007"]);
        assert_eq!(
            checked.analysis.symbols()[checked.symbol("A", 0)].value,
            None
        );
    }
}

mod folding {
    use super::*;

    #[test]
    fn traps_certain_to_execute_are_reported() {
        for (text, code) in [
            ("func main() {\n    let x: i8 = 127 + 1\n}", "P4020"),
            ("func main() {\n    var y = 1\n    y = 10 / 0\n}", "P4021"),
            (
                "func main() {\n    var y: u8 = 1\n    y += 1 << 8\n}",
                "P4022",
            ),
            (
                "import std.io\nfunc main() {\n    io.println(300 as u8)\n}",
                "P4023",
            ),
            ("func f() -> int {\n    return 1 / 0\n}", "P4021"),
            (
                "func main() {\n    {\n        let x = 1 / 0\n    }\n}",
                "P4021",
            ),
            // The condition of the first branch and of a loop.
            ("func main() {\n    if 1 / 0 == 0 {\n    }\n}", "P4021"),
            ("func main() {\n    while 1 % 0 == 0 {\n    }\n}", "P4021"),
            // The largest constant subexpression of a larger expression.
            (
                "func main() {\n    let a = 1\n    let b = a + 1 / 0\n}",
                "P4021",
            ),
            (
                "func main() {\n    let a = true\n    let b = 1 / 0 == 0 && a\n}",
                "P4021",
            ),
            (
                "func f(a: int) {\n}\nfunc main() {\n    f((1 << 70) + 1)\n}",
                "P4022",
            ),
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, [code], "{text:?}");
        }
    }

    #[test]
    fn the_constant_operands_that_lead_a_chain_are_folded_together() {
        for (text, code, operator) in [
            ("let b = 1 / 0 * a", "P4021", "/"),
            ("let b = 9223372036854775807 + 1 + a", "P4020", "+"),
            ("let b = 1 << 64 >> a", "P4022", "<<"),
            ("let b = 2 * 3 - 1 / 0 + a", "P4021", "/"),
            ("let b = a + 1 / 0", "P4021", "/"),
        ] {
            let text = format!("func main() {{\n    let a = 1\n    {text}\n}}");
            let checked = check(&text);
            assert_eq!(checked.codes, [code], "{text:?}");
            assert_eq!(checked.labelled, [operator], "{text:?}");
        }
        // `(x + 1) + 9223372036854775807` has no constant operation.
        let checked = check("func f(x: int) {\n    let b = x + 1 + 9223372036854775807\n}");
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
    }

    #[test]
    fn traps_that_may_not_execute_are_left_to_run_time() {
        for text in [
            "func main() {\n    if false {\n        let x: i8 = 127 + 1\n    }\n}",
            "func main() {\n    let c = true\n    if c {\n    } else if 1 / 0 == 0 {\n    } else {\n        let x = 1 / 0\n    }\n}",
            "func main() {\n    var c = false\n    while c {\n        let x = 1 / 0\n    }\n}",
            // After a `return`, which may be taken.
            "func f(c: bool) {\n    if c {\n        return\n    }\n    let x = 1 / 0\n}",
            "func f() -> int {\n    return 1\n    let x = 1 / 0\n}",
            // Right operands of `&&` and `||`.
            "func main() {\n    let a = true\n    let b = a && 1 / 0 == 0\n    let c = a || 1 / 0 == 0\n}",
            "func main() {\n    let b = false && 1 / 0 == 0\n}",
            // Operands that are not constant.
            "func main() {\n    let z = 0\n    let x = 1 / z\n    let y: i8 = 127\n    let w = y + 1\n}",
        ] {
            let checked = check(text);
            assert!(checked.codes.is_empty(), "{text:?}: {:?}", checked.messages);
        }
    }

    #[test]
    fn the_trap_that_happens_first_is_the_one_reported() {
        // `1 / 0` executes before `1 << 64`, which therefore never does.
        for (statement, code) in [
            ("let b = 1 / 0 + (a + (1 << 64))", "P4021"),
            ("let b = 1 / 0 * f(1 << 64)", "P4021"),
            ("let b = a + 1 / 0 + f(1 << 64)", "P4021"),
            ("let b = 1 / 0 == f(1 << 64)", "P4021"),
            ("let b = f(a + f(1 << 64)) + f(1 / 0)", "P4022"),
            ("let b = f(1 << 64, 1 / 0)", "P4022"),
        ] {
            let text = format!(
                "func f(x: int) -> int {{\n    return x\n}}\nfunc main() {{\n    let a = 1\n    {statement}\n}}"
            );
            let checked = check(&text);
            let codes: Vec<&str> = checked
                .codes
                .iter()
                .map(String::as_str)
                .filter(|code| code.starts_with("P402"))
                .collect();
            assert_eq!(codes, [code], "{statement}: {:?}", checked.messages);
        }
    }

    #[test]
    fn leading_constant_operands_of_logical_chains_are_evaluated_as_at_run_time() {
        for (statement, codes) in [
            ("let b = true && 1 / 0 == 0 && t", &["P4021"][..]),
            ("let b = false || 1 / 0 == 0 || t", &["P4021"]),
            ("let b = false && 1 / 0 == 0 && t", &[]),
            ("let b = true || 1 / 0 == 0 || t", &[]),
            ("let b = t && 1 / 0 == 0 && true", &[]),
            // After an operand that is not constant, nothing is certain.
            ("let b = true && t && 1 / 0 == 0", &[]),
            ("let b = true && (t || 1 / 0 == 0)", &[]),
        ] {
            let text = format!("func main() {{\n    let t = true\n    {statement}\n}}");
            assert_eq!(check(&text).codes, codes, "{statement}");
        }
    }

    #[test]
    fn operands_of_an_erroneous_constant_chain_may_still_trap() {
        for statement in ["let b = (1 / 0) + \"s\"", "let b = (1 / 0) + \"s\" + a"] {
            let checked = check(&format!(
                "func main() {{\n    let a = 1\n    {statement}\n}}"
            ));
            assert_eq!(checked.codes, ["P4005", "P4021"], "{statement}");
        }
    }

    #[test]
    fn right_operands_of_constant_logical_operators_execute_when_needed() {
        for (text, codes) in [
            ("let b = true && 1 / 0 == 0", &["P4021"][..]),
            ("let b = false || 1 / 0 == 0", &["P4021"]),
            ("let b = false && 1 / 0 == 0", &[]),
            ("let b = true || 1 / 0 == 0", &[]),
        ] {
            let text = format!("func main() {{\n    {text}\n}}");
            assert_eq!(check(&text).codes, codes, "{text:?}");
        }
    }

    #[test]
    fn nothing_after_an_operation_certain_to_trap_is_reported() {
        for text in [
            "func main() {\n    let x = 1 / 0\n    let y: i8 = 127 + 1\n}",
            "func f(a: int, b: int) {\n}\nfunc main() {\n    f(1 / 0, 2 / 0)\n}",
            "func main() {\n    if 1 / 0 == 0 {\n    }\n    while 1 % 0 == 0 {\n    }\n}",
        ] {
            let checked = check(text);
            assert_eq!(checked.codes, ["P4021"], "{text:?}");
        }
        // Each function runs on its own.
        let checked =
            check("func f() {\n    let x = 1 / 0\n}\nfunc main() {\n    let y = 2 / 0\n}");
        assert_eq!(checked.codes, ["P4021", "P4021"]);
        // Constants are evaluated whatever comes before them.
        let checked = check("func main() {\n    let x = 1 / 0\n    const c: i8 = 127 + 1\n}");
        assert_eq!(checked.codes, ["P4021", "P4020"]);
    }

    #[test]
    fn constant_declarations_are_always_evaluated() {
        let checked =
            check("func main() {\n    if false {\n        const c: i8 = 127 + 1\n    }\n}");
        assert_eq!(checked.codes, ["P4020"]);
    }

    #[test]
    fn each_constant_subexpression_is_evaluated_once() {
        let checked = check("func main() {\n    let a = 1\n    let b = a + (1 / 0) * a\n}");
        assert_eq!(checked.codes, ["P4021"]);
        // The second division never executes: the first one traps.
        let checked = check("func main() {\n    let a = 1\n    let b = a + 1 / 0 + 2 / 0\n}");
        assert_eq!(checked.codes, ["P4021"]);
        let checked = check("const C: i8 = 100\nfunc main() {\n    let x = C + C\n}");
        assert_eq!(checked.codes, ["P4020"]);
        assert_eq!(checked.labelled, ["+"]);
    }
}

mod loops {
    use super::*;

    fn codes(text: &str) -> Vec<String> {
        check(text).codes
    }

    #[test]
    fn a_constant_true_loop_without_break_cannot_complete() {
        for body in [
            "    while true {\n    }",
            "    while true {\n        return 1\n    }",
            "    while true {\n        continue\n    }",
            // Constant expressions, not only the literal.
            "    while T {\n    }",
            "    while !false && 1 < 2 {\n    }",
            "    while (true) {\n    }",
            // A `break` of an inner loop exits only that loop.
            "    while true {\n        while b {\n            break\n        }\n    }",
            // A `break` that cannot be reached exits nothing.
            "    while true {\n        return 1\n        break\n    }",
            "    while true {\n        {\n            continue\n        }\n        break\n    }",
            // Nor does one in a block that cannot be reached.
            "    while true {\n        continue\n        {\n            break\n        }\n    }",
        ] {
            let text = format!("const T = true\nfunc f(b: bool) -> int {{\n{body}\n}}");
            assert!(codes(&text).is_empty(), "{body}: {:?}", codes(&text));
        }
    }

    #[test]
    fn other_loops_can_complete() {
        for body in [
            "    while b {\n        return 1\n    }",
            "    while false {\n    }",
            "    while F {\n    }",
            // A reachable `break` exits the loop, in a branch or not.
            "    while true {\n        break\n    }",
            "    while true {\n        if b {\n            break\n        }\n    }",
            "    while true {\n        while b {\n        }\n        break\n    }",
            // `if` conditions are not evaluated.
            "    while true {\n        if false {\n            break\n        }\n    }",
        ] {
            let text = format!("const F = false\nfunc f(b: bool) -> int {{\n{body}\n}}");
            assert_eq!(codes(&text), ["P4016"], "{body}");
        }
    }

    #[test]
    fn an_erroneous_condition_causes_no_missing_return() {
        // Whether the loop could complete is unknown: only the error in the
        // condition is reported (ADR-0034).
        for (text, code) in [
            ("func f() -> int {\n    while missing {\n    }\n}", "P3004"),
            (
                "func f() -> int {\n    while missing == 1 {\n    }\n}",
                "P3004",
            ),
            ("func f(x: int) -> int {\n    while x {\n    }\n}", "P4001"),
            (
                "func f() -> int {\n    while 1 / 0 == 0 {\n    }\n}",
                "P4021",
            ),
            (
                "const T = 1 / 0 == 0\nfunc f() -> int {\n    while T {\n    }\n}",
                "P4021",
            ),
        ] {
            assert_eq!(codes(text), [code], "{text:?}");
        }
    }

    #[test]
    fn a_break_reached_through_an_erroneous_loop_leaves_it_unknown() {
        // Were `missing` a constant `true`, the `break` could not be reached
        // and the outer loop would not complete.
        let text = "const T = true\nfunc f() -> int {\n    while T {\n        while missing {\n        }\n        break\n    }\n}";
        assert_eq!(codes(text), ["P3004"]);
        // A `break` reached for certain still leaves its loop.
        let text = "func f() -> int {\n    while missing {\n        break\n    }\n}";
        assert_eq!(codes(text), ["P3004", "P4016"]);
    }

    #[test]
    fn statements_after_a_loop_with_an_erroneous_condition_are_analysed() {
        for (text, expected) in [
            (
                "func main() {\n    while missing {\n    }\n    let x = 1 / 0\n}",
                ["P3004", "P4021"],
            ),
            (
                "func main() {\n    while 1 {\n    }\n    let x = 1 / 0\n}",
                ["P4001", "P4021"],
            ),
        ] {
            assert_eq!(codes(text), expected, "{text:?}");
        }
    }

    #[test]
    fn a_condition_that_traps_where_not_reported_is_not_true() {
        // After a `return` the trap is left to run time, and the loop,
        // whose condition is not a constant `true`, can complete.
        for text in [
            "func f(b: bool) -> int {\n    if b {\n        return 1\n    }\n    while 1 / 0 == 0 {\n    }\n}",
            "func f(b: bool) -> int {\n    if b {\n        return 1\n    } else {\n        while 300 as u8 == 44 {\n        }\n    }\n}",
        ] {
            assert_eq!(codes(text), ["P4016"], "{text:?}");
        }
    }

    #[test]
    fn code_after_a_loop_that_cannot_complete_is_unreachable() {
        // Not certain to execute, so its traps are left to run time; and
        // it needs no `return`.
        let text = "func main() {\n    while true {\n    }\n    let x = 1 / 0\n}";
        assert!(codes(text).is_empty(), "{:?}", codes(text));
        let text = "func f() -> int {\n    while true {\n    }\n    let x = 1\n}";
        assert!(codes(text).is_empty(), "{:?}", codes(text));
    }
}

mod type_names {
    use super::*;
    use pinguer_semantic::Type;

    #[test]
    fn void_is_a_name_of_the_unit_type() {
        let checked = check(
            "func f() -> void {\n    return\n}\nfunc g() -> () {\n    return f()\n}\nfunc h() -> void {\n    return g()\n}",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        for name in ["f", "g", "h"] {
            assert_eq!(checked.type_of_symbol(name), Type::Unit, "{name}");
        }
        // A `void` function needs no `return`, and returns no value.
        let checked = check("func f() -> void {\n}\nfunc g() -> void {\n    return 1\n}");
        assert_eq!(checked.codes, ["P4001"]);
        assert_eq!(checked.messages, ["expected `()`, found `i64`"]);
        // A value of type `void` cannot be printed.
        let checked =
            check("import std.io\nfunc f() -> void {\n}\nfunc main() {\n    io.println(f())\n}");
        assert_eq!(checked.codes, ["P4010"]);
    }

    #[test]
    fn float_is_an_alias_of_f64() {
        let checked = check(
            "func f(a: float) -> f64 {\n    return a\n}\nfunc g(a: f64) -> float {\n    return f(a) * 2.0\n}\nconst X: float = 1.5\nconst Y = 3 as float",
        );
        assert!(checked.codes.is_empty(), "{:?}", checked.messages);
        for name in ["f", "g", "X", "Y"] {
            assert_eq!(checked.type_of_symbol(name), Type::F64, "{name}");
        }
        // Messages name the type `f64`, and literals keep their kinds.
        let checked = check("func main() {\n    let x: float = 1\n    let y: float = true\n}");
        assert_eq!(checked.codes, ["P4003", "P4001"]);
        assert_eq!(checked.messages[1], "expected `f64`, found `bool`");
    }

    #[test]
    fn void_is_not_a_value_name() {
        let checked = check("func main() {\n    let x = void\n}");
        assert_eq!(checked.codes, ["P3004"]);
    }
}
