use std::{char, collections::{HashMap, HashSet}};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Term {
    Terminal(String),
    ProductionName(String),
    Empty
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

impl Node {

    fn is_single_char(& self) -> bool {
        match self {
            Self::Terminal(text) => {
                let mut chars = text.chars();
                chars.next().is_some() && chars.next().is_none()
            },
            _ => false
        }
    }

    fn is_terminal(&self) -> bool {
        match self {
            Self::Terminal(_) => true,
            _ => false
        }
    }

    fn starting_terms(& self) -> (HashSet<Term>, bool) {
        match self {
            Node::Terminal(terminal) => {
                ([Term::Terminal(terminal.to_string())].into(), false)
            },
            Node::Empty => {
                ([Term::Empty].into(), false)
            },
            Node::OneOf(nodes) => {
                let (set, resolvable) = 
                nodes
                    .iter()
                    .map(|node| node.starting_terms())
                    .reduce(|(mut aggr_set, aggr_resolvable), (set, resolvable)| {
                        aggr_set.extend(set);
                        (aggr_set, aggr_resolvable || resolvable)
                    }).unwrap_or((HashSet::new(), false));
                (set, resolvable)
            },
            Node::Optional(nodes) => {
                let (mut set, resolvable) = nodes
                    .first()
                    .map(|node| node.starting_terms())
                    .unwrap_or((HashSet::new(), false));
                set.insert(Term::Empty);
                (set, resolvable)
            },
            Node::Group(nodes) => {
                let mut terms = HashSet::new();
                let mut resolvable = false;

                if nodes.is_empty() {
                    terms.insert(Term::Empty);
                    return (terms, resolvable);
                }

                for node in nodes {
                    let (node_terms, is_resolvable) = Self::starting_terms(node);
                    let contains_empty = node_terms.contains(&Term::Empty);

                    terms.extend(node_terms);
                    resolvable = resolvable || is_resolvable;


                    match node {
                        Node::Optional(_) |
                        Node::Empty |
                        Node::Repeated(_) => {
                            continue;
                        }
                        Node::Group(group_children) => {
                            if group_children.len() == 1 && contains_empty {
                                if let Node::OneOf(_) = group_children.first().unwrap()  {
                                    continue;
                                }
                            }
                            break;
                        }
                        _ => break
                    }
                }
                (terms, resolvable)
            }

            Node::Repeated(nodes) => {
                let (mut set, is_resolvable) = nodes
                    .iter()
                    .map(|node| node.starting_terms())
                    .reduce(|(mut aggr_set, aggr_resolvable), (set, resolvable)| {
                        aggr_set.extend(set);
                        (aggr_set, aggr_resolvable || resolvable)
                    }).unwrap_or((HashSet::new(), false));
                set.insert(Term::Empty);
                (set, is_resolvable)
            }
            Node::ProductionName(name) => {
                ([Term::ProductionName(name.clone())].into(), false)
            }
            Node::SpecialSequence(_) |
            Node::Sequence(_) |
            Node::Except(_, _) => (HashSet::new(), true),
            _ =>  (HashSet::new(), false)
        }
    } 
}

#[derive(Clone)]
pub struct ProductionRef {
    pub name: String,
    pub optional: bool,
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
pub struct Grammar {
    pub chars: HashMap<String, Production>,
    pub identifiers: HashMap<String, Production>,
    pub assembled: HashMap<String, Production>,
    pub syntaxical: HashMap<String, Production>,
    pub index: HashMap<Term, HashSet<String>>,
    pub resolvable: HashSet<String>
}

impl Grammar {

    pub fn new() -> Self {
        Self { 
            chars: HashMap::new(), 
            identifiers: HashMap::new(), 
            assembled: HashMap::new(), 
            syntaxical: HashMap::new(), 
            index: HashMap::new(),
            resolvable: HashSet::new()
        }
    }

    fn add_production(&mut self, p: Production) -> Result<(), Error> {
        if self.constains(&p.name) {
            return Err(Error::Malformed);
        }

        for node in &p.children {
            let (terms, is_resolvable) = node.starting_terms();
            for term in terms {
                if term == Term::Empty {
                    continue;
                }
                self.index
                    .entry(term)
                    .or_insert(HashSet::new())
                    .insert(p.name.clone());
            }
            if is_resolvable {
                self.resolvable.insert(p.name.clone());
            }
        }

        if p.children.len() == 1  && p.children.first().is_some_and(|s| s.is_single_char()) {
            self.chars.insert(p.name.clone(), p);
            return Ok(());
        }

        if p.name.to_lowercase() == p.name {
            self.syntaxical.insert(p.name.clone(), p);
            return Ok(());
        }

        if p.children.len() == 1  && p.children.first().is_some_and(|s| s.is_terminal()) {
            self.identifiers.insert(p.name.clone(), p);
            return Ok(());
        }

        self.assembled.insert(p.name.clone(), p);
        Ok(())
    }

    pub fn get(& self, name: &str) -> Option<&Production> {
        if let Some(p) = self.chars.get(name) {
            return Some(&p);
        }

        if let Some(p) = self.identifiers.get(name) {
            return Some(&p);
        }

        if let Some(p) = self.assembled.get(name) {
            return Some(&p);
        }

        self.syntaxical.get(name)
    }

    pub fn constains(& self, name: &str) -> bool {
        self.syntaxical.contains_key(name) || 
        self.identifiers.contains_key(name) ||
        self.chars.contains_key(name) ||
        self.assembled.contains_key(name)
    }

}

#[derive(Debug)]
pub enum Error {
    Malformed,
}

pub struct Parser {
    pub grammar: Grammar,
    cursor: usize,
    source: String,
}

impl Parser {
    const TEXT_WRAP_CHARS: [char; 3] = ['"', '\'', '?'];

    pub fn new(source: &str) -> Self {
        Self {
            grammar: Grammar::new(),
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

#[cfg(test)]
mod starting_terms {
    use super::*;
    
    fn term(value: &str) -> Node {
        Node::Terminal(value.to_string())
    }

    fn prod(value: &str) -> Node {
        Node::ProductionName(value.to_string())
    }

    fn group(nodes: Vec<Node>) -> Node {
        Node::Group(nodes)
    }

    fn one_of(nodes: Vec<Node>) -> Node {
        Node::OneOf(nodes)
    }

    fn optional(node: Node) -> Node {
        Node::Optional(vec![node])
    }

    fn repeated(node: Node) -> Node {
        Node::Repeated(vec![node])
    }

    fn special(value: &str) -> Node {
        Node::SpecialSequence(value.to_string())
    }

    fn check_starting_terms(
        node: Node,
        expected: &[&str],
        requires_resolution: bool,
    ) {
        let (terms, resolve) = node.starting_terms();

        let expected: HashSet<Term> = expected
            .iter()
            .map(|term| {
                if term.is_empty() {
                    Term::Empty
                } else if let Some(name) = term.strip_prefix('@') {
                    Term::ProductionName(name.to_string())
                } else {
                    Term::Terminal(term.to_string())
                }
            })
            .collect();

        assert_eq!(terms, expected, "Unexpected starting terms");
        assert_eq!(
            resolve,
            requires_resolution,
            "Unexpected resolution flag"
        );
    }

    #[test]
    fn starting_terms_terminal() {
        // A = "use";
        check_starting_terms(term("use"), &["use"], false);

        // A = "+";
        check_starting_terms(term("+"), &["+"], false);

        // A = "hello";
        check_starting_terms(term("hello"), &["hello"], false);
    }

    #[test]
    fn starting_terms_empty() {
        // A = ;
        check_starting_terms(Node::Empty, &[""], false);

        // A = "";
        assert_eq!(
            term("").starting_terms(), 
            ([Term::Terminal(String::new())].into(), false));
    }

    #[test]
    fn starting_terms_production_name() {
        // A = NAME;
        check_starting_terms(prod("NAME"), &["@NAME"], false);

        // A = expression;
        check_starting_terms(
            prod("expression"),
            &["@expression"],
            false,
        );
    }

    #[test]
    fn starting_terms_special_sequence() {
        // A = ? unicode character ?;
        check_starting_terms(
            special("unicode character"),
            &[],
            true,
        );
    }

    #[test]
    fn starting_terms_except() {
        // A = B - C;
        check_starting_terms(
            Node::Except(
                vec![prod("B")],
                vec![prod("C")],
            ),
            &[],
            true,
        );
    }

    #[test]
    fn starting_terms_alternatives() {
        // A = "a" | "b" | "c";
        check_starting_terms(
            one_of(vec![term("a"), term("b"), term("c")]),
            &["a", "b", "c"],
            false,
        );
    }

    #[test]
    fn starting_terms_alternative_duplicates() {
        // A = "a" | "b" | "a";
        check_starting_terms(
            one_of(vec![term("a"), term("b"), term("a")]),
            &["a", "b"],
            false,
        );
    }

    #[test]
    fn starting_terms_alternative_empty() {
        // A = "a" | ;
        check_starting_terms(
            one_of(vec![term("a"), Node::Empty]),
            &["a", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_alternative_productions() {
        // A = NAME | LITERAL_INT | "self";
        check_starting_terms(
            one_of(vec![
                prod("NAME"),
                prod("LITERAL_INT"),
                term("self"),
            ]),
            &["@NAME", "@LITERAL_INT", "self"],
            false,
        );
    }

    #[test]
    fn starting_terms_nested_alternatives() {
        // A = "a" | ("b" | ("c" | "d"));
        check_starting_terms(
            one_of(vec![
                term("a"),
                group(vec![
                    one_of(vec![
                        term("b"),
                        group(vec![
                            one_of(vec![term("c"), term("d")]),
                        ]),
                    ]),
                ]),
            ]),
            &["a", "b", "c", "d"],
            false,
        );
    }

    #[test]
    fn starting_terms_alternative_groups() {
        // A = ("a", "b") | ("c", "d");
        check_starting_terms(
            one_of(vec![
                group(vec![term("a"), term("b")]),
                group(vec![term("c"), term("d")]),
            ]),
            &["a", "c"],
            false,
        );
    }

    #[test]
    fn starting_terms_group() {
        // A = "a", "b", "c";
        check_starting_terms(
            group(vec![term("a"), term("b"), term("c")]),
            &["a"],
            false,
        );
    }

    #[test]
    fn starting_terms_group_leading_empty() {
        // A = , "a", "b";
        check_starting_terms(
            group(vec![Node::Empty, term("a"), term("b")]),
            &["", "a"],
            false,
        );
    }

    #[test]
    fn starting_terms_group_trailing_empty() {
        // A = "a", ;
        check_starting_terms(
            group(vec![term("a"), Node::Empty]),
            &["a"],
            false,
        );
    }

    #[test]
    fn starting_terms_group_all_empty() {
        // A = , , ;
        check_starting_terms(
            group(vec![Node::Empty, Node::Empty, Node::Empty]),
            &[""],
            false,
        );
    }

    #[test]
    fn starting_terms_group_leading_alternative() {
        // A = ("a" | "b"), "c";
        check_starting_terms(
            group(vec![
                group(vec![one_of(vec![term("a"), term("b")])]),
                term("c"),
            ]),
            &["a", "b"],
            false,
        );
    }

    #[test]
    fn starting_terms_group_nullable_alternative() {
        // A = ("a" | ), "b";
        check_starting_terms(
            group(vec![
                group(vec![one_of(vec![term("a"), Node::Empty])]),
                term("b"),
            ]),
            &["a", "", "b"],
            false,
        );
    }

    #[test]
    fn starting_terms_group_nested() {
        // A = (("a", "b"), "c"), "d";
        check_starting_terms(
            group(vec![
                group(vec![
                    group(vec![term("a"), term("b")]),
                    term("c"),
                ]),
                term("d"),
            ]),
            &["a"],
            false,
        );
    }

    #[test]
    fn starting_terms_optional() {
        // A = ["a"];
        check_starting_terms(
            optional(term("a")),
            &["a", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_optional_group() {
        // A = ["a", "b"];
        check_starting_terms(
            optional(group(vec![term("a"), term("b")])),
            &["a", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_optional_alternative() {
        // A = ["a" | "b"];
        check_starting_terms(
            optional(one_of(vec![term("a"), term("b")])),
            &["a", "b", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_nested_optional() {
        // A = [[["a"]]];
        check_starting_terms(
            optional(optional(optional(term("a")))),
            &["a", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_optional_empty() {
        // A = [];
        check_starting_terms(
            optional(Node::Empty),
            &[""],
            false,
        );
    }

    #[test]
    fn starting_terms_leading_optional() {
        // A = ["a"], "b", "c";
        check_starting_terms(
            group(vec![
                optional(term("a")),
                term("b"),
                term("c"),
            ]),
            &["", "a", "b"],
            false,
        );
    }

    #[test]
    fn starting_terms_trailing_optional() {
        // A = "a", ["b"];
        check_starting_terms(
            group(vec![term("a"), optional(term("b"))]),
            &["a"],
            false,
        );
    }

    #[test]
    fn starting_terms_successive_optionals() {
        // A = ["a"], ["b"], ["c"], "d";
        check_starting_terms(
            group(vec![
                optional(term("a")),
                optional(term("b")),
                optional(term("c")),
                term("d"),
            ]),
            &["", "a", "b", "c", "d"],
            false,
        );
    }

    #[test]
    fn starting_terms_all_optional() {
        // A = ["a"], ["b"], ["c"];
        check_starting_terms(
            group(vec![
                optional(term("a")),
                optional(term("b")),
                optional(term("c")),
            ]),
            &["a", "b", "c", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_optional_nested_group() {
        // A = [["a"], "b"];
        check_starting_terms(
            optional(group(vec![
                optional(term("a")),
                term("b"),
            ])),
            &["a", "b", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_repeated() {
        // A = {"a"};
        check_starting_terms(
            repeated(term("a")),
            &["a", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_repeated_group() {
        // A = {"a", "b", "c"};
        check_starting_terms(
            repeated(group(vec![
                term("a"),
                term("b"),
                term("c"),
            ])),
            &["a", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_repeated_alternative() {
        // A = {"a" | "b"};
        check_starting_terms(
            repeated(one_of(vec![term("a"), term("b")])),
            &["a", "b", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_nested_repeated() {
        // A = {{"a"}};
        check_starting_terms(
            repeated(repeated(term("a"))),
            &["a", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_repeated_empty() {
        // A = {};
        check_starting_terms(
            repeated(Node::Empty),
            &[""],
            false,
        );
    }

    #[test]
    fn starting_terms_leading_repeated() {
        // A = {"a"}, "b", "c";
        check_starting_terms(
            group(vec![
                repeated(term("a")),
                term("b"),
                term("c"),
            ]),
            &["", "a", "b"],
            false,
        );
    }

    #[test]
    fn starting_terms_trailing_repeated() {
        // A = "a", {"b"};
        check_starting_terms(
            group(vec![term("a"), repeated(term("b"))]),
            &["a"],
            false,
        );
    }

    #[test]
    fn starting_terms_successive_repeated() {
        // A = {"a"}, {"b"}, {"c"};
        check_starting_terms(
            group(vec![
                repeated(term("a")),
                repeated(term("b")),
                repeated(term("c")),
            ]),
            &["a", "b", "c", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_repeated_optional() {
        // A = {["a"], "b"};
        check_starting_terms(
            repeated(group(vec![
                optional(term("a")),
                term("b"),
            ])),
            &["a", "b", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_optional_repeated() {
        // A = [{"a"}, "b"];
        check_starting_terms(
            optional(group(vec![
                repeated(term("a")),
                term("b"),
            ])),
            &["a", "b", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_partial_alternative() {
        // A = "a" | ? special ?;
        check_starting_terms(
            one_of(vec![
                term("a"),
                special("special"),
            ]),
            &["a"],
            true,
        );
    }

    #[test]
    fn starting_terms_optional_unresolved() {
        // A = [? special ?];
        check_starting_terms(
            optional(special("special")),
            &[""],
            true,
        );
    }

    #[test]
    fn starting_terms_repeated_unresolved() {
        // A = {? special ?};
        check_starting_terms(
            repeated(special("special")),
            &[""],
            true,
        );
    }

    #[test]
    fn starting_terms_trailing_unresolved() {
        // A = "a", ? special ?;
        check_starting_terms(
            group(vec![
                term("a"),
                special("special"),
            ]),
            &["a"],
            false,
        );
    }

    #[test]
    fn starting_terms_optional_unresolved_then_terminal() {
        // A = [? special ?], "a";
        check_starting_terms(
            group(vec![
                optional(special("special")),
                term("a"),
            ]),
            &["", "a"],
            true,
        );
    }

    #[test]
    fn starting_terms_repeated_unresolved_then_terminal() {
        // A = {? special ?}, "a";
        check_starting_terms(
            group(vec![
                repeated(special("special")),
                term("a"),
            ]),
            &["", "a"],
            true,
        );
    }

    #[test]
    fn starting_terms_unresolved_alternative_then_terminal() {
        // A = ("a" | ? special ? | ), "b";
        check_starting_terms(
            group(vec![
                group(vec![
                    one_of(vec![
                        term("a"),
                        special("special"),
                        Node::Empty,
                    ]),
                ]),
                term("b"),
            ]),
            &["", "a", "b"],
            true,
        );
    }

    #[test]
    fn starting_terms_except_alternative() {
        // A = "a" | (B - C);
        check_starting_terms(
            one_of(vec![
                term("a"),
                group(vec![
                    Node::Except(
                        vec![prod("B")],
                        vec![prod("C")],
                    ),
                ]),
            ]),
            &["a"],
            true,
        );
    }

    #[test]
    fn starting_terms_complex_1() {
        // A = ["a" | "b"], {"c" | "d"}, "e", "f";
        check_starting_terms(
            group(vec![
                optional(one_of(vec![term("a"), term("b")])),
                repeated(one_of(vec![term("c"), term("d")])),
                term("e"),
                term("f"),
            ]),
            &["", "a", "b", "c", "d", "e"],
            false,
        );
    }

    #[test]
    fn starting_terms_complex_2() {
        // A = (["a"], "b") | ({"c"}, "d");
        check_starting_terms(
            one_of(vec![
                group(vec![
                    optional(term("a")),
                    term("b"),
                ]),
                group(vec![
                    repeated(term("c")),
                    term("d"),
                ]),
            ]),
            &["", "a", "b", "c", "d"],
            false,
        );
    }

    #[test]
    fn starting_terms_complex_3() {
        // A = ["a"], ({"b"} | ["c"]), ["d"];
        check_starting_terms(
            group(vec![
                optional(term("a")),
                group(vec![
                    one_of(vec![
                        repeated(term("b")),
                        optional(term("c")),
                    ]),
                ]),
                optional(term("d")),
            ]),
            &["a", "b", "c", "d", ""],
            false,
        );
    }

    #[test]
    fn starting_terms_complex_4() {
        // A = {["a"], ("b" | "c")}, ["d"], "e";
        check_starting_terms(
            group(vec![
                repeated(group(vec![
                    optional(term("a")),
                    group(vec![
                        one_of(vec![term("b"), term("c")]),
                    ]),
                ])),
                optional(term("d")),
                term("e"),
            ]),
            &["", "a", "b", "c", "d", "e"],
            false,
        );
    }

    #[test]
    fn starting_terms_complex_5() {
        // A = [("a" | ? special ?)], {"b"}, "c";
        check_starting_terms(
            group(vec![
                optional(group(vec![
                    one_of(vec![
                        term("a"),
                        special("special"),
                    ]),
                ])),
                repeated(term("b")),
                term("c"),
            ]),
            &["", "a", "b", "c"],
            true,
        );
    }

    #[test]
    fn starting_terms_complex_6() {
        // A = ("a", ["b"]) | (["c"], {"d"}, "e") | ;
        check_starting_terms(
            one_of(vec![
                group(vec![
                    term("a"),
                    optional(term("b")),
                ]),
                group(vec![
                    optional(term("c")),
                    repeated(term("d")),
                    term("e"),
                ]),
                Node::Empty,
            ]),
            &["a", "c", "d", "e", ""],
            false,
        );
    }
}
