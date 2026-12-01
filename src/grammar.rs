use std::{char, collections::HashMap};

#[derive(Clone)]
pub struct ProductionRef {
    pub name: String,
    pub optional: bool
}


pub struct Production {
    pub name: String,
    pub terminal: bool,
    pub children: Vec<Node>,
    pub raw: String
}

impl Production {
    pub fn named(name: &str) -> Self {
        Self { name: String::from(name), 
            terminal: false, children: vec![], raw: "".to_string()}
    }
}

#[derive(Clone)]
pub enum Node {
    Comma,
    Minus,
    Pipe,
    Terminal(String),
    ProductionName(String),
    Optional(Vec<Node>),
    Group(Vec<Node>),
    Repeated(Vec<Node>),
    Sequence(Vec<Node>)
}

pub struct Grammar {
    pub productions: HashMap<String, Production>
}

impl Grammar {
    fn add_production(&mut self, p: Production) {
        self.productions.insert(p.name.clone(), p);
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

    const WRAP_CHARS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

    pub fn parse(source: &str) -> Result<Self, Error> {
        let parser = Self{
            grammar: Grammar { productions: HashMap::new()},
            source: String::from(source),
            cursor: 0
        };
        parser.consume_source()
    }

    fn consume_next_char(& mut self) -> Option<char> {
        let c = self.source[self.cursor..].chars().next()?;
        self.cursor += c.len_utf8();
        Some(c)
    }

    fn peep(&self) -> Option<char> {
        self.source[self.cursor..].chars().next()
    }

    fn consume_opening(& mut self) -> Result<Option<char>, Error> {
        if let Some(opening) = self.consume_next_char() {
            for (wrap_opening, wrap_closing) in Self::WRAP_CHARS {
                if wrap_opening == opening {
                    return Ok(Some(wrap_closing));
                }
            }
        }
        Err(Error::Malformed)
    }

    fn consume_source(mut self) -> Result<Self, Error> {
        loop {
            let name = self.consume_production_name()?;

            let mut production = Production::named(&name);
            while let Some(c) = self.consume_next_char() {
                if c.is_ascii_whitespace() {
                    continue;
                }

                if c != '=' {
                    return Err(Error::Malformed)
                }

                production.children = self.consume_production_values()?;
            }
            self.grammar.add_production(production);
        }
    }  

    fn consume_production_name(&mut self) -> Result<String, Error> {
        let mut name = String::new();
        while let Some(c) = self.peep() {
            if !c.is_ascii_alphanumeric() && c != '_' {
                return Err(Error::Malformed)
            }

            if c.is_ascii_whitespace() || c == ',' || c == ';'{
                break;
            }
            
            name.push(self.consume_next_char().unwrap());
        }

        if name.is_empty() && !name.chars().nth(0).unwrap().is_ascii_alphabetic()  {
            return Err(Error::Malformed);
        }
        Ok(name)
    } 

    fn consume_production_values(& mut self) -> Result<Vec<Node>, Error> {
        let mut values = vec![];
        while let Some(c) = self.peep() {
            if c.is_ascii_whitespace() {
                _ = self.consume_next_char();
                continue;
            }

            if c == ';' {
                break;
            }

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
        if let Some(termating_char) = self.consume_opening()? {

            let mut nodes: Vec<Node> = vec![];

            let separators: HashMap<char, Node> = 
                [(',', Node::Comma), ('|', Node::Pipe), ('-', Node::Minus) ]
                .into_iter().collect();

            let terminal_opening = ['"', '\'', '?'];
            let wrap_opening = ['[', '(', '{'];

            while let Some(c) = self.peep() {
                if c.is_ascii_whitespace() {
                    _ = self.consume_next_char();
                    continue;
                }

                if c == termating_char {
                    _ = self.consume_next_char();
                    break;
                }

                if c == ';' {
                    break;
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
                    if c == '(' {
                        nodes.push(Node::Group(container_children));
                    } else {
                        nodes.push(Node::Optional(container_children));
                    }
                    continue; 
                }

                nodes.push(Node::ProductionName(self.consume_production_name()?));
            }

            return Ok(nodes);

        }
        Err(Error::Malformed)
    }

    fn consume_text_terminal(&mut self) -> Result<Node, Error> {
        if let Some(terminating_char) = self.consume_opening()? {
            let mut text= String::new();
            while let Some(c) = self.consume_next_char() {
                if c == terminating_char {
                    return Ok(Node::Terminal(text));
                }
                text.push(c);
            }  
        }
        Err(Error::Malformed)
    }
}