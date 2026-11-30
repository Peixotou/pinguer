//! Property-style robustness tests for semantic analysis.
//!
//! As in the parser's robustness tests, a small deterministic generator
//! replaces an external property-testing crate: every run analyses the
//! same inputs, and a failure names the seed or input that caused it. The
//! inputs include every kind of syntax error, so that the analysis meets
//! error nodes and partial trees (ADR-0034).

use pinguer_ast as ast;
use pinguer_diagnostics::{Diagnostic, Diagnostics, human, json};
use pinguer_source::SourceMap;

/// Xorshift64* pseudo-random generator.
struct Rng(u64);

impl Rng {
    fn new(seed: u64, salt: u64) -> Self {
        Self(seed.wrapping_mul(salt) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// Lexes, parses and analyses `text`, and returns the debug rendering of
/// the analysis and the diagnostics, after checking the invariants that
/// hold for any input.
fn check(text: &str, context: &dyn Fn() -> String) -> (String, Vec<Diagnostic>) {
    let mut map = SourceMap::new();
    let file = map.add("fuzz.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
    let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
    let before = diagnostics.len();
    let analysis = pinguer_semantic::analyze(&tree, &mut diagnostics);
    let semantic = &diagnostics.as_slice()[before..];

    // Every semantic diagnostic has a code of name resolution or type
    // checking and a primary label in the file, and renders in both
    // formats. Every label starts and ends on a character boundary.
    for diagnostic in semantic {
        let code = diagnostic.code.map(|code| code.number() / 1000);
        assert!(matches!(code, Some(3 | 4)), "{diagnostic:?}: {}", context());
        let label = diagnostic.main_label().expect("a primary label");
        assert!(
            label.span.start <= label.span.end && label.span.end as usize <= text.len(),
            "{diagnostic:?}: {}",
            context()
        );
        for label in &diagnostic.labels {
            let range = label.span.range();
            assert!(
                text.is_char_boundary(range.start) && text.is_char_boundary(range.end),
                "{diagnostic:?}: {}",
                context()
            );
        }
        assert!(!human::render(&map, diagnostic).is_empty());
        assert!(!json::render(&map, diagnostic).is_empty());
    }

    // Every expression has a type, except the callee of a call and the
    // base of a member access, which denote functions and modules: the
    // tables are complete even for erroneous trees.
    for (expr, role) in expressions(&tree) {
        if role == Role::Value {
            assert!(
                analysis.type_of(expr.id).is_some(),
                "untyped {:?} at {:?}: {}",
                expr.kind,
                expr.span,
                context()
            );
        }
    }

    // Analysis is deterministic.
    let rendered = format!("{analysis:?}");
    let mut again = Diagnostics::new();
    let second = pinguer_semantic::analyze(&tree, &mut again);
    assert_eq!(format!("{second:?}"), rendered, "{}", context());
    assert_eq!(again.as_slice(), semantic, "{}", context());
    (rendered, semantic.to_vec())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Value,
    /// A callee or the base of a member access.
    Path,
}

/// Every expression of `file`, in pre-order, with its role.
fn expressions(file: &ast::File) -> Vec<(&ast::Expr, Role)> {
    fn expr<'a>(e: &'a ast::Expr, role: Role, out: &mut Vec<(&'a ast::Expr, Role)>) {
        out.push((e, role));
        match &e.kind {
            ast::ExprKind::Paren(inner)
            | ast::ExprKind::Unary { operand: inner, .. }
            | ast::ExprKind::Cast { operand: inner, .. } => expr(inner, Role::Value, out),
            ast::ExprKind::Member { base, .. } => {
                let role = if matches!(
                    base.kind,
                    ast::ExprKind::Name(_) | ast::ExprKind::Member { .. }
                ) {
                    Role::Path
                } else {
                    Role::Value
                };
                expr(base, role, out);
            }
            ast::ExprKind::Binary { first, rest } => {
                expr(first, Role::Value, out);
                for pair in rest {
                    expr(&pair.operand, Role::Value, out);
                }
            }
            ast::ExprKind::Call { callee, args } => {
                let role = if matches!(
                    callee.kind,
                    ast::ExprKind::Name(_) | ast::ExprKind::Member { .. }
                ) {
                    Role::Path
                } else {
                    Role::Value
                };
                expr(callee, role, out);
                for arg in args {
                    expr(arg, Role::Value, out);
                }
            }
            ast::ExprKind::Literal(_) | ast::ExprKind::Name(_) | ast::ExprKind::Error => {}
        }
    }
    fn block<'a>(b: &'a ast::Block, out: &mut Vec<(&'a ast::Expr, Role)>) {
        for stmt in &b.stmts {
            match &stmt.kind {
                ast::StmtKind::Binding(binding) => expr(&binding.value, Role::Value, out),
                ast::StmtKind::Assign { value, .. } => expr(value, Role::Value, out),
                ast::StmtKind::If(if_stmt) => {
                    for branch in &if_stmt.branches {
                        expr(&branch.cond, Role::Value, out);
                        block(&branch.block, out);
                    }
                    if let Some(else_block) = &if_stmt.else_block {
                        block(else_block, out);
                    }
                }
                ast::StmtKind::While { cond, body } => {
                    expr(cond, Role::Value, out);
                    block(body, out);
                }
                ast::StmtKind::Expr(e) | ast::StmtKind::Return(Some(e)) => {
                    expr(e, Role::Value, out);
                }
                ast::StmtKind::Block(b) => block(b, out),
                ast::StmtKind::Return(None)
                | ast::StmtKind::Break
                | ast::StmtKind::Continue
                | ast::StmtKind::Error => {}
            }
        }
    }
    let mut out = Vec::new();
    for item in &file.items {
        match &item.kind {
            ast::ItemKind::Func(func) => block(&func.body, &mut out),
            ast::ItemKind::Const(binding) => expr(&binding.value, Role::Value, &mut out),
            ast::ItemKind::Import(_) | ast::ItemKind::Error => {}
        }
    }
    out
}

/// Fragments that reach the interesting paths of the analysis, valid and
/// not: names of every kind, literals of every type, operators,
/// declarations, statements, delimiters and module members.
const FRAGMENTS: &[&str] = &[
    " ",
    "\n",
    ";",
    "x",
    "y",
    "io",
    "main",
    "f",
    "N",
    "func",
    "import",
    "std",
    ".",
    "const",
    "let",
    "var",
    "if",
    "else",
    "while",
    "return",
    "break",
    "continue",
    "true",
    "false",
    "as",
    "int",
    "u8",
    "i8",
    "f32",
    "f64",
    "char",
    "bool",
    "string",
    "0",
    "1",
    "127",
    "128",
    "255",
    "256",
    "0x7FFF_FFFF_FFFF_FFFF",
    "1.5",
    "1e309",
    "\"s\"",
    "'c'",
    "(",
    ")",
    "{",
    "}",
    ",",
    ":",
    "->",
    "=",
    "+=",
    "<<=",
    "/=",
    "+",
    "-",
    "*",
    "/",
    "%",
    "<<",
    ">>",
    "&",
    "^",
    "|",
    "==",
    "!=",
    "<",
    ">=",
    "&&",
    "||",
    "!",
    "~",
    "println",
    "print",
];

/// A prefix that declares the names the fragments use.
const PRELUDE: &str =
    "import std.io\nconst N: u8 = 200\nfunc f(a: int) -> int {\n    return a\n}\n";

#[test]
fn random_token_sequences_uphold_invariants() {
    for seed in 1..=3_000u64 {
        let mut rng = Rng::new(seed, 0x9E37_79B9_7F4A_7C15);
        let length = rng.below(64);
        let text: String = (0..length).map(|_| rng.pick(FRAGMENTS)).collect();
        check(&text, &|| format!("seed {seed}, input {text:?}"));
    }
}

/// Random fragments inside a function body, where statements are parsed.
#[test]
fn random_function_bodies_uphold_invariants() {
    for seed in 1..=3_000u64 {
        let mut rng = Rng::new(seed, 0xD1B5_4A32_D192_ED03);
        let length = rng.below(48);
        let body: String = (0..length).map(|_| rng.pick(FRAGMENTS)).collect();
        let text = format!("{PRELUDE}func main() {{\n{body}\n}}\n");
        check(&text, &|| format!("seed {seed}, input {text:?}"));
    }
}

/// Random fragments in a constant initializer, which is evaluated.
#[test]
fn random_constant_initializers_uphold_invariants() {
    for seed in 1..=3_000u64 {
        let mut rng = Rng::new(seed, 0x6A09_E667_F3BC_C909);
        let length = 1 + rng.below(24);
        let value: String = (0..length).map(|_| rng.pick(FRAGMENTS)).collect();
        let text = format!("{PRELUDE}const X = {value}\nfunc main() {{\n}}\n");
        check(&text, &|| format!("seed {seed}, input {text:?}"));
    }
}

fn examples() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    ["hello.pgr", "fibonacci.pgr"]
        .iter()
        .map(|name| std::fs::read_to_string(dir.join(name)).unwrap())
        .collect()
}

#[test]
fn the_examples_have_no_semantic_errors() {
    for text in examples() {
        let (_, diagnostics) = check(&text, &|| text.clone());
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
    }
}

/// Bodies left open at the end of the file, after a character of several
/// bytes, as in a file being edited.
#[test]
fn unclosed_bodies_uphold_invariants() {
    for text in [
        "func f() -> int {\n    let x = \u{e9}",
        "func f() -> int {\n    let x = \"\u{e9}",
        "func f() -> int {\n    \u{1F427}",
        "func main() {\n    while true {\n        let s = '\u{e9}",
    ] {
        check(text, &|| format!("{text:?}"));
    }
}

#[test]
fn every_truncation_of_the_examples_upholds_invariants() {
    for text in examples() {
        for end in (0..=text.len()).filter(|&end| text.is_char_boundary(end)) {
            let prefix = &text[..end];
            check(prefix, &|| format!("prefix {prefix:?}"));
        }
    }
}

#[test]
fn deleting_any_token_of_the_examples_upholds_invariants() {
    for text in examples() {
        let mut map = SourceMap::new();
        let file = map.add("t.pgr", &text).unwrap();
        let tokens = pinguer_lexer::tokenize(file, &text, &mut Diagnostics::new());
        for token in &tokens {
            let range = token.span.range();
            let edited = format!("{}{}", &text[..range.start], &text[range.end..]);
            check(&edited, &|| format!("without {range:?}: {edited:?}"));
        }
    }
}

/// Replacing any token of the examples by a fragment gives programs that
/// are mostly well-formed but wrong in every way the analysis checks.
#[test]
fn replacing_any_token_of_the_examples_upholds_invariants() {
    for (index, text) in examples().into_iter().enumerate() {
        let mut map = SourceMap::new();
        let file = map.add("t.pgr", &text).unwrap();
        let tokens = pinguer_lexer::tokenize(file, &text, &mut Diagnostics::new());
        let mut rng = Rng::new(index as u64 + 1, 0xBB67_AE85_84CA_A73B);
        for token in &tokens {
            let range = token.span.range();
            let fragment = rng.pick(FRAGMENTS);
            let edited = format!("{}{fragment}{}", &text[..range.start], &text[range.end..]);
            check(&edited, &|| {
                format!("{range:?} as {fragment:?}: {edited:?}")
            });
        }
    }
}

/// Generates well-formed programs with names, types and operators chosen
/// at random: most have semantic errors of several kinds.
struct Generator {
    rng: Rng,
}

impl Generator {
    fn name(&mut self) -> &'static str {
        self.rng.pick(&[
            "a", "b", "n", "s", "N", "LIMIT", "f", "g", "io", "main", "x",
        ])
    }

    fn ty(&mut self) -> &'static str {
        self.rng.pick(&[
            "int", "i8", "u8", "u64", "f32", "f64", "bool", "char", "string", "()", "void",
        ])
    }

    fn expr(&mut self, depth: usize) -> String {
        const BINARY: &[&str] = &[
            "*", "/", "%", "+", "-", "<<", ">>", "&", "^", "|", "&&", "||",
        ];
        const COMPARISON: &[&str] = &["==", "!=", "<", "<=", ">", ">="];
        let choice = if depth == 0 {
            self.rng.below(4)
        } else {
            self.rng.below(11)
        };
        match choice {
            0 => self.name().to_owned(),
            1 => self
                .rng
                .pick(&[
                    "0",
                    "1",
                    "127",
                    "128",
                    "255",
                    "-128",
                    "0xFF",
                    "9223372036854775807",
                ])
                .to_owned(),
            2 => self
                .rng
                .pick(&["1.5", "0.0", "1e40", "\"text\"", "'c'", "true", "false"])
                .to_owned(),
            3 => format!("io.{}", self.rng.pick(&["println", "print", "x"])),
            4 => format!("({})", self.expr(depth - 1)),
            5 => format!(
                "{}{}",
                self.rng.pick(&["-", "!", "~"]),
                self.expr(depth - 1)
            ),
            6 => format!("{} as {}", self.expr(depth - 1), self.ty()),
            7 => {
                let args: Vec<String> = (0..self.rng.below(3))
                    .map(|_| self.expr(depth - 1))
                    .collect();
                format!("{}({})", self.name(), args.join(", "))
            }
            8 => format!(
                "(({}) {} ({}))",
                self.expr(depth - 1),
                self.rng.pick(COMPARISON),
                self.expr(depth - 1)
            ),
            _ => format!(
                "{} {} {}",
                self.expr(depth - 1),
                self.rng.pick(BINARY),
                self.expr(depth - 1)
            ),
        }
    }

    fn block(&mut self, depth: usize, indent: usize) -> String {
        let mut out = String::from("{\n");
        for _ in 0..self.rng.below(4) {
            out.push_str(&"    ".repeat(indent + 1));
            out.push_str(&self.stmt(depth, indent + 1));
            out.push('\n');
        }
        out.push_str(&"    ".repeat(indent));
        out.push('}');
        out
    }

    fn stmt(&mut self, depth: usize, indent: usize) -> String {
        let choice = if depth == 0 {
            self.rng.below(7)
        } else {
            self.rng.below(10)
        };
        match choice {
            0 => format!("let {} = {}", self.name(), self.expr(2)),
            1 => format!("var {}: {} = {}", self.name(), self.ty(), self.expr(2)),
            2 => format!("const {} = {}", self.name(), self.expr(2)),
            3 => {
                let op = self.rng.pick(&["=", "+=", "<<=", "|=", "/="]);
                format!("{} {op} {}", self.name(), self.expr(2))
            }
            4 => format!("{}({})", self.name(), self.expr(1)),
            5 => self.rng.pick(&["return", "break", "continue"]).to_owned(),
            6 => format!("return {}", self.expr(2)),
            7 => format!(
                "if {} {} else if {} {} else {}",
                self.expr(1),
                self.block(depth - 1, indent),
                self.expr(1),
                self.block(depth - 1, indent),
                self.block(depth - 1, indent)
            ),
            8 => format!("while {} {}", self.expr(1), self.block(depth - 1, indent)),
            _ => self.block(depth - 1, indent),
        }
    }

    fn program(&mut self) -> String {
        let mut out = String::from(
            self.rng
                .pick(&["import std.io\n\n", "import std.os\n\n", ""]),
        );
        for _ in 0..1 + self.rng.below(4) {
            match self.rng.below(3) {
                0 => out.push_str(&format!("const {} = {}\n", self.name(), self.expr(3))),
                1 => {
                    let name = self.name();
                    let ty = self.ty();
                    let body = self.block(3, 0);
                    out.push_str(&format!("func {name}(n: int, s: {ty}) -> {ty} {body}\n"));
                }
                _ => {
                    let name = self.name();
                    let body = self.block(3, 0);
                    out.push_str(&format!("func {name}() {body}\n"));
                }
            }
        }
        out
    }
}

#[test]
fn generated_programs_uphold_invariants() {
    let mut codes = std::collections::BTreeSet::new();
    for seed in 1..=1_500u64 {
        let mut generator = Generator {
            rng: Rng::new(seed, 0xA24B_AED4_963E_E407),
        };
        let text = generator.program();
        let (_, diagnostics) = check(&text, &|| format!("seed {seed}:\n{text}"));
        codes.extend(diagnostics.iter().filter_map(|d| d.code));
    }
    // The programs reach most of what the analysis reports, so the
    // invariants above are checked on those paths.
    assert!(codes.len() >= 25, "{} codes: {codes:?}", codes.len());
}
