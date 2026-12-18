use super::*;

fn grammar(text: &str) -> Grammar {
    let mut parser = grammar::Parser::new(text);
    parser.parse().unwrap();
    parser.grammar
}

fn parse(definition: &str, input: &str) -> Result<cst::Node, ParseError> {
    let mut source = Source::new(input);
    Parser::new(grammar(definition), &mut source).parse()
}

fn text(node: &cst::Node) -> String {
    match node {
        cst::Node::Char(node) => node.value.to_string(),
        cst::Node::Word(node) => node.value.clone(),
        cst::Node::Tree(node) => node.subtrees.iter().map(text).collect(),
    }
}

fn names(node: &cst::Node) -> Vec<&str> {
    match node {
        cst::Node::Char(node) => vec![&node.production_name],
        cst::Node::Word(node) => vec![&node.production_name],
        cst::Node::Tree(node) => std::iter::once(node.production_name.as_str())
            .chain(node.subtrees.iter().flat_map(names))
            .collect(),
    }
}

#[test]
fn wires_char_word_assembly_and_syntax_stages() {
    let definition = r#"
        LET = "let"; END = ";";
        LETTER = "a" | "b"; NAME = LETTER, {LETTER};
        HEADER = LET, NAME; declaration = HEADER, END;
        source_file = {declaration};
    "#;
    let node = parse(definition, "let ab;let ba;").unwrap();
    assert_eq!(text(&node), "let ab;let ba;");
    let names = names(&node);
    for expected in [
        "source_file",
        "declaration",
        "HEADER",
        "LET",
        "NAME",
        "LETTER",
        "END",
    ] {
        assert!(names.contains(&expected), "missing {expected}: {node:#?}");
    }
}

#[test]
fn keeps_overlapping_lower_stage_productions_until_context_selects_one() {
    let definition = r#"LETTER = "a" | "b"; ANY = ? any unicode character ?;
        NAME = LETTER, {LETTER}; source_file = NAME;"#;
    let node = parse(definition, "ab").unwrap();
    assert_eq!(text(&node), "ab");
    assert!(names(&node).contains(&"NAME"));
    assert!(!names(&node).contains(&"ANY"));
}

#[test]
fn preserves_original_characters_when_a_keyword_prefix_is_part_of_a_name() {
    let definition = r#"LET = "let"; LETTER = "l" | "e" | "t" | "x";
        NAME = LETTER, {LETTER}; source_file = NAME;"#;
    assert_eq!(text(&parse(definition, "letx").unwrap()), "letx");
}

