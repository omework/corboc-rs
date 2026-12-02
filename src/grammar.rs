use std::{char, collections::HashMap};

#[derive(Clone)]
pub struct ProductionRef {
    pub name: String,
    pub optional: bool,
}

pub struct Production {
    pub name: String,
    pub children: Vec<Node>,
}

impl Production {
    pub fn named(name: &str) -> Self {
        Self {
            name: String::from(name),
            children: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Comma,
    Minus,
    Pipe,
    Empty,
    Except(Vec<Node>, Vec<Node>),
    Terminal(String),
    ProductionName(String),
    OneOf(Vec<Node>),
    Optional(Vec<Node>),
    Group(Vec<Node>),
    Repeated(Vec<Node>),
    SpecialSequence(String),
    Sequence(Vec<Node>),
}

pub struct Grammar {
    pub productions: HashMap<String, Production>,
}

impl Grammar {
    fn add_production(&mut self, p: Production) -> Result<(), Error> {
        if self.productions.contains_key(&p.name) {
            return Err(Error::Malformed);
        }
        self.productions.insert(p.name.clone(), p);
        Ok(())
    }
}

#[derive(Debug)]
pub enum Error {
    Malformed,
}

pub struct Parser {
    grammar: Grammar,
    cursor: usize,
    source: String,
}

impl Parser {
    const TEXT_WRAP_CHARS: [char; 3] = ['"', '\'', '?'];

    pub fn new(source: &str) -> Self {
        Self {
            grammar: Grammar {
                productions: HashMap::new(),
            },
            source: String::from(source),
            cursor: 0,
        }
    }

    pub fn parse(&mut self) -> Result<(), Error> {
        self.consume_source()
    }

    fn skip_whitespaces(&mut self) -> Result<(), Error> {
        loop {
            while let Some(c) = self.peek() {
                if !c.is_ascii_whitespace() {
                    break;
                }
                _ = self.consume_next_char();
            }

            if !self.skip_comments()? {
                break;
            }
        }
        Ok(())
    }

    fn skip_comments(&mut self) -> Result<bool, Error> {
        let source_len = self.source.bytes().len();
        if self.cursor == source_len {
            return Ok(false);
        }
        let cursor = self.cursor;
        while Some('(') == self.peek() && Some('*') == self.peek_at(1) {
            self.consume_comments()?;
        }
        Ok(cursor != self.cursor)
    }

    fn consume_next_char(&mut self) -> Option<char> {
        if let Some(c) = self.source[self.cursor..].chars().next() {
            self.cursor += c.len_utf8();
            return Some(c);
        }
        None
    }

    fn peek(&mut self) -> Option<char> {
        let source_len = self.source.bytes().len();
        if self.cursor == source_len {
            return None;
        }

        if let Some(c) = self.source[self.cursor..].chars().next() {
            return Some(c);
        }
        None
    }

    fn peek_at(&mut self, offset: usize) -> Option<char> {
        let source_len = self.source.bytes().len();
        if self.cursor == source_len {
            print!("cursor={}, source_len={}", self.cursor, source_len);
            return None;
        }
        if let Some(c) = self.source[self.cursor + offset..].chars().next() {
            return Some(c);
        }
        None
    }

    fn consume_next_non_whitespace(&mut self) -> Result<Option<char>, Error> {
        self.skip_whitespaces()?;
        Ok(self.consume_next_char())
    }

    fn peek_non_whitespace(&mut self) -> Result<Option<char>, Error> {
        self.skip_whitespaces()?;
        Ok(self.peek())
    }

    fn consume_text_opening(&mut self) -> Result<Option<char>, Error> {
        if let Some(opening) = self.peek_non_whitespace()? {
            for wrap_opening in Self::TEXT_WRAP_CHARS {
                if wrap_opening == opening {
                    self.consume_next_char();
                    return Ok(Some(wrap_opening));
                }
            }
        }
        Ok(None)
    }

    fn consume_source(&mut self) -> Result<(), Error> {
        loop {
            if self.peek_non_whitespace()?.is_none() {
                break;
            }

            let name = self.consume_production_name()?;
            let mut production = Production::named(&name);

            if self.consume_next_non_whitespace()? != Some('=') {
                return Err(Error::Malformed);
            }

            let nodes = self.consume_production_values(';')?;
            production.children = vec![Self::normalize_nodes(nodes)?];

            if !self.consume_next_char().map(|x| x == ';').unwrap_or(false) {
                return Err(Error::Malformed);
            };

            self.grammar.add_production(production)?;
        }

        Ok(())
    }

    fn consume_production_name(&mut self) -> Result<String, Error> {
        self.skip_whitespaces()?;
        let mut name = String::new();

        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            name.push(self.consume_next_char().unwrap());
        }

        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return Err(Error::Malformed);
        }
        Ok(name)
    }

