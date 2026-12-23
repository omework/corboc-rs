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

#[test]
fn native_bodies_preserve_opaque_text_operands_comments_and_raw_strings() {
    let input = r###"fn main(){unchecked {
        @c(includes={"stdint.h"}) { int x = 1; /* } ${ignored} */ ${value} = x; }
        @c++ { auto s = R"tag({ " } ${ignored} )tag"; // } ${ignored}
            if (s[0]) { ${value} += 1'000; } }
        @asm { mov x0, ${address}
            nop }
    }}"###;
    let node = parse(include_str!("../../corbo.ebnf"), input).unwrap();
    assert_eq!(text(&node), input);
    let names = names(&node);
    assert_eq!(
        names.iter().filter(|n| **n == "native_instruction").count(),
        3
    );
    assert_eq!(
        names.iter().filter(|n| **n == "__native_operand").count(),
        3
    );
}

#[test]
fn invalid_native_bodies_report_the_original_source_and_remain_replayable() {
    let definition = include_str!("../../corbo.ebnf");
    for input in [
        "fn main(){unchecked{@c++ { /* unclosed }}",
        "fn main(){unchecked{@c { ${} }}}",
        "fn main(){unchecked{@asm { nop",
    ] {
        let mut source = Source::new(input);
        assert!(matches!(
            Parser::new(grammar(definition), &mut source).parse(),
            Err(ParseError::NativeSyntax { .. })
        ));
        assert_eq!(source.position(), 0);
    }
}

#[test]
fn native_markers_in_corbo_strings_and_comments_are_not_foreign_bodies() {
    let input = "fn main(){let text=\"@c++ { ${literal} }\";// @asm { broken\n}";
    let node = parse(include_str!("../../corbo.ebnf"), input).unwrap();
    assert_eq!(text(&node), input);
    assert!(!names(&node).contains(&"native_instruction"));
}

