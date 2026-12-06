//! Property-style robustness tests for the parser.
//!
//! As in the lexer's robustness tests, a small deterministic generator
//! replaces an external property-testing crate: every run parses the same
//! inputs, and a failure names the seed or input that caused it.

use pinguer_diagnostics::Diagnostics;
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

/// A position as rendered: line and column, both 1-based.
type Position = (u64, u64);

/// What parsing one input produced.
struct Outcome {
    rendered: String,
    codes: Vec<String>,
    node_count: u32,
    /// The start of the primary label of every diagnostic, lexical ones
    /// included.
    diagnostic_starts: Vec<Position>,
    /// The primary span of every parser diagnostic, as a byte range.
    parser_spans: Vec<(u32, u32)>,
    /// The start of every token other than a line break, in order; the last
    /// one is the end of the file.
    token_starts: Vec<Position>,
}

fn parse(text: &str) -> Outcome {
    let mut map = SourceMap::new();
    let file = map.add("fuzz.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
    let source = map.file(file);
    let position = |offset: u32| {
        let at = source.line_col(offset);
        (at.line, at.column)
    };
    let token_starts = tokens
        .iter()
        .filter(|token| token.kind != pinguer_lexer::TokenKind::Newline)
        .map(|token| position(token.span.start))
        .collect();
    let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
    // Rendering panics if a span lies outside the file.
    let rendered = pinguer_ast::render_to_string(&tree, source);
    let primary = |d: &pinguer_diagnostics::Diagnostic| d.main_label().map(|label| label.span);
    Outcome {
        rendered,
        codes: diagnostics
            .iter()
            .map(|d| d.code.map_or_else(String::new, |code| code.to_string()))
            .collect(),
        node_count: tree.node_count,
        diagnostic_starts: diagnostics
            .iter()
            .filter_map(|d| primary(d).map(|span| position(span.start)))
            .collect(),
        parser_spans: diagnostics
            .iter()
            .filter(|d| d.code.is_some_and(|code| code.number() / 1000 == 2))
            .filter_map(|d| primary(d).map(|span| (span.start, span.end)))
            .collect(),
        token_starts,
    }
}

/// Parses a rendered span, `@2:5-2:16`.
fn span(word: &str) -> (Position, Position) {
    let number = |text: &str| text.parse::<u64>().unwrap();
    let (start, end) = word.strip_prefix('@').unwrap().split_once('-').unwrap();
    let (start_line, start_column) = start.split_once(':').unwrap();
    let (end_line, end_column) = end.split_once(':').unwrap();
    (
        (number(start_line), number(start_column)),
        (number(end_line), number(end_column)),
    )
}

/// Returns the nesting depth and span of every line of `rendered`. A line
/// is `Kind [#id] @span [data]`; operator, branch and `else` lines have no
/// ID.
fn lines(rendered: &str) -> Vec<(usize, (Position, Position))> {
    rendered
        .lines()
        .map(|line| {
            let depth = (line.len() - line.trim_start().len()) / 2;
            let mut words = line.split_whitespace().skip(1);
            let word = words
                .next()
                .filter(|word| word.starts_with('@'))
                .or_else(|| words.next())
                .unwrap();
            (depth, span(word))
        })
        .collect()
}

/// Checks that the span of every node lies within its parent's, after the
/// spans of its previous siblings, and that the tree is no deeper than the
/// nesting limit allows: each counted level adds at most three lines, as a
/// statement, an `if` branch and its block do (ADR-0030).
fn check_structure(rendered: &str, context: &dyn Fn() -> String) {
    // Each entry: depth, span, end of the last child seen.
    let mut ancestors: Vec<(usize, (Position, Position), Option<Position>)> = Vec::new();
    for (depth, (start, end)) in lines(rendered) {
        assert!(start <= end, "{start:?}-{end:?}: {}", context());
        assert!(
            depth <= 3 * pinguer_parser::MAX_NESTING as usize + 4,
            "depth {depth}: {}",
            context()
        );
        while ancestors.last().is_some_and(|&(d, ..)| d >= depth) {
            ancestors.pop();
        }
        if let Some((_, (parent_start, parent_end), last_child)) = ancestors.last_mut() {
            assert!(
                *parent_start <= start && end <= *parent_end,
                "{start:?}-{end:?} outside its parent {parent_start:?}-{parent_end:?}: {}\n{rendered}",
                context()
            );
            if let Some(previous) = last_child {
                assert!(
                    *previous <= start,
                    "{start:?} before the end of its previous sibling {previous:?}: {}\n{rendered}",
                    context()
                );
            }
            *last_child = Some(end);
        }
        ancestors.push((depth, (start, end), None));
    }
}

/// Returns the span of every error node in `rendered`, whose lines read
/// `ErrorStmt #3 @2:5-2:16`.
fn error_nodes(rendered: &str) -> Vec<(Position, Position)> {
    rendered
        .lines()
        .filter(|line| line.trim_start().starts_with("Error"))
        .map(|line| span(line.split_whitespace().nth(2).unwrap()))
        .collect()
}

/// Checks the invariants that hold for any input, and returns the outcome.
fn check(text: &str, context: &dyn Fn() -> String) -> Outcome {
    let outcome = parse(text);

    // IDs are exactly `0..node_count`, in the order of the rendered lines,
    // which is pre-order.
    let ids: Vec<u32> = outcome
        .rendered
        .split_whitespace()
        .filter_map(|word| word.strip_prefix('#')?.parse().ok())
        .collect();
    let expected: Vec<u32> = (0..outcome.node_count).collect();
    assert_eq!(ids, expected, "{}", context());

    // Every error node has a diagnostic of its own: one that points into
    // the node or at the token that follows it, where recovery found the
    // problem.
    for (start, end) in error_nodes(&outcome.rendered) {
        let next = outcome
            .token_starts
            .iter()
            .copied()
            .find(|&token| token >= end)
            .expect("the end-of-file token follows every node");
        assert!(
            outcome
                .diagnostic_starts
                .iter()
                .any(|&at| start <= at && at <= next),
            "error node {start:?}-{end:?} without a diagnostic: {}\n{}",
            context(),
            outcome.rendered
        );
    }

    // No two parser diagnostics blame the same span (ADR-0029); unclosed
    // delimiters closed at the same token are reported together.
    let mut seen = std::collections::HashSet::new();
    for &span in &outcome.parser_spans {
        assert!(
            seen.insert(span),
            "two diagnostics at {span:?}: {:?}: {}",
            outcome.codes,
            context()
        );
    }

    check_structure(&outcome.rendered, context);

    // Parsing is deterministic.
    let again = parse(text);
    assert_eq!(again.rendered, outcome.rendered, "{}", context());
    assert_eq!(again.codes, outcome.codes, "{}", context());
    outcome
}

/// Fragments that reach the interesting paths of the parser: every kind of
/// token, the tokens of planned syntax, reserved keywords, separators and
/// unbalanced delimiters, characters the lexer rejects, and comments with
/// and without line breaks.
const FRAGMENTS: &[&str] = &[
    " ",
    "\n",
    ";",
    "x",
    "io",
    "f",
    "func",
    "import",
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
    "as",
    "int",
    "0",
    "1_000",
    "0x1F",
    "1.5",
    "\"s\"",
    "'c'",
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    ",",
    ".",
    ":",
    "->",
    "=",
    "+=",
    "<<=",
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
    "**",
    "|>",
    "??",
    "?.",
    "?",
    "..",
    "=>",
    "@",
    "for",
    "match",
    "struct",
    "$",
    "\u{A0}",
    "\u{201C}",
    "// c\n",
    "/* c */",
    "/* c\n */",
];

#[test]
fn random_token_sequences_uphold_invariants() {
    for seed in 1..=5_000u64 {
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
        let text = format!("func f() {{\n{body}\n}}\nfunc g() {{\n}}\n");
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

/// Generates well-formed programs from the grammar.
struct Generator {
    rng: Rng,
}

impl Generator {
    fn name(&mut self) -> String {
        ["a", "b", "count", "x1", "_tmp"][self.rng.below(5)].to_owned()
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
            0 => self.name(),
            1 => ["0", "42", "0xFF", "1_000", "0b101"][self.rng.below(5)].to_owned(),
            2 => ["1.5", "2.0e3", "\"text\"", "'c'", "true", "false", "()"][self.rng.below(7)]
                .to_owned(),
            3 => format!("io.{}", self.name()),
            4 => format!("({})", self.expr(depth - 1)),
            5 => format!(
                "{}{}",
                ["-", "!", "~"][self.rng.below(3)],
                self.expr(depth - 1)
            ),
            6 => format!("{} as int", self.expr(depth - 1)),
            7 => {
                let args: Vec<String> = (0..self.rng.below(3))
                    .map(|_| self.expr(depth - 1))
                    .collect();
                format!("{}({})", self.name(), args.join(", "))
            }
            // Comparisons are non-associative, and every binary operator
            // but `&&` and `||` binds more tightly: the comparison and its
            // operands are parenthesized.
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
            self.rng.below(6)
        } else {
            self.rng.below(9)
        };
        match choice {
            0 => format!("let {} = {}", self.name(), self.expr(2)),
            1 => format!("var {}: int = {}", self.name(), self.expr(2)),
            2 => {
                let op = ["=", "+=", "<<=", "|="][self.rng.below(4)];
                format!("{} {op} {}", self.name(), self.expr(2))
            }
            3 => format!("{}({})", self.name(), self.expr(1)),
            4 => ["return", "break", "continue"][self.rng.below(3)].to_owned(),
            5 => format!("return {}", self.expr(2)),
            6 => format!(
                "if {} {} else if {} {} else {}",
                self.expr(1),
                self.block(depth - 1, indent),
                self.expr(1),
                self.block(depth - 1, indent),
                self.block(depth - 1, indent)
            ),
            7 => format!("while {} {}", self.expr(1), self.block(depth - 1, indent)),
            _ => self.block(depth - 1, indent),
        }
    }

    fn program(&mut self) -> String {
        let mut out = String::from("import std.io\n\n");
        for _ in 0..1 + self.rng.below(3) {
            if self.rng.below(3) == 0 {
                out.push_str(&format!("const {} = {}\n", self.name(), self.expr(3)));
            } else {
                let name = self.name();
                let body = self.block(3, 0);
                out.push_str(&format!("func {name}(n: int, s: string) -> int {body}\n"));
            }
        }
        out
    }
}

/// Characters that the lexer rejects, each as one `Unknown` token.
const UNKNOWN: &[&str] = &["$", "#", "\u{A0}", "\u{201C}"];

/// A character the lexer rejects, inserted before any token of a valid
/// program, is the only problem reported: the parser blames neither it nor
/// what follows it (ADR-0029).
#[test]
fn an_unknown_character_before_any_token_is_reported_once() {
    for seed in 1..=400u64 {
        let mut generator = Generator {
            rng: Rng::new(seed, 0x6A09_E667_F3BC_C909),
        };
        let text = generator.program();
        let mut map = SourceMap::new();
        let file = map.add("t.pgr", &text).unwrap();
        let tokens = pinguer_lexer::tokenize(file, &text, &mut Diagnostics::new());
        let at = tokens[generator.rng.below(tokens.len())].span.start as usize;
        let unknown = generator.rng.pick(UNKNOWN);
        let edited = format!("{} {unknown} {}", &text[..at], &text[at..]);
        let outcome = check(&edited, &|| format!("seed {seed}: {edited:?}"));
        assert_eq!(outcome.codes, ["P1001"], "seed {seed}: {edited:?}");
    }
}

/// Expression statements that are not calls, nested in blocks and cut off
/// at every character, so that the diagnostic about the statement and the
/// delimiters left open at the end of the file meet at one token.
#[test]
fn truncated_invalid_statements_uphold_invariants() {
    for seed in 1..=150u64 {
        let mut generator = Generator {
            rng: Rng::new(seed, 0xBB67_AE85_84CA_A73B),
        };
        let operator = generator.rng.pick(&["-", "!", "~", "a + ", "x as int * "]);
        let call = format!("{}({})", generator.name(), generator.expr(2));
        let text = format!("func f() {{\n    if x {{\n        {operator}{call}\n    }}\n}}\n");
        for end in (0..=text.len()).filter(|&end| text.is_char_boundary(end)) {
            let cut = &text[..end];
            check(cut, &|| format!("seed {seed}: {cut:?}"));
        }
    }
}

#[test]
fn generated_programs_parse_without_diagnostics() {
    for seed in 1..=2_000u64 {
        let mut generator = Generator {
            rng: Rng::new(seed, 0xA24B_AED4_963E_E407),
        };
        let text = generator.program();
        let outcome = check(&text, &|| format!("seed {seed}:\n{text}"));
        assert!(
            outcome.codes.is_empty(),
            "seed {seed}: {:?}\n{text}",
            outcome.codes
        );
        assert!(!outcome.rendered.contains("Error"), "seed {seed}:\n{text}");
    }
}