    fn consume_production_values(&mut self, closing: char) -> Result<Vec<Node>, Error> {
        let mut values = vec![];
        while let Some(c) = self.peek_non_whitespace()?.filter(|c| *c != closing) {
            let node: Node = match c {
                '(' | '[' | '{' => {
                    self.consume_next_char();
                    let closing = match c {
                        '(' => ')',
                        '[' => ']',
                        '{' => '}',
                        _ => unreachable!(),
                    };

                    let normalized =
                        Self::normalize_nodes(self.consume_production_values(closing)?)?;
                    if !self.consume_next_char().is_some_and(|x| x == closing) {
                        return Err(Error::Malformed);
                    }

                    match closing {
                        ')' => Node::Group(vec![normalized]),
                        ']' => Node::Optional(vec![normalized]),
                        '}' => Node::Repeated(vec![normalized]),
                        _ => {
                            return Err(Error::Malformed);
                        }
                    }
                }
                '"' | '\'' | '?' => self.consume_text_terminal()?,
                '|' => {
                    self.consume_next_char();
                    Node::Pipe
                }
                ',' => {
                    self.consume_next_char();
                    Node::Comma
                }
                '-' => {
                    self.consume_next_char();
                    Node::Minus
                }
                _ => Node::ProductionName(self.consume_production_name()?),
            };
            values.push(node);
        }

        Ok(values)
    }

    fn consume_text_terminal(&mut self) -> Result<Node, Error> {
        if let Some(terminating_char) = self.consume_text_opening()? {
            let mut text = String::new();
            while let Some(c) = self.consume_next_char() {
                if c == terminating_char {
                    if terminating_char == '?' {
                        return Ok(Node::SpecialSequence(text));
                    }
                    return Ok(Node::Terminal(text));
                }
                text.push(c);
            }
        }
        Err(Error::Malformed)
    }

    fn consume_comments(&mut self) -> Result<(), Error> {
        _ = self.consume_next_char(); // '('
        _ = self.consume_next_char(); // '*'

        while !(Some('*') == self.peek() && Some(')') == self.peek_at(1)) {
            if self.skip_comments()? {
                continue;
            }
            self.consume_next_char().ok_or(Error::Malformed)?;
        }
        _ = self.consume_next_char(); // '*'
        _ = self.consume_next_char(); // ')'
        Ok(())
    }

    fn normalize_nodes(nodes: Vec<Node>) -> Result<Node, Error> {
        if nodes.is_empty() {
            return Ok(Node::Empty);
        }

        let mut normalized_nodes: Vec<Node> = vec![];
        let mut group = vec![];
        for node in nodes {
            if node == Node::Pipe {
                if !group.is_empty() {
                    normalized_nodes.push(Self::normalize_group(group)?);
                } else {
                    normalized_nodes.push(Node::Empty);
                }
                group = vec![];
                continue;
            }
            group.push(node);
        }
        normalized_nodes.push(Self::normalize_group(group)?);

        if normalized_nodes.len() == 1 {
            return Ok(normalized_nodes[0].clone());
        }

        Ok(Node::OneOf(normalized_nodes))
    }

    fn normalize_group(nodes: Vec<Node>) -> Result<Node, Error> {
        if nodes.is_empty() {
            return Ok(Node::Empty);
        }

        let mut normalized_nodes: Vec<Node> = vec![];
        let mut group = vec![];
        for node in nodes {
            if node == Node::Comma {
                normalized_nodes.push(Self::normalize_group_item(group)?);
                group = vec![];
                continue;
            }
            group.push(node);
        }
        normalized_nodes.push(Self::normalize_group_item(group)?);

        if normalized_nodes.len() == 1 {
            return Ok(normalized_nodes[0].clone());
        }

        Ok(Node::Group(normalized_nodes))
    }

