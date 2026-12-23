//! Parse independent CST components to bound alternative growth in semantic tests.
use super::{ast, cst, grammar};
pub fn syntax(source: &str) -> ast::SourceFile {
    fn parse(root: &str, text: &str) -> cst::Node {
        let mut grammar = grammar::Parser::new(include_str!("../../src/corbo.ebnf"));
        grammar.parse().unwrap();
        let mut input = cst::consumer::Source::new(text);
        cst::consumer::Parser::new(grammar.grammar, &mut input)
            .parse_production(root)
            .unwrap_or_else(|error| panic!("{root}: {text}: {error:?}"))
    }
    let tree = if source.starts_with("const ") {
        parse("const_definition", source)
    } else if source.starts_with("struct ") || source.contains(")struct ") {
        parse("struct_definition", source)
    } else if source.starts_with("enum ") || source.contains(")enum ") {
        parse("enum_definition", source)
    } else {
        let at = source.find('{').unwrap();
        let header_text = &source[..at];
        let function_start = header_text.find("fn ").unwrap();
        let open = function_start + header_text[function_start..].find('(').unwrap();
        let mut depth = 0;
        let close = header_text
            .char_indices()
            .skip_while(|(i, _)| *i < open)
            .find_map(|(i, c)| {
                if c == '(' {
                    depth += 1;
                } else if c == ')' {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                None
            })
            .unwrap();
        let parameters = &header_text[open + 1..close];
        let header = if !parameters.is_empty() {
            let template = format!("{}{}", &header_text[..open + 1], &header_text[close..]);
            let header = parse("function_header_definition", &template);
            let mut params = vec![];
            let mut pieces = vec![];
            let mut level = 0;
            let mut start = 0;
            for (i, c) in parameters.char_indices() {
                match c {
                    '(' | '[' | '<' | '{' => level += 1,
                    ')' | ']' | '>' | '}' => level -= 1,
                    ',' if level == 0 => {
                        pieces.push(&parameters[start..i]);
                        start = i + 1;
                    }
                    _ => {}
                }
            }
            pieces.push(&parameters[start..]);
            for parameter in pieces {
                if !params.is_empty() {
                    params.push(parse("COMMA", ","));
                }
                params.push(parse("METHOD_IDENTIFIER_PARAM", parameter));
            }
            let children = header
                .children()
                .iter()
                .map(|n| {
                    if n.production_name() == "FUNCTION_PARAMS" {
                        cst::Node::from_tree("FUNCTION_PARAMS", params.clone(), n.span())
                    } else {
                        n.clone()
                    }
                })
                .collect();
            cst::Node::from_tree("function_header_definition", children, header.span())
        } else {
            parse("function_header_definition", header_text)
        };
        let body = parse("bloc", &source[at..]);
        let span = header.span();
        cst::Node::from_tree("function_definition", vec![header, body], span)
    };
    ast::SourceFile {
        items: vec![ast::Builder::new().item(&tree).unwrap()],
        syntax: tree.clone(),
        node_id: None,
        scope_id: None,
        span: tree.span(),
    }
}
