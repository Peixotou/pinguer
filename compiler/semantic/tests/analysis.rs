//! Behavioural tests for the semantic analysis, one module per area of the
//! specification.

use pinguer_diagnostics::Diagnostics;
use pinguer_semantic::{Analysis, SymbolKind};
use pinguer_source::SourceMap;

/// The result of analysing one source text.
struct Checked {
    tree: pinguer_ast::File,
    analysis: Analysis,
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
    let analysis = pinguer_semantic::analyze(&tree);
    Checked { tree, analysis }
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
