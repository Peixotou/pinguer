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

/// Lexes, parses and analyses `text`, which must be free of lexical and
/// syntax errors.
fn check(text: &str) -> Checked {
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
        assert_eq!(checked.analysis.symbols().len(), 3);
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
                ("B", SymbolKind::Const)
            ]
        );
    }

    #[test]
    fn each_declaring_item_records_its_symbol() {
        let checked = check("func f() {\n}\nconst X = 1");
        for item in &checked.tree.items {
            let id = checked.analysis.symbol_of(item.id).unwrap();
            let symbol = checked.analysis.symbol(id);
            assert_eq!(symbol.node, item.id);
        }
        let x = &checked.analysis.symbols()[1];
        assert_eq!(&*x.name, "X");
        assert_eq!(x.span.range(), 19..20);
    }
}
