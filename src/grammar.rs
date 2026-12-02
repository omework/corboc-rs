use std::{char, collections::HashMap};

#[derive(Clone)]
pub struct ProductionRef {
    pub name: String,
    pub optional: bool
}

pub struct Production {
    pub name: String,
    pub children: Vec<Node>,
}

impl Production {
    pub fn named(name: &str) -> Self {
        Self { name: String::from(name), 
            children: vec![]}
    }
}

#[derive(Clone)]
pub enum Node {
    Comma,
    Minus,
    Pipe,
    Except(Vec<Node>, Vec<Node>),
    Terminal(String),
    ProductionName(String),
    Optional(Vec<Node>),
    Group(Vec<Node>),
    Repeated(Vec<Node>),
    SpecialSequence(String),
    Sequence(Vec<Node>)
}

pub struct Grammar {
    pub productions: HashMap<String, Production>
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

pub enum Error {
    Malformed
}

pub struct Parser {
    grammar: Grammar,
    cursor: usize,
    source: String,
}

impl Parser {

    const WRAP_CHARS: [(char, char); 3] = [
        ('(', ')'), ('[', ']'), ('{', '}')
    ];

    pub fn new(source: &str) -> Self {
        Self{
            grammar: Grammar { productions: HashMap::new()},
            source: String::from(source),
            cursor: 0
        }
    }

    pub fn parse(& mut self) -> Result<(), Error> {
        self.consume_source()
    }

    fn skip_whitespaces(& mut self) -> Result<(), Error> {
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

    fn skip_comments(& mut self) -> Result<bool, Error>{
        let cursor = self.cursor;
        while let (Some('('), Some('*')) = (self.peek_non_whitespace(), self.peek_at(1)) {
            self.consume_comments()?;
        }
        Ok(cursor != self.cursor)
    }

    fn consume_next_char(& mut self) -> Option<char> {
        if let Some(c) = self.source[self.cursor..].chars().next() {
            self.cursor += c.len_utf8();
            return Some(c);
        }
        None
    }

    fn peek(& mut self) -> Option<char> {
        if let Some(c) = self.source[self.cursor..].chars().next() {
            return Some(c);
        }
        None
    }

    fn peek_at(& mut self, offset: usize) -> Option<char> {
        if let Some(c) = self.source[self.cursor+offset..].chars().next() {
            return Some(c);
        }
        None
    } 

    fn consume_next_non_whitespace(& mut self) -> Option<char> {
        while let Some(c) = self.consume_next_char() {
            if c.is_ascii_whitespace() {
                continue;
            }
            return Some(c);
        }
        None
    }

    fn peek_non_whitespace(& mut self) -> Option<char> {
        while let Some(c) = self.peek() {
            if !c.is_ascii_whitespace() {
                return  Some(c);
            }
            _ = self.consume_next_char();
        }
        None
    }

    fn consume_opening(& mut self) -> Option<char> {
        if let Some(opening) = self.peek_non_whitespace() {
            for (wrap_opening, wrap_closing) in Self::WRAP_CHARS {
                if wrap_opening == opening {
                    self.consume_next_char();
                    return Some(wrap_closing);
                }
            }
        }
        None
    }

    fn consume_source(& mut self) -> Result<(), Error> {
        loop {
            if self.peek_non_whitespace().is_none() {
                break;
            }
            
            let name = self.consume_production_name()?;
            let mut production = Production::named(&name);

            if self.consume_next_non_whitespace() != Some('=') {
                return Err(Error::Malformed);
            }

            production.children = self.consume_production_values()?;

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

        if !name.starts_with(|c: char| c.is_ascii_alphabetic())  {
            return Err(Error::Malformed);
        }
        Ok(name)
    } 

    fn consume_production_values(& mut self) -> Result<Vec<Node>, Error> {
        let mut values = vec![];
        while let Some(c) = self.peek_non_whitespace().filter(|c| *c != ';') {
            let nodes = self.consume_production_value()?;
            let node = match c {
                '(' => Node::Group(nodes),
                '[' => Node::Optional(nodes),
                '{' => Node::Repeated(nodes),
                x if (x == '\'' || c == '"') && nodes.len() == 1 => nodes.get(0).unwrap().clone(),
                _ if nodes.len() == 1 => nodes.get(0).unwrap().clone(), 
                _ => Node::Sequence(nodes)
            };
            values.push(node);
        }
        Ok(values)
    }

    fn consume_production_value(&mut self) -> Result<Vec<Node>, Error> {
        let termating_char = self.consume_opening();
        let mut nodes: Vec<Node> = vec![];

        let separators: HashMap<char, Node> = 
            [(',', Node::Comma), ('|', Node::Pipe), ('-', Node::Minus) ]
            .into_iter().collect();

        let terminal_opening = ['"', '\'', '?'];
        let wrap_opening = ['[', '(', '{'];

        while let Some(c) = self.peek_non_whitespace() {

            if let Some(term_char) = termating_char {
                if c == term_char {
                    _ = self.consume_next_char();
                    return Ok(nodes);
                }
            }

            if c == ';' {
                return match termating_char {
                    Some(_) => Err(Error::Malformed),
                    None => Ok(nodes)
                };
            }

            if let Some(node) = separators.get(&c) {
                _ = self.consume_next_char();
                nodes.push(node.clone());
                continue;
            }

            if terminal_opening.contains(&c) {
                let node = self.consume_text_terminal()?;
                nodes.push(node);
                continue;
            } 
            
            if wrap_opening.contains(&c) {
                let container_children = self.consume_production_value()?;
                let node = match c {
                    '(' => Node::Group(container_children),
                    '[' => Node::Optional(container_children),
                    _ => Node::Repeated(container_children),
                };
                nodes.push(node);
                continue;
            }

            nodes.push(Node::ProductionName(self.consume_production_name()?));
        }

        Err(Error::Malformed)

    }

    fn consume_text_terminal(&mut self) -> Result<Node, Error> {
        if let Some(terminating_char) = self.consume_opening() {
            let mut text= String::new();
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

    fn consume_comments(& mut self) -> Result<(), Error>{
        _ = self.consume_next_char(); // '('
        _ = self.consume_next_char(); // '*'
        
        while (Some('*'), Some(')')) != (self.peek(), self.peek_at(1)) {
            if self.skip_comments()? {
                continue;
            }
            self.consume_next_char().ok_or(Error::Malformed)?;
        }
        _ = self.consume_next_char(); // '*'
        _ = self.consume_next_char(); // ')'
        Ok(())
    }

}