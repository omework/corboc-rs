pub mod consumer;


#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Char {
    value: char,
    production_name: String,
    start: usize,
    end: usize,
    line: usize,
    column: usize
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Word {
    production_name: String,
    value: String,
    start: usize,
    end: usize,
    line: usize,
    column: usize
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Tree {
    production_name: String,
    subtrees: Vec<Node>,
    start: usize,
    end: usize,
    line: usize,
    column: usize
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Char(Char),
    Word(Word),
    Tree(Tree)
}
