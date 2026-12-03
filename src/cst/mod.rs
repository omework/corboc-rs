use crate::{corbo::Token, grammar::Grammar};

pub enum Error {}

pub enum Element {
    Node(Node),
    Token(Token)
}

pub struct Node {
    pub production: String,
    pub children: Vec<Element>,
    pub start: usize,
    pub end: usize
}

pub struct Parser<'a> {
    pub grammar: & 'a Grammar,
    pub tokens: & 'a [Token],
    pub cursor: usize
}

impl<'a> Parser<'a> {
    
    pub fn new(grammar: & 'a Grammar, tokens: & 'a [Token]) -> Self {
        Self {
            grammar,
            tokens,
            cursor: 0
        }
    } 
    
    pub fn peek(& self) -> Option<&'a Token> {
        self.tokens.get(self.cursor)
    }

    pub fn consume(& mut self) -> Option<&'a Token> {
        let token = self.peek()?;
        self.cursor += 1;
        Some(token)
    }

    pub fn parse(& mut self, _production: &str) -> Result<Node, Error> {
        unimplemented!()
    }
}