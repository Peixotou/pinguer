//! The front-end pipeline of the driver.

use pinguer_diagnostics::{Diagnostic, Diagnostics};
use pinguer_source::SourceMap;

/// Runs the driver's front end on `text`, with the CLI's diagnostic limit.
fn run(text: &str) -> (pinguer_driver::Frontend, Diagnostics) {
    let mut map = SourceMap::new();
    let file = map.add("test.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::with_limit(100);
    let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    (frontend, diagnostics)
}

fn codes(diagnostics: &Diagnostics) -> Vec<String> {
    diagnostics
        .iter()
        .map(|d| d.code.map_or_else(String::new, |code| code.to_string()))
        .collect()
}

/// The diagnostics of the stages run one by one, as the CLI ran them.
fn by_hand(text: &str) -> Vec<Diagnostic> {
    let mut map = SourceMap::new();
    let file = map.add("test.pgr", text).unwrap();
    let mut diagnostics = Diagnostics::with_limit(100);
    let tokens = pinguer_lexer::tokenize(file, text, &mut diagnostics);
    let tree = pinguer_parser::parse(file, text, tokens, &mut diagnostics);
    if !diagnostics.has_errors() {
        let _ = pinguer_semantic::analyze(&tree, &mut diagnostics);
    }
    diagnostics.into_vec()
}

fn examples() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    ["hello.pgr", "fibonacci.pgr"]
        .iter()
        .map(|name| std::fs::read_to_string(dir.join(name)).unwrap())
        .collect()
}

#[test]
fn a_valid_program_is_handed_on() {
    for text in examples() {
        let (frontend, diagnostics) = run(&text);
        assert!(diagnostics.is_empty(), "{:?}", diagnostics.as_slice());
        assert!(!frontend.has_errors());
        let program = frontend.program().expect("a valid program");
        let main = program.analysis().symbol(program.entry());
        assert_eq!(&*main.name, "main");
        assert_eq!(program.tree().node_count, frontend.tree().node_count);
    }
}

#[test]
fn a_checked_program_lowers_to_valid_pir() {
    for text in examples() {
        let mut map = SourceMap::new();
        let file = map.add("test.pgr", text).unwrap();
        let mut diagnostics = Diagnostics::with_limit(100);
        let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
        let program = frontend.program().expect("a valid program");
        assert_eq!(program.file(), file);
        let pir = program.lower(&map);
        if let Err(invalid) = pinguer_ir::validate(&pir) {
            panic!("{invalid}\n{pir}");
        }
        assert_eq!(&*pir.file, "test.pgr");
        let main = pir.function(pir.main).expect("the entry point");
        assert_eq!(&*main.name, "main");
    }
}

#[test]
fn a_checked_program_generates_a_module_for_every_target() {
    for text in examples() {
        let mut map = SourceMap::new();
        let file = map.add("test.pgr", text).unwrap();
        let mut diagnostics = Diagnostics::with_limit(100);
        let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
        let program = frontend.program().expect("a valid program");
        for target in pinguer_driver::Target::ALL {
            let module = program.llvm(&map, target);
            let triple = format!(
                "target triple = \"{}\"
",
                target.triple()
            );
            assert!(module.contains(&triple), "{module}");
            assert!(module.contains(
                "source_filename = \"test.pgr\"
"
            ));
            assert!(module.contains(
                "
define i32 @main() #1 {
"
            ));
        }
    }
}

#[test]
fn semantic_analysis_runs_only_without_lexical_or_syntax_errors() {
    for text in [
        "func main() {\n    let s = \"unclosed\n}\n",
        "func main() {\n    let = 1\n    let x: bool = 1\n}\n",
        "func main() {\n    $\n}\n",
    ] {
        let (frontend, diagnostics) = run(text);
        assert!(frontend.analysis().is_none(), "{text:?}");
        assert!(frontend.program().is_none(), "{text:?}");
        assert!(
            codes(&diagnostics)
                .iter()
                .all(|code| code.starts_with("P1") || code.starts_with("P2")),
            "{text:?}: {:?}",
            codes(&diagnostics)
        );
    }
}

#[test]
fn a_program_with_semantic_errors_is_not_handed_on() {
    for (text, code) in [
        ("func main() {\n    let x: bool = 1\n}\n", "P4001"),
        ("func f() {\n}\n", "P3009"),
        ("func main() {\n    let x: i8 = 127 + 1\n}\n", "P4020"),
    ] {
        let (frontend, diagnostics) = run(text);
        assert!(frontend.analysis().is_some(), "{text:?}");
        assert!(frontend.has_errors(), "{text:?}");
        assert!(frontend.program().is_none(), "{text:?}");
        assert_eq!(codes(&diagnostics), [code]);
    }
}

#[test]
fn diagnostics_are_those_of_the_stages_in_order() {
    let mut texts = examples();
    texts.extend(
        [
            "func main() {\n    let x: bool = 1\n    io.println(y)\n}\n",
            "func main() {\n    let = 1\n}\nconst X = (\n",
            "import std.io\nconst A = B\nconst B = A\nfunc main() {\n    io.println(A)\n}\n",
            "",
        ]
        .map(str::to_owned),
    );
    for text in texts {
        let (_, diagnostics) = run(&text);
        assert_eq!(diagnostics.into_vec(), by_hand(&text), "{text:?}");
    }
}

#[test]
fn the_diagnostic_limit_applies_and_errors_are_counted() {
    let text = format!("func main() {{\n{}}}\n", "    missing()\n".repeat(1_000));
    let (frontend, diagnostics) = run(&text);
    assert_eq!(diagnostics.len(), 100);
    assert_eq!(diagnostics.error_count(), 1_000);
    assert!(frontend.has_errors());
    assert!(frontend.program().is_none());
}

#[test]
fn errors_reported_before_the_front_end_do_not_count() {
    let mut map = SourceMap::new();
    let file = map.add("test.pgr", "func main() {\n}\n").unwrap();
    let mut diagnostics = Diagnostics::new();
    diagnostics.push(Diagnostic::error("an earlier problem"));
    let frontend = pinguer_driver::frontend(&map, file, &mut diagnostics);
    assert!(frontend.analysis().is_some());
    assert!(frontend.program().is_some());
}