#[test]
fn handles_single_character_aliases_without_selecting_one_arbitrarily() {
    let node = parse(r#"FIRST = "/"; SECOND = "/"; source_file = SECOND;"#, "/").unwrap();
    assert!(names(&node).contains(&"SECOND"));
    assert!(!names(&node).contains(&"FIRST"));
}

#[test]
fn handles_word_aliases_and_inline_word_terminals() {
    let node = parse(
        r#"FIRST = "word"; SECOND = "word"; source_file = SECOND;"#,
        "word",
    )
    .unwrap();
    assert!(names(&node).contains(&"SECOND"));
    assert_eq!(
        text(&parse(r#"source_file = "hello", "world";"#, "hello world").unwrap()),
        "hello world"
    );
}

#[test]
fn finalizes_optional_and_repeated_constructions_at_eof() {
    for (definition, input) in [
        (r#"A = "a"; B = "b"; source_file = [A], B;"#, "b"),
        (r#"A = "a"; B = "b"; source_file = {A}, B;"#, "aab"),
        (r#"A = "a"; source_file = {A};"#, "aaa"),
        (r#"A = "a"; source_file = [A];"#, ""),
    ] {
        assert_eq!(text(&parse(definition, input).unwrap()), input);
    }
}

#[test]
fn named_nullable_productions_and_repetition_terminate() {
    for definition in [
        r#"EMPTY = ; A = "a"; source_file = EMPTY, EMPTY, A;"#,
        r#"EMPTY = ; A = "a"; source_file = {EMPTY}, A;"#,
    ] {
        assert_eq!(text(&parse(definition, "a").unwrap()), "a");
    }
}

#[test]
fn recursive_syntax_keeps_the_nested_cst() {
    let definition = r#"OPEN = "("; CLOSE = ")"; A = "a";
        block = OPEN, {block | A}, CLOSE; source_file = block;"#;
    let node = parse(definition, "(a(a))").unwrap();
    assert_eq!(text(&node), "(a(a))");
    assert_eq!(
        names(&node).iter().filter(|name| **name == "block").count(),
        2
    );
}

#[test]
fn rejects_truncated_and_unrecognized_input_instead_of_returning_a_partial_tree() {
    let definition = r#"A = "a"; B = "b"; source_file = A, B;"#;
    for input in ["a", "abx", "x", ""] {
        assert!(
            matches!(
                parse(definition, input),
                Err(ParseError::UnexpectedInput { .. })
            ),
            "{input}"
        );
    }
}

#[test]
fn rejects_ambiguity_at_the_root() {
    let definition = r#"A = "a"; FIRST = A; SECOND = A; source_file = FIRST | SECOND;"#;
    assert!(matches!(
        parse(definition, "a"),
        Err(ParseError::Ambiguous { .. })
    ));
}

#[test]
fn commits_successful_input_and_keeps_failed_input_replayable() {
    let definition = r#"A = "a"; source_file = A;"#;
    let mut source = Source::new("a");
    assert!(
        Parser::new(grammar(definition), &mut source)
            .parse()
            .is_ok()
    );
    assert_eq!((source.position(), source.committed()), (1, 1));
    assert!(source.buffered().is_empty());
    let mut source = Source::new("ax");
    assert!(
        Parser::new(grammar(definition), &mut source)
            .parse()
            .is_err()
    );
    assert_eq!((source.position(), source.committed()), (0, 0));
    assert_eq!(source.get_next_char().unwrap().value, 'a');
    assert_eq!(source.get_next_char().unwrap().value, 'x');
}

#[test]
fn preserves_whitespace_and_comments_without_merging_separate_identifiers() {
    let definition = r#"LETTER = "a" | "b"; NAME = LETTER, {LETTER}; source_file = {NAME};"#;
    let input = "  ab // ignored syntax, retained CST\n ba  ";
    let node = parse(definition, input).unwrap();
    assert_eq!(text(&node), input);
    assert_eq!(node_bound(&node), (0, input.chars().count()));
    assert_eq!(
        names(&node).iter().filter(|name| **name == "NAME").count(),
        2
    );
    assert!(
        parse(
            r#"LETTER = "a" | "b"; NAME = LETTER, {LETTER}; source_file = NAME;"#,
            "a b"
        )
        .is_err()
    );
}

#[test]
fn unicode_offsets_remain_character_offsets() {
    let node = parse(
        r#"LETTER = "é" | "🦀"; NAME = LETTER, {LETTER}; source_file = NAME;"#,
        "é🦀",
    )
    .unwrap();
    assert_eq!(text(&node), "é🦀");
    assert_eq!(node_bound(&node), (0, 2));
}

#[test]
fn exposes_named_entrypoints_and_reports_invalid_grammar() {
    let mut source = Source::new("a");
    let mut parser = Parser::new(grammar(r#"VALUE = "a";"#), &mut source);
    assert_eq!(
        parser.parse(),
        Err(ParseError::MissingProduction("source_file".into()))
    );
    assert_eq!(text(&parser.parse_production("VALUE").unwrap()), "a");
    assert_eq!(
        parse("source_file = MISSING;", ""),
        Err(ParseError::MissingProduction("MISSING".into()))
    );
    assert_eq!(
        parse("source_file = ? unknown ?;", ""),
        Err(ParseError::UnsupportedProduction("source_file".into()))
    );
}

#[test]
fn production_cycles_do_not_create_infinite_cst_wrappers() {
    let definition = r#"A = "a"; FIRST = SECOND | A; SECOND = FIRST; source_file = FIRST;"#;
    assert_eq!(text(&parse(definition, "a").unwrap()), "a");
}

#[test]
fn parses_an_import_with_the_repository_grammar() {
    let node = parse(include_str!("../../corbo.ebnf"), "use foo;").unwrap();
    assert_eq!(text(&node), "use foo;");
    assert!(names(&node).contains(&"import"));
}

#[test]
fn parses_functions_and_nested_blocks_with_the_repository_grammar() {
    for input in [
        "fn main() {}",
        "fn main() { return; }",
        "fn main() { loop { break; } }",
    ] {
        let node = parse(include_str!("../../corbo.ebnf"), input).unwrap();
        assert_eq!(text(&node), input);
        assert!(names(&node).contains(&"function_definition"));
    }
}

#[test]
fn quoted_text_keeps_spaces_escaped_quotes_and_comment_markers() {
    let definition = r#"
        QUOTE = '"'; ESCAPE = ? U+005C ?; ANY = ? any unicode character ?;
        STRING = QUOTE, { ANY - (QUOTE | ESCAPE) | ESCAPE, (QUOTE | ESCAPE | "n") }, QUOTE;
        source_file = STRING;
    "#;
    for input in [r#""hello world""#, r#""a // b""#, r#""a\"b""#] {
        assert_eq!(text(&parse(definition, input).unwrap()), input);
    }
    for input in [r#""unterminated"#, r#""a""b""#, r#""invalid\x""#] {
        assert!(parse(definition, input).is_err(), "{input}");
    }
}

#[test]
fn errors_report_the_unmatched_character_or_eof_and_keep_absolute_offsets() {
    let definition = r#"A = "a"; B = "b"; source_file = A, B;"#;
    assert_eq!(
        parse(definition, "a"),
        Err(ParseError::UnexpectedInput { start: 1, end: 1 })
    );
    assert_eq!(
        parse(definition, "abx"),
        Err(ParseError::UnexpectedInput { start: 2, end: 3 })
    );
    let mut source = Source::new("xa");
    source.get_next_char().unwrap();
    source.commit(1).unwrap();
    let node = Parser::new(grammar(r#"A = "a"; source_file = A;"#), &mut source)
        .parse()
        .unwrap();
    assert_eq!(node_bound(&node), (1, 2));
}

#[test]
fn a_short_word_checkpoint_cannot_absorb_its_unaccepted_lookahead() {
    let definition = r#"SHORT = "ab"; LONG = "abcd"; EMPTY = ; source_file = SHORT, EMPTY;"#;
    assert!(parse(definition, "abcx").is_err());
    assert_eq!(text(&parse(definition, "ab").unwrap()), "ab");
}

#[test]
fn preserves_comments_only_files_and_root_source_metadata() {
    let input = " // a comment\n\n";
    let node = parse("source_file = ;", input).unwrap();
    assert_eq!(text(&node), input);
    let cst::Node::Tree(root) = node else {
        unreachable!()
    };
    assert_eq!(
        (root.start, root.end, root.line, root.column),
        (0, input.chars().count(), 1, 1)
    );
}

#[test]
fn nullable_alternatives_leave_a_required_final_character_for_the_next_element() {
    let definition =
        r#"LETTER = "a" | "b"; NAME = LETTER, [{LETTER}, LETTER]; source_file = NAME;"#;
    for input in ["a", "ab", "aba", "abab"] {
        assert_eq!(text(&parse(definition, input).unwrap()), input);
    }
}

#[test]
fn parses_function_parameters_with_the_repository_grammar() {
    let input = "fn foo(value: u8) { return; }";
    let node = parse(include_str!("../../corbo.ebnf"), input).unwrap();
    assert_eq!(text(&node), input);
    assert!(names(&node).contains(&"METHOD_IDENTIFIER_PARAM"));
}

#[test]
fn partial_parameter_followed_by_another_parameter_preserves_the_full_cst() {
    let input = "fn update(data:Data{a,c},other:i64){data.a+=other;data.c+=other;other+=1;}";
    let node = parse(include_str!("../../corbo.ebnf"), input).unwrap();
    assert_eq!(text(&node), input);
    let productions = names(&node);
    assert!(productions.contains(&"PARTIAL_TYPE"));
    assert_eq!(
        productions
            .iter()
            .filter(|name| **name == "METHOD_IDENTIFIER_PARAM")
            .count(),
        2
    );
}

#[test]
fn named_lookahead_closes_optional_prefix_without_feeding_an_unrelated_tree() {
    let definition = r#"A="a";B="b";C="c";prefix=A,[B];source_file=prefix,C;"#;
    for input in ["ac", "abc"] {
        assert_eq!(text(&parse(definition, input).unwrap()), input);
    }
}

#[test]
fn chained_component_operands_remain_available_after_additive_operators() {
    let input = "fn main()i64{return data.left.a+data.left.b+data.right.a+data.right.b;}";
    assert_eq!(
        text(&parse(include_str!("../../corbo.ebnf"), input).unwrap()),
        input
    );
}

#[test]
fn repetition_with_nullable_suffix_schedules_the_next_occurrence() {
    let definition = r#"A = "a"; B = "b"; END = ";";
        source_file = { A, [B] }, END;"#;
    for input in ["aa;", "aba;", "aab;", "abab;"] {
        assert_eq!(text(&parse(definition, input).unwrap()), input);
    }
}