#[test]
fn exact_quoted_terminals_survive_without_seeding_words_inside_literals() {
    let input = "#(if: target.os == \"linux\" || target.os == \"macos\") fn platform()i64{return 42;} #(endif)";
    assert_eq!(
        text(&parse(include_str!("../../corbo.ebnf"), input).unwrap()),
        input
    );
    assert_eq!(
        text(&parse(r#"source_file='"linux"';"#, "\"linux\"").unwrap()),
        "\"linux\""
    );
}

#[test]
fn constant_paths_with_underscores_share_the_expression_chain_without_overlap() {
    for input in [
        "fn value()i64{return TOP_LEVEL;}",
        "fn value()i64{return Flags::FLAG_A;}",
        "fn value()i64{return Flags::B;}",
        "pub const TOP_LEVEL:i64=3;struct Flags{pub const FLAG_A:i64=1;pub const B:i64=2;}fn value()i64{return TOP_LEVEL+(Flags::FLAG_A|Flags::B);}",
    ] {
        let node = parse(include_str!("../../corbo.ebnf"), input)
            .unwrap_or_else(|e| panic!("{input}: {e:?}"));
        assert!(names(&node).contains(&"reference_expression"));
        assert_eq!(text(&node), input);
    }
}

#[test]
fn unit_spellings_and_tuple_returns_have_unique_syntax() {
    for input in [
        "fn unit()(){return ();}fn main(){let value:()=unit();}",
        "fn pair()(i64,u64){let status:i64=0;let ticks:u64=42;return (status,ticks);}",
        "fn main(){let bytes=()::SIZE;let alignment=()::ALIGN;}",
    ] {
        assert_eq!(
            text(&parse(include_str!("../../corbo.ebnf"), input).unwrap()),
            input
        );
    }
    for input in [
        "fn return(){}",
        "fn main(){let break=1;}",
        "fn main(){let continue=1;}",
    ] {
        assert!(
            parse(include_str!("../../corbo.ebnf"), input).is_err(),
            "{input}"
        );
    }
}

#[test]
fn long_parameter_names_and_generic_calls_do_not_accumulate_unrelated_characters() {
    let input = "use std::Error;struct Reason{}struct Unused{}#(type:T)fn wrap(reason:retain T,cause:retain Error)Error{return Error::new(reason,cause);}fn f(reason:retain Reason,cause:retain Error)Error{return wrap<Reason>(reason,cause);}";
    assert_eq!(
        text(&parse(include_str!("../../corbo.ebnf"), input).unwrap()),
        input
    );
}

#[test]
fn parses_the_complete_std_ipv4_source_with_native_bodies() {
    let input = include_str!("../../../stdlib/src/net/ipv4/address.crb");
    let node = parse(include_str!("../../corbo.ebnf"), input).unwrap();
    assert_eq!(text(&node), input);
    assert!(names(&node).contains(&"native_instruction"));
}

#[test]
fn primitive_scheduling_preserves_nullable_suffixes_and_rejects_skipped_input() {
    for (definition, valid, invalid) in [
        (
            r#"A="a"; item=A; params=[item]; source_file=params,"x";"#,
            "ax",
            "abx",
        ),
        (
            r#"A="a"; item=A; params={item}; source_file=params,"x";"#,
            "aax",
            "aabx",
        ),
        (r#"A="a"; item=A; source_file=[item],"x";"#, "x", "bx"),
        (r#"A="a"; item=A; source_file=(item|"b"),"x";"#, "bx", "bcx"),
    ] {
        assert_eq!(text(&parse(definition, valid).unwrap()), valid);
        assert!(
            parse(definition, invalid).is_err(),
            "{definition}: {invalid}"
        );
    }
}

#[test]
fn shared_definition_resumes_every_caller_at_its_own_return_state() {
    let grammar = grammar(
        r#"
        A="a"; B="b"; C="c"; leaf=A;
        left=leaf,B; right=leaf,C; source_file=left|right;
    "#,
    );
    let parser = CompiledParser::new(&grammar, "source_file").unwrap();
    // An intervening failure must not retain waiters from another source.
    for (input, expected) in [("ab", "left"), ("ax", ""), ("ac", "right"), ("ab", "left")] {
        let mut source = Source::new(input);
        let result = parser.parse(&mut source);
        if expected.is_empty() {
            assert_eq!(
                result,
                Err(ParseError::UnexpectedInput { start: 1, end: 2 })
            );
            assert_eq!(source.position(), 0);
        } else {
            let node = result.unwrap();
            assert!(names(&node).contains(&expected));
            assert_eq!(text(&node), input);
            assert_eq!(source.committed(), input.len());
        }
    }
}

#[test]
fn accepting_graph_states_can_continue_and_reenter_left_recursion() {
    let def = r#"A="a"; PLUS="+"; expr=(expr,PLUS,A)|A; source_file=expr;"#;
    let node = parse(def, "a+a+a").unwrap();
    assert_eq!(names(&node).iter().filter(|n| **n == "expr").count(), 3);
    assert_eq!(text(&node), "a+a+a");
    assert_eq!(
        parse(def, "a+"),
        Err(ParseError::UnexpectedInput { start: 2, end: 2 })
    );
}

#[test]
fn repeated_arms_cannot_switch_alternatives_and_nullable_iterations_make_progress() {
    let def = r#"A="a"; B="b"; C="c"; source_file=({[A]}|B),C;"#;
    for input in ["c", "ac", "aaaaac", "bc"] {
        assert_eq!(text(&parse(def, input).unwrap()), input);
    }
    assert!(parse(def, "abc").is_err());
    let named = r#"EMPTY=; A="a"; source_file={EMPTY},EMPTY,A;"#;
    let node = parse(named, "a").unwrap();
    assert_eq!(names(&node).iter().filter(|n| **n == "EMPTY").count(), 1);
}

#[test]
fn exclusion_is_scoped_to_its_factor_inside_an_enclosing_loop() {
    let def = r#"A="a"; B="b"; C="c"; source_file=C,{((A,[B])-A),C};"#;
    assert_eq!(text(&parse(def, "cabcabc").unwrap()), "cabcabc");
    assert!(parse(def, "cabcac").is_err());
}

#[test]
fn shared_graph_prefixes_distinguish_cst_identity_from_derivation_count() {
    let def = r#"A="a"; B="b"; source_file=(A,[B]) | (A,B);"#;
    assert_eq!(text(&parse(def, "ab").unwrap()), "ab");
    let def = r#"A="a"; B="b"; left=A; right=A; source_file=(left,B)|(right,B);"#;
    assert!(matches!(
        parse(def, "ab"),
        Err(ParseError::Ambiguous { .. })
    ));
}

#[test]
fn unreachable_invalid_definitions_do_not_poison_a_named_root() {
    let mut source = Source::new("x");
    let mut parser = Parser::new(
        grammar(r#"X="x"; valid=X; invalid=X|? unsupported ?;"#),
        &mut source,
    );
    assert_eq!(
        parser.parse_production("invalid"),
        Err(ParseError::UnsupportedProduction("invalid".into()))
    );
    assert_eq!(text(&parser.parse_production("valid").unwrap()), "x");
}
