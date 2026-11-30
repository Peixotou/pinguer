//! The stack guarantee of ADR-0030 for semantic analysis: every recursive
//! walk of the analysis handles constructs nested at the parser's limit on
//! a thread with 1 MiB of stack, the size of the main thread's stack on
//! Windows. Tests run unoptimized unless `--release` is given, which only
//! lowers stack use.

use pinguer_diagnostics::Diagnostics;
use pinguer_parser::MAX_NESTING;
use pinguer_source::SourceMap;

/// Functions and constants that the nested texts use.
const PRELUDE: &str =
    "func f(a: int) -> int {\n    return a\n}\nfunc g(a: int) {\n}\nconst T = true\n";

/// Source texts with `levels` counted levels of one kind of construct, as
/// in the parser's tests, written so that they are valid programs where the
/// construct allows it: constant initializers are evaluated, and function
/// bodies are typed and folded.
fn nested(kind: &str, levels: usize) -> String {
    let parens = |inner: &str| format!("{}{inner}{}", "(".repeat(levels), ")".repeat(levels));
    let body = match kind {
        "parentheses" => format!("const X = {}", parens("1")),
        "prefix operators" => format!("const X = {}1", "- ".repeat(levels)),
        "conversions" => format!("const X = 1{}", " as int".repeat(levels)),
        "operator chains" => {
            let pairs = levels / 2;
            let text = format!("{}1{}", "(1 + ".repeat(pairs), ")".repeat(pairs));
            format!("const X = {text}")
        }
        "logical chains" => {
            let pairs = levels / 2;
            let text = format!("{}T{}", "(T && ".repeat(pairs), ")".repeat(pairs));
            format!("const X = {text}")
        }
        "calls" => format!("const X = f{}", "()".repeat(levels)),
        "nested calls" => format!(
            "func main() {{\n    let x = {}1{}\n}}",
            "f(".repeat(levels - 1),
            ")".repeat(levels - 1)
        ),
        "member accesses" => format!("import std.io\nconst X = io{}", ".b".repeat(levels)),
        "folded parentheses" => format!(
            "func main() {{\n    let x = {}1{}\n}}",
            "(".repeat(levels - 1),
            ")".repeat(levels - 1)
        ),
        // In a function body, below the body's block: a constant chain is
        // evaluated whole; the others are folded through the operands that
        // always execute, every operand of an arithmetic chain and the
        // first of a logical one, so the logical chains nest there, around
        // a `let` binding, with constants as their other operands.
        "folded chains"
        | "folded logical chains"
        | "folded constant chains"
        | "folded constant logical chains" => {
            let pairs = (levels - 1) / 2;
            let x = match kind {
                "folded chains" => format!("{}a{}", "(a + ".repeat(pairs), ")".repeat(pairs)),
                "folded logical chains" => {
                    format!("{}t{}", "(".repeat(pairs), " && T)".repeat(pairs))
                }
                "folded constant chains" => {
                    format!("{}1{}", "(1 + ".repeat(pairs), ")".repeat(pairs))
                }
                // Constant right operands, which the check for constant
                // expressions walks.
                _ => format!("{}T{}", "(T && ".repeat(pairs), ")".repeat(pairs)),
            };
            format!("func main() {{\n    let a = 1\n    let t = true\n    let x = {x}\n}}")
        }
        // The function body is the first block.
        "blocks" => format!(
            "func main() {{{}{}}}",
            "{".repeat(levels - 1),
            "}".repeat(levels - 1)
        ),
        "conditionals" => format!(
            "func main() {{{}{}}}",
            "if T {".repeat(levels - 1),
            "} else {}".repeat(levels - 1)
        ),
        "loops" => format!(
            "func main() {{{}{}}}",
            "while T {".repeat(levels - 1),
            "}".repeat(levels - 1)
        ),
        _ => unreachable!("{kind}"),
    };
    let main = if body.contains("func main") {
        ""
    } else {
        "\nfunc main() {\n}"
    };
    format!("{PRELUDE}{body}{main}\n")
}