    fn normalize_group_item(mut nodes: Vec<Node>) -> Result<Node, Error> {
        if nodes.is_empty() {
            return Ok(Node::Empty);
        }

        if nodes.len() == 1 {
            return Ok(nodes.pop().unwrap());
        }

        if let Some(index) = nodes.iter().position(|n| *n == Node::Minus) {
            let right = nodes.split_off(index + 1);
            nodes.pop();
            if nodes.len() <= 1 && right.len() <= 1  && !right.contains(&Node::Minus){
                return Ok(Node::Except(nodes, right));
            }
        }

        Err(Error::Malformed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_ok(sources: &[&str]) {
        for source in sources {
            assert!(
                Parser::new(source).parse().is_ok(),
                "Expected valid grammar: {source:?}"
            );
        }
    }

    fn check_err(sources: &[&str]) {
        for source in sources {
            assert!(
                Parser::new(source).parse().is_err(),
                "Expected invalid grammar: {source:?}"
            );
        }
    }

    #[test]
    fn basic_productions() {
        check_ok(&[
            r#"A = "a";"#,
            "A = 'a';",
            "A = ? special sequence ?;",
            r#"A = B; B = "b";"#,
            r#"A = "a"; B = "b"; C = A, B;"#,
            r#"A_1 = "a";"#,
            r#"lowercase = "a";"#,
            r#"A="a";"#,
            "A \n = \t 'a' \r\n ;",
        ]);
    }

    #[test]
    fn invalid_productions() {
        check_err(&[
            r#"A "a";"#,
            r#"A = "a""#,
            r#"= "a";"#,
            r#"1A = "a";"#,
            r#"_A = "a";"#,
            r#"A == "a";"#,
            r#"A = "a"; B = "b""#,
        ]);
    }

    #[test]
    fn concatenations() {
        check_ok(&[
            r#"A = "a", "b";"#,
            r#"A = "a", "b", "c";"#,
            r#"A = ("a", "b"), "c";"#,
            r#"A = "a", ["b"], {"c"};"#,
        ]);

        check_err(&[
            r#"A = "a" "b";"#,
            r#"A = "a", "b" "c";"#,
            r#"A = ("a") ("b");"#,
            r#"A = ["a"] {"b"};"#,
        ]);
    }

    #[test]
    fn alternatives() {
        check_ok(&[
            r#"A = "a" | "b";"#,
            r#"A = "a" | "b" | "c";"#,
            r#"A = "a", "b" | "c", "d";"#,
            r#"A = "a", ("b" | "c"), "d";"#,
            r#"A = ["a" | "b"];"#,
            r#"A = {"a" | "b"};"#,
        ]);
    }

    #[test]
    fn exceptions() {
        check_ok(&[
            r#"A = "a" - "b";"#,
            r#"A = ("a" | "b") - "b";"#,
            r#"A = "a" - ("b" | "c");"#,
            r#"A = ("a" - "b") - "c";"#,
            r#"A = "a" - "b", "c" - "d";"#,
            r#"A = "a", "b" - "c" | "d";"#,
            r#"A = {"a" - "b"};"#,
            r#"A = ["a" - "b"];"#,
        ]);

        check_err(&[
            r#"A = "a" - "b" - "c";"#,
            r#"A = "a" -- "b";"#,
            r#"A = "a" "b" - "c";"#,
            r#"A = "a" - "b" "c";"#,
            r#"A = ("a" - "b" - "c");"#,
        ]);
    }

    #[test]
    fn empty_sequences() {
        check_ok(&[
            "A = ;",
            r#"A = , "a";"#,
            r#"A = "a", ;"#,
            r#"A = "a", , "b";"#,
            r#"A = | "a";"#,
            r#"A = "a" | ;"#,
            r#"A = "a" | | "b";"#,
            "A = |;",
            "A = ,;",
            "A = ();",
            "A = [];",
            "A = {};",
            r#"A = "a" - ;"#,
            r#"A = - "a";"#,
            "A = -;",
        ]);
    }

    #[test]
    fn nested_wrappers() {
        check_ok(&[
            r#"A = ("a");"#,
            r#"A = ["a"];"#,
            r#"A = {"a"};"#,
            r#"A = ([{"a"}]);"#,
            r#"A = {["a" | "b"], "c"};"#,
            r#"A = ("a", ["b", {"c" | "d"}]);"#,
            r#"A = (((("a"))));"#,
        ]);
    }

    #[test]
    fn invalid_wrappers() {
        check_err(&[
            r#"A = ("a";"#,
            r#"A = ["a";"#,
            r#"A = {"a";"#,
            r#"A = ("a"];"#,
            r#"A = ["a"};"#,
            r#"A = {"a");"#,
            r#"A = "a");"#,
            r#"A = "a"];"#,
            r#"A = "a"};"#,
            r#"A = (["a")];"#,
            r#"A = ("a"; "b");"#,
        ]);
    }

    #[test]
    fn terminals() {
        check_ok(&[
            r#"A = "hello world";"#,
            "A = 'hello world';",
            r#"A = "éàç";"#,
            r#"A = "🐦";"#,
            r#"A = "|,-;()[]{}";"#,
            r#"A = "(* not a comment *)";"#,
            r#"A = '"';"#,
            r#"A = "'";"#,
            "A = ? any character ?;",
            "A = ? (* not a comment *) ?;",
        ]);

        check_err(&[r#"A = "hello;"#, "A = 'hello;", "A = ? hello;"]);
    }

    #[test]
    fn comments() {
        check_ok(&[
            r#"(* before *) A = "a";"#,
            r#"A = "a"; (* after *)"#,
            r#"A (* comment *) = "a";"#,
            r#"A = (* comment *) "a";"#,
            r#"A = "a" (* comment *);"#,
            r#"A=(*comment*)"a";"#,
            r#"A = "a"(*comment*),"b";"#,
            r#"A = "a", (* comment *) "b";"#,
            r#"A = "a" | (* comment *) "b";"#,
            r#"A = "a" - (* comment *) "b";"#,
            r#"A = [(* comment *) "a"];"#,
            r#"A = {"a" (* comment *)};"#,
            r#"A = ((* comment *) "a");"#,
            r#"A = (* one *)(* two *) "a";"#,
            r#"A = (* one *)  (* two *) "a";"#,
            r#"A = (* outer (* inner *)*) "a";"#,
            r#"A = (* outer (* middle (* inner *)*)*) "a";"#,
            r#"A = (* éàç 🐦 *) "a";"#,
            r#"A = (* | , - ; [ ] { } *) "a";"#,
            r#"A = (**) "a";"#,
            "A = (* multiline\ncomment *) 'a';",
            "A = (* empty production *);",
        ]);
    }

    #[test]
    fn invalid_comments() {
        check_err(&[
            "(* unclosed",
            "A = (* unclosed",
            r#"A = "a"; (* unclosed"#,
            r#"A = (* outer (* inner *) "a";"#,
            r#"A = (* invalid closing * ) "a";"#,
            r#"A = ( * invalid opening *) "a";"#,
            r#"A = *) "a";"#,
            r#"A = "a" (* comment *) "b";"#,
            r#"AB(* comment *)CD = "a";"#,
        ]);
    }

    #[test]
    fn recursive_productions() {
        check_ok(&[
            r#"A = "a", [A];"#,
            r#"A = B; B = "b", [A];"#,
            r#"A = A, "a" | "b";"#,
        ]);
    }

    fn name(value: &str) -> Node {
        Node::ProductionName(value.into())
    }

    fn terminal(value: &str) -> Node {
        Node::Terminal(value.into())
    }

    #[test]
    fn normalize_empty() {
        assert_eq!(Parser::normalize_nodes(vec![]).unwrap(), Node::Empty);
    }

    #[test]
    fn normalize_single_node() {
        assert_eq!(Parser::normalize_nodes(vec![name("A")]).unwrap(), name("A"));
    }

    #[test]
    fn normalize_concatenation() {
        assert_eq!(
            Parser::normalize_nodes(vec![
                name("A"),
                Node::Comma,
                name("B"),
                Node::Comma,
                name("C"),
            ])
            .unwrap(),
            Node::Group(vec![name("A"), name("B"), name("C"),])
        );
    }

    #[test]
    fn normalize_alternatives() {
        assert_eq!(
            Parser::normalize_nodes(vec![
                name("A"),
                Node::Pipe,
                name("B"),
                Node::Pipe,
                name("C"),
            ])
            .unwrap(),
            Node::OneOf(vec![name("A"), name("B"), name("C"),])
        );
    }

    #[test]
    fn normalize_exception() {
        assert_eq!(
            Parser::normalize_nodes(vec![name("A"), Node::Minus, name("B"),]).unwrap(),
            Node::Except(vec![name("A")], vec![name("B")],)
        );
    }

    #[test]
    fn normalize_comma_pipe_precedence() {
        // A, B | C, D
        assert_eq!(
            Parser::normalize_nodes(vec![
                name("A"),
                Node::Comma,
                name("B"),
                Node::Pipe,
                name("C"),
                Node::Comma,
                name("D"),
            ])
            .unwrap(),
            Node::OneOf(vec![
                Node::Group(vec![name("A"), name("B")]),
                Node::Group(vec![name("C"), name("D")]),
            ])
        );
    }

    #[test]
    fn normalize_minus_comma_precedence() {
        // A, B - C, D
        assert_eq!(
            Parser::normalize_nodes(vec![
                name("A"),
                Node::Comma,
                name("B"),
                Node::Minus,
                name("C"),
                Node::Comma,
                name("D"),
            ])
            .unwrap(),
            Node::Group(vec![
                name("A"),
                Node::Except(vec![name("B")], vec![name("C")],),
                name("D"),
            ])
        );
    }

    #[test]
    fn normalize_all_precedences() {
        // A, B - C | D - E, F
        assert_eq!(
            Parser::normalize_nodes(vec![
                name("A"),
                Node::Comma,
                name("B"),
                Node::Minus,
                name("C"),
                Node::Pipe,
                name("D"),
                Node::Minus,
                name("E"),
                Node::Comma,
                name("F"),
            ])
            .unwrap(),
            Node::OneOf(vec![
                Node::Group(vec![
                    name("A"),
                    Node::Except(vec![name("B")], vec![name("C")],),
                ]),
                Node::Group(vec![
                    Node::Except(vec![name("D")], vec![name("E")],),
                    name("F"),
                ]),
            ])
        );
    }

    #[test]
    fn normalize_invalid_nodes() {
        let cases = [
            vec![name("A"), name("B")],
            vec![name("A"), Node::Minus, name("B"), Node::Minus, name("C")],
            vec![Node::Minus, Node::Minus],
            vec![name("A"), name("B"), Node::Minus],
            vec![Node::Minus, name("A"), name("B")],
            vec![name("A"), Node::Comma, name("B"), name("C")],
            vec![name("A"), Node::Pipe, name("B"), name("C")],
        ];

        for input in cases {
            assert!(
                Parser::normalize_nodes(input.clone()).is_err(),
                "Expected invalid nodes: {input:?}"
            );
        }
    }

    fn check_node(source: &str, expected: Node) {
        let mut parser = Parser::new(source);

        let nodes = parser.consume_production_values(';').unwrap();

        let normalized = Parser::normalize_nodes(nodes).unwrap();

        assert_eq!(normalized, expected, "Source: {source:?}");
    }

    #[test]
    fn parse_normalized_wrappers() {
        check_node(r#"("a");"#, Node::Group(vec![terminal("a")]));

        check_node(r#"["a"];"#, Node::Optional(vec![terminal("a")]));

        check_node(r#"{"a"};"#, Node::Repeated(vec![terminal("a")]));
    }

    #[test]
    fn parse_normalized_nested_alternatives() {
        check_node(
            r#"["a" | "b"];"#,
            Node::Optional(vec![Node::OneOf(vec![terminal("a"), terminal("b")])]),
        );
    }

    #[test]
    fn parse_normalized_nested_concatenation() {
        check_node(
            r#"{"a", "b"};"#,
            Node::Repeated(vec![Node::Group(vec![terminal("a"), terminal("b")])]),
        );
    }

    #[test]
    fn parse_normalized_nested_exception() {
        check_node(
            r#"("a" | "b") - "c";"#,
            Node::Except(
                vec![Node::Group(vec![Node::OneOf(vec![
                    terminal("a"),
                    terminal("b"),
                ])])],
                vec![terminal("c")],
            ),
        );
    }

    #[test]
    fn parse_normalized_nested_wrappers() {
        check_node(
            r#"([{ "a" }]);"#,
            Node::Group(vec![Node::Optional(vec![Node::Repeated(vec![terminal(
                "a",
            )])])]),
        );
    }

    #[test]
    fn parse_normalized_empty_wrappers() {
        check_node("();", Node::Group(vec![Node::Empty]));

        check_node("[];", Node::Optional(vec![Node::Empty]));

        check_node("{};", Node::Repeated(vec![Node::Empty]));
    }

    #[test]
    fn parse_normalized_comments() {
        check_node(
            r#"(* before *) "a" (* middle *), "b";"#,
            Node::Group(vec![terminal("a"), terminal("b")]),
        );

        check_node(r#"(* outer (* inner *) *) "a";"#, terminal("a"));

        check_node(r#""(* not a comment *)";"#, terminal("(* not a comment *)"));

        check_node("(* comment *);", Node::Empty);
    }

    #[test]
    fn parse_normalized_unicode() {
        check_node(r#"(* éàç 🐦 *) "é";"#, terminal("é"));

        check_node(
            r#""🐦", "é";"#,
            Node::Group(vec![terminal("🐦"), terminal("é")]),
        );
    }
}
