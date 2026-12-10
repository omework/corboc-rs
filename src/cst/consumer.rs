use std::{char};

use crate::{cst::{self}, grammar::{Grammar, Node, Term}};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Consumed,
    /// Nodes consumed; more characters are needed to complete the production.
    Pending,
    Unmatched,
    Rejected,
    Complete
}

pub trait Consumer {
    fn consume(& mut self, token: &cst::Node) -> State;
    fn is_valid(& self) -> bool;
    fn get (&self) -> Option<cst::Node>; 
    fn reset(& mut self);
}


pub struct CharConsumer<'a> {
    value: Option<cst::Node>,
    grammar: & 'a Grammar
}

impl<'a> CharConsumer<'a> {
    fn new(grammar: &'a Grammar) -> Self {
        Self{grammar, value: None}
    }
}

impl<'a> Consumer for CharConsumer<'a> {
    fn consume(& mut self, node: &cst::Node) -> State {
        if self.is_valid() {
            return State::Unmatched;
        }

        match &node {
            cst::Node::Char(token) => {
                let term = Term::Terminal(token.value.to_string());
                let candidates =  match self
                    .grammar
                    .index
                    .get(&term) {
                        Some(candidates) => candidates,
                        _ => return State::Rejected
                    };

                for production_name in candidates {
                    if let Some(production) = self.grammar.chars.get(production_name) {
                        let mut char_token = token.clone();
                        char_token.production_name = production.name.clone();

                        self.value = Some(cst::Node::Char(char_token));
                        return State::Complete;
                    }                    
                }
            },
            _ => return State::Unmatched
        }

        State::Unmatched
    }

    fn is_valid(&self) -> bool {
        match &self.value {
            Some(cst::Node::Char(token)) => !token.production_name.is_empty(),
            _ => false
        }
    }

    fn get(&self) -> Option<cst::Node> {
        self.value.clone()
    }

    fn reset(& mut self) {
        self.value = None;
    }
}


pub struct WordConsumer<'a> {
    grammar: & 'a Grammar,
    word: Option<cst::Word>,
}

impl<'a> WordConsumer <'a> {
    fn new(grammar: &'a Grammar) -> Self {
        Self {
            grammar, word: None
        }
    }
}

impl<'a> Consumer for WordConsumer <'a> {
    fn consume(& mut self, node: &cst::Node) -> State {
        if self.is_valid() {
            return State::Unmatched;
        }

        let token = match node {
            cst::Node::Char(token) if !token.production_name.is_empty() => token,
            _ => return State::Unmatched
        };

        let word = self.word.get_or_insert_with(|| cst::Word {
            value: String::new(),
            production_name: String::new(),
            start: token.start,
            end: token.end,
            line: token.line,
            column: token.column
        });
        word.value.push(token.value);
        word.end = token.end;

        let term = Term::Terminal(word.value.clone());
        let candidates = match self.grammar.index.get(&term) {
            Some(candidates) => candidates,
            _ => return State::Consumed
        };

        let mut productions = candidates
            .iter()
            .filter_map(|name| self.grammar.identifiers.get(name));

        if let Some(production) = productions.next() {
            if productions.next().is_none() {
                word.production_name = production.name.clone();
                return State::Complete;
            }
        }

        State::Consumed
    }

    fn is_valid(&self) -> bool {
        self.word.as_ref().is_some_and(|word| !word.production_name.is_empty())
    }

    fn get(& self) -> Option<cst::Node> {
        if !self.is_valid() {
            return None;
        }
        self.word.clone().map(cst::Node::Word)
    }

    fn reset(& mut self) {
        self.word = None;
    }

}


pub struct TreeConsumer<'a> {
    grammar: & 'a Grammar,
    nodes: Vec<cst::Node>,
    production: Vec<Node>
}

impl<'a> TreeConsumer<'a> {
    pub fn new(grammar: &'a Grammar) -> Self {
        Self {
            grammar, nodes: vec![], production: vec![]
        }
    }
}

impl<'a> Consumer for TreeConsumer<'a> {
    fn consume(& mut self, _node: &cst::Node) -> State {
        State::Complete
    }

    fn is_valid(& self) -> bool {
        false
    }

    fn get(& self) -> Option<cst::Node> {
        None
    }

    fn reset(& mut self) {}
}

pub struct Source {
    source: String,
    cursor: usize,
    bytes_cursor: usize,
    last_char: Option<char>,
    line: usize,
    column: usize,
    last_line_last_column: usize,
}

impl Source {
    pub fn new(source: &str) -> Self {
        Self {
            cursor: 0,
            bytes_cursor: 0,
            last_char: None,
            source: source.into(),
            line: 1,
            column: 0,
            last_line_last_column: 0,
        }
    }

    fn inc_cursor(& mut self) {
        if let Some(last_char) = self.last_char {
            self.bytes_cursor += last_char.len_utf8();
            self.cursor += 1;
        }
    }

    fn peek(& mut self) -> Option<char> {
        self.source[self.bytes_cursor..].chars().next()
    }

    fn peek_at(& mut self, offset: usize) -> Option<char> {
        let new_index = self.bytes_cursor + offset; 
        self.source[new_index..].chars().next()
    }

    fn consume(&mut self) -> Option<char> {
        self.last_char = self.source[self.bytes_cursor..].chars().next();
        if let Some(c) = self.last_char {
            self.inc_cursor();
            if c == '\n' {
                self.last_line_last_column = self.column;
                self.line += 1;
                self.column = 0;
            } else {
                self.column += 1;
            }
        }
        self.last_char.clone()
    }
        
    fn dropn(& mut self, n: usize) {
        let mut i = 0;
        while i < n {
            _ = self.consume();
            i +=1;
        }
    }

    fn consume_comment_line(& mut self) {
        self.dropn(2);
        loop {
            let c = self.consume().unwrap_or('\n');
            if c == '\r' || c == '\n' {
                return;
            }
        }
    }

    pub fn get_next_char(& mut self) -> Option<cst::Char> {
        loop {
            if let Some(c) = self.peek() {
                if c == '/' && self.peek_at(c.len_utf8()).unwrap_or('\0') == '/' {
                    self.consume_comment_line();
                    continue;
                }
                let start = self.cursor;
                return self.consume().map(|value| {
                    cst::Char{
                        value,
                        production_name: String::new(),
                        start,
                        end: self.cursor,
                        line: self.line,
                        column: self.column
                    }
                });
            }
            return None;   
        }
    }

}


pub struct Parser<'a> {
    grammar: Grammar,
    source: &'a mut Source
}

impl<'a> Parser<'a> {

    pub fn new(grammar: Grammar, source: &'a mut Source) -> Self {
        Self{
            grammar,
            source
        }
    }

    pub fn parse(& mut self) -> Result<cst::Node, ()> {
        let mut tree = cst::Node::Tree(cst::Tree{
            production_name: String::new(),
            subtrees: vec![],
            start: 0,
            end: 0,
            line: 0,
            column: 0
        });

        let mut chars = CharConsumer::new(&self.grammar);
        let mut words = WordConsumer::new(&self.grammar);
        let mut trees = TreeConsumer::new(&self.grammar);

        while let Some(node) = self.source.get_next_char().map(|c| cst::Node::Char(c)) {
            chars.consume(&node);
            let node2 = match chars.get() {
                Some(n) => n,
                _ => continue
            };

            if words.consume(&node2) != State::Rejected {
                continue;
            }
            
            let node3 = match words.get() {
                Some(n) => n,
                _ => continue
            };
        }

        Ok(tree)
    }

}