const KINDS: [&str; 16] = [
    "parentheses",
    "prefix operators",
    "conversions",
    "operator chains",
    "logical chains",
    "calls",
    "nested calls",
    "member accesses",
    "folded parentheses",
    "folded chains",
    "folded logical chains",
    "folded constant chains",
    "folded constant logical chains",
    "blocks",
    "conditionals",
    "loops",
];

/// A function nested `levels` deep that mixes statements and expressions,
/// as in the parser's tests: blocks, `if` and `while` statements in turn,
/// then a call whose argument nests parentheses, prefix operators and
/// calls in turn.
fn mixed(levels: usize) -> String {
    const STATEMENTS: [(&str, &str); 3] =
        [("if T {\n", "}\n"), ("while T {\n", "}\n"), ("{\n", "}\n")];
    const EXPRESSIONS: [(&str, &str); 3] = [("(", ")"), ("-", ""), ("f(", ")")];
    let statements = levels / 2;
    let mut open = format!("{PRELUDE}func main() {{\n");
    let mut close = vec!["}\n"];
    for (open_kind, close_kind) in STATEMENTS.iter().cycle().take(statements - 1) {
        open.push_str(open_kind);
        close.push(close_kind);
    }
    open.push_str("g(");
    close.push(")\n");
    for (open_kind, close_kind) in EXPRESSIONS.iter().cycle().take(levels - statements - 1) {
        open.push_str(open_kind);
        close.push(close_kind);
    }
    close.reverse();
    format!("{open}1{}", close.concat())
}

/// Lexes, parses and analyses `text`, which must be free of lexical and
/// syntax errors, and returns the codes of the semantic diagnostics.
fn analyze(text: &str) -> Vec<String> {
    let mut map = SourceMap::new();
    let file = map.add("limits.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
    let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.as_slice());
    let analysis = pinguer_semantic::analyze(&tree, &mut diagnostics);
    drop(analysis);
    drop(tree);
    diagnostics
        .iter()
        .map(|d| d.code.map_or_else(String::new, |code| code.to_string()))
        .collect()
}

fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn nesting_at_the_limit_fits_in_one_mebibyte_of_stack() {
    on_small_stack(|| {
        let limit = MAX_NESTING as usize;
        for kind in KINDS {
            let codes = analyze(&nested(kind, limit));
            // The innermost call has too few arguments and the next one
            // calls an `int`; outer levels are not reported again
            // (ADR-0034), nor are members of an unknown member.
            let expected: &[&str] = match kind {
                "calls" => &["P4009", "P4008", "P4019"],
                "member accesses" => &["P3005"],
                _ => &[],
            };
            assert_eq!(codes, expected, "{kind}");
        }
        let codes = analyze(&mixed(limit));
        assert!(codes.is_empty(), "mixed: {codes:?}");
    });
}

#[test]
fn constants_nested_at_the_limit_are_evaluated() {
    let limit = MAX_NESTING as usize;
    let value = |kind| {
        let text = nested(kind, limit);
        let mut map = SourceMap::new();
        let file = map.add("limits.pgr", &text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = pinguer_lexer::tokenize(file, &text, &mut diagnostics);
        let tree = pinguer_parser::parse(file, &text, tokens, &mut diagnostics);
        let analysis = pinguer_semantic::analyze(&tree, &mut diagnostics);
        let x = analysis.symbols().iter().find(|s| &*s.name == "X").unwrap();
        x.value.clone()
    };
    use pinguer_semantic::Value;
    assert_eq!(value("parentheses"), Some(Value::Int(1)));
    // 256 negations of 1.
    assert_eq!(value("prefix operators"), Some(Value::Int(1)));
    assert_eq!(value("conversions"), Some(Value::Int(1)));
    assert_eq!(value("operator chains"), Some(Value::Int(129)));
    assert_eq!(value("logical chains"), Some(Value::Bool(true)));
}
