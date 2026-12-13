use std::{char, collections::VecDeque};

use crate::{cst::{self}, grammar::{self, Grammar, Node, Term}};

#[cfg(test)]
mod matcher_tests;

#[cfg(test)]
mod source_tests;

#[cfg(test)]
mod optional_tests;

#[cfg(test)]
mod node_tests;

#[cfg(test)]
mod repeated_tests;

#[cfg(test)]
mod except_tests;

#[cfg(test)]
mod special_sequence_tests;

#[cfg(test)]
mod continuation_tests;

#[cfg(test)]
mod clone_tests;

#[cfg(test)]
mod construction_tests;

#[cfg(test)]
mod replay_tests;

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
    fn accumulated(&self) -> Vec<cst::Node>;
    fn reset(& mut self);
    fn clone_box(&self) -> Box<dyn Consumer>;
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchResult(u8);

impl MatchResult {
    pub const NONE: Self = Self(0);
    pub const MATCH: Self = Self(1);
    pub const PENDING: Self = Self(2);
    pub const UNMATCH: Self = Self(4);

    pub const fn is(self, flags: Self) -> bool {
        self.0 == flags.0
    }

    pub const fn contains(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for MatchResult {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitOrAssign for MatchResult {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

pub trait Matcher {
    fn matches(& mut self, token: &cst::Node) -> MatchResult;

    /// Resolve a complete construction, cleaning up unfinished candidates if needed.
    /// Some(empty) is a valid empty match; None means no unique complete result.
    fn node(&mut self) -> Option<Vec<cst::Node>>;

    /// Recognize this entire fixed sequence without selecting a CST or changing
    /// the streaming state. None means this check is not implemented.
    fn matches_all(&self, _tokens: &[cst::Node]) -> Option<bool> {
        None
    }

    /// Bounds of the last checked token, including a failed check; end is exclusive.
    /// Returns None before any token has been checked.
    fn bound(&self) -> Option<(usize, usize)>;

    fn is_unique_match(&self) -> bool;

    /// Deep-copy matching state without tying the copy to the borrow of self.
    fn clone_box<'a>(&self) -> Box<dyn Matcher + 'a> where Self: 'a;

    /// Independent snapshots when a surrounding group must branch. None keeps
    /// the current matcher in place without copying its accumulated CST.
    fn fork<'a>(&self) -> Option<Vec<Box<dyn Matcher + 'a>>> where Self: 'a {
        None
    }
}

impl<'a> Clone for Box<dyn Matcher + 'a> {
    fn clone(&self) -> Self {
        self.as_ref().clone_box()
    }
}

fn node_bound(node: &cst::Node) -> (usize, usize) {
    match node {
        cst::Node::Char(node) => (node.start, node.end),
        cst::Node::Word(node) => (node.start, node.end),
        cst::Node::Tree(node) => (node.start, node.end),
    }
}

fn production_matches(name: &str, node: &cst::Node) -> bool {
    match node {
        cst::Node::Char(node) => node.production_name == name,
        cst::Node::Word(node) => node.production_name == name,
        cst::Node::Tree(node) => node.production_name == name,
    }
}

fn terminal_matches(text: &str, node: &cst::Node) -> bool {
    match node {
        cst::Node::Char(node) => node.value.to_string() == text,
        cst::Node::Word(node) => node.value == text,
        cst::Node::Tree(_) => false,
    }
}

fn sequence_matches_all(
    grammar: &Grammar,
    nodes: &[grammar::Node],
    tokens: &[cst::Node],
) -> Option<bool> {
    // Keep every possible boundary: nullable and overlapping alternatives may
    // split the same input in several ways, even without a unique CST.
    let mut reachable = vec![0];
    for node in nodes {
        let matcher = get_matcher(grammar, node)?;
        let mut next = vec![];
        for start in reachable {
            for end in start..=tokens.len() {
                if matcher.matches_all(&tokens[start..end])? {
                    next.push(end);
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        if next.is_empty() {
            return Some(false);
        }
        reachable = next;
    }
    Some(reachable.contains(&tokens.len()))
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

    fn accumulated(&self) -> Vec<cst::Node> {
        todo!()
    }

    fn reset(& mut self) {
        self.value = None;
    }

    fn clone_box(&self) -> Box<dyn Consumer> { todo!() }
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

    fn accumulated(&self) -> Vec<cst::Node> {
        todo!()
    }

    fn reset(& mut self) {
        self.word = None;
    }

    fn clone_box(&self) -> Box<dyn Consumer> { todo!() }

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

    fn accumulated(&self) -> Vec<cst::Node> {
        todo!()
    }

    fn reset(& mut self) {}

    fn clone_box(&self) -> Box<dyn Consumer> { todo!() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    BeforeCommit,
    BeyondRead,
}

pub struct Source {
    source: String,
    cursor: usize,
    bytes_cursor: usize,
    last_char: Option<char>,
    line: usize,
    column: usize,
    last_line_last_column: usize,
    buffer: VecDeque<cst::Char>,
    buffer_cursor: usize,
    read_position: usize,
    committed: usize,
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
            buffer: VecDeque::new(),
            buffer_cursor: 0,
            read_position: 0,
            committed: 0,
        }
    }

    /// Absolute character offset of the next logical read, not a byte offset.
    pub fn position(&self) -> usize {
        self.read_position
    }

    pub fn committed(&self) -> usize {
        self.committed
    }

    /// Returned characters remain buffered until the consumer commits them.
    pub fn buffered(&self) -> &VecDeque<cst::Char> {
        &self.buffer
    }

    /// Reposition within the uncommitted portion that has already been read.
    pub fn rewind(&mut self, start: usize) -> Result<(), SourceError> {
        if start < self.committed {
            return Err(SourceError::BeforeCommit);
        }
        if start > self.cursor {
            return Err(SourceError::BeyondRead);
        }

        self.buffer_cursor = self.buffer.partition_point(|token| token.end <= start);
        self.read_position = start;
        Ok(())
    }

    /// Replay the entire uncommitted buffer.
    pub fn reset(&mut self) {
        self.buffer_cursor = 0;
        self.read_position = self.committed;
    }

    /// Release characters before end (exclusive), then resume reading at end.
    /// Any lookahead beyond end stays buffered and will be returned again.
    pub fn commit(&mut self, end: usize) -> Result<(), SourceError> {
        if end < self.committed {
            return Err(SourceError::BeforeCommit);
        }
        if end > self.read_position {
            return Err(SourceError::BeyondRead);
        }

        let count = self.buffer.partition_point(|token| token.end <= end);
        self.buffer.drain(..count);
        self.committed = end;
        self.reset();
        Ok(())
    }

    /// Commit through the current logical read position.
    pub fn commit_all(&mut self) -> Result<(), SourceError> {
        self.commit(self.read_position)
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

    pub fn get_next_char(&mut self) -> Option<cst::Char> {
        if let Some(token) = self.buffer.get(self.buffer_cursor).cloned() {
            self.buffer_cursor += 1;
            self.read_position = token.end;
            return Some(token);
        }

        let token = self.read_next_char();
        self.read_position = self.cursor;
        if let Some(token) = &token {
            self.buffer.push_back(token.clone());
            self.buffer_cursor += 1;
        }
        token
    }

    fn read_next_char(&mut self) -> Option<cst::Char> {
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

// Check every nested definition, including alternatives and group elements
// that matching might never reach. Unsupported syntax is a construction error.
fn matcher_definition_is_supported(node: &grammar::Node) -> bool {
    match node {
        grammar::Node::Empty | grammar::Node::Terminal(_) | grammar::Node::ProductionName(_) => true,
        grammar::Node::SpecialSequence(text) => SpecialSequenceMatcher::new(text).is_some(),
        grammar::Node::OneOf(nodes) | grammar::Node::Group(nodes) =>
            nodes.iter().all(matcher_definition_is_supported),
        grammar::Node::Optional(nodes) | grammar::Node::Repeated(nodes) =>
            matches!(nodes.as_slice(), [node] if matcher_definition_is_supported(node)),
        grammar::Node::Except(included, excluded) =>
            included.len() <= 1 && excluded.len() <= 1
                && included.iter().chain(excluded).all(matcher_definition_is_supported),
        _ => false,
    }
}

fn get_matcher<'a>(grammar: &'a Grammar, node: &grammar::Node) -> Option<Box<dyn Matcher + 'a >> {
    if !matcher_definition_is_supported(node) { return None; }
    let matcher :Box<dyn Matcher> = match node {
        grammar::Node::Empty =>
            Box::new(GroupMatcher::new(grammar, vec![])),
        grammar::Node::OneOf(nodes) =>
            Box::new(OneOfMatcher::new(grammar, nodes.clone())),
        grammar::Node::Except(nodes, excluded) =>
            Box::new(ExceptMatcher::new(grammar, nodes.clone(), excluded.clone())),
        grammar::Node::Repeated(nodes) => {
            let [inner] = nodes.as_slice() else { return None; };
            Box::new(RepeatedMatcher::new(grammar, inner))
        },
        grammar::Node::Group(nodes) => {
            let matcher = GroupMatcher::new(grammar, nodes.clone());
            if matcher.state.is(MatchResult::UNMATCH) { return None; }
            Box::new(matcher)
        },
        grammar::Node::Optional(nodes) => {
            let [inner] = nodes.as_slice() else { return None; };
            Box::new(OptionalMatcher::new(grammar, inner))
        },
        grammar::Node::Terminal(text) =>
            Box::new(TerminalMatcher::new(text.to_string())),
        grammar::Node::ProductionName(text) =>
            Box::new(ProductionNameMatcher::new(text.to_string())),
        grammar::Node::SpecialSequence(text) =>
            Box::new(SpecialSequenceMatcher::new(text)?),
        _ => return None
    };
    Some(matcher)
}

fn get_factor_matcher<'a>(
    grammar: &'a Grammar,
    nodes: &[grammar::Node],
) -> Option<Box<dyn Matcher + 'a>> {
    match nodes {
        [] => get_matcher(grammar, &grammar::Node::Empty),
        [node] => get_matcher(grammar, node),
        _ => None,
    }
}


#[derive(Clone)]
pub struct ProductionNameMatcher {
    production_name: String,
    result: Vec<cst::Node>,
    bound: Option<(usize, usize)>,
}

impl ProductionNameMatcher {
    fn new(production_name: String ) -> Self {
        Self{production_name, result: vec![], bound: None}
    }
}

impl Matcher for ProductionNameMatcher {
    fn matches(& mut self, token: &cst::Node) -> MatchResult {
        if !self.result.is_empty() {
            return MatchResult::MATCH;
        }

        self.bound = Some(node_bound(token));
        let matches = production_matches(&self.production_name, token);
        if matches {
            self.result.push(token.clone());
            return MatchResult::MATCH;
        }
        MatchResult::UNMATCH
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.result.is_empty() { None } else { Some(self.result.clone()) }
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        Some(matches!(tokens, [node] if production_matches(&self.production_name, node)))
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn is_unique_match(&self) -> bool {
        !self.result.is_empty()
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b> where Self: 'b {
        Box::new(self.clone())
    }

}


#[derive(Clone)]
pub struct TerminalMatcher {
    word: String,
    result: Vec<cst::Node>,
    bound: Option<(usize, usize)>,
}

impl TerminalMatcher {
    fn new(word: String) -> Self {
        Self {word, result: vec![], bound: None}
    }
}

impl Matcher for TerminalMatcher {
    fn matches(& mut self, token: &cst::Node) -> MatchResult {
        if !self.result.is_empty() {
            return MatchResult::MATCH;
        }

        self.bound = Some(node_bound(token));
        let matches = terminal_matches(&self.word, token);
        if matches {
            self.result.push(token.clone());
            return MatchResult::MATCH;
        }
        MatchResult::UNMATCH
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.result.is_empty() { None } else { Some(self.result.clone()) }
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        Some(matches!(tokens, [node] if terminal_matches(&self.word, node)))
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn is_unique_match(&self) -> bool {
        !self.result.is_empty()
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b> where Self: 'b {
        Box::new(self.clone())
    }
}


/// A grammar-defined character predicate, resolved once at construction.
#[derive(Clone)]
pub struct SpecialSequenceMatcher {
    predicate: fn(char) -> bool,
    result: Vec<cst::Node>,
    bound: Option<(usize, usize)>,
}

impl SpecialSequenceMatcher {
    fn new(description: &str) -> Option<Self> {
        let predicate: fn(char) -> bool = match description.trim() {
            "U+000A" => |value| value == '\n',
            "U+000D" => |value| value == '\r',
            "U+005C" => |value| value == '\\',
            "any unicode character" => |_| true,
            _ => return None,
        };
        Some(Self { predicate, result: vec![], bound: None })
    }

    fn accepts(&self, node: &cst::Node) -> bool {
        matches!(node, cst::Node::Char(node) if (self.predicate)(node.value))
    }
}

impl Matcher for SpecialSequenceMatcher {
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
        if self.is_unique_match() {
            return MatchResult::MATCH;
        }

        self.bound = Some(node_bound(token));
        if self.accepts(token) {
            self.result.push(token.clone());
            MatchResult::MATCH
        } else {
            MatchResult::UNMATCH
        }
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.result.is_empty() { None } else { Some(self.result.clone()) }
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        Some(matches!(tokens, [node] if self.accepts(node)))
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn is_unique_match(&self) -> bool {
        !self.result.is_empty()
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b> where Self: 'b {
        Box::new(self.clone())
    }
}


#[derive(Clone)]
pub struct OneOfMatcher<'a> {
    grammar: &'a Grammar,
    nodes: Vec<grammar::Node>,
    candidates: Vec<Box<dyn Matcher + 'a>>,
    initialized: bool,
    result: Vec<cst::Node>,
    state: MatchResult,
    bound: Option<(usize, usize)>,
}

impl<'a> OneOfMatcher <'a> {
    fn new(grammar: &'a Grammar, nodes: Vec<grammar::Node>) -> Self {
        let state = if nodes.iter().all(matcher_definition_is_supported) {
            MatchResult::NONE
        } else {
            MatchResult::UNMATCH
        };
        Self {
            grammar, nodes,
            candidates: vec![],
            initialized: false,
            result: vec![],
            state,
            bound: None,
        }
    }

    /// Exactly one alternative matched, and no alternative can continue.
    pub fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
            && self.candidates.len() == 1
            && self.candidates[0].is_unique_match()
    }

    fn initialize(&mut self) {
        if self.initialized { return; }
        self.initialized = true;
        for node in &self.nodes {
            let Some(matcher) = get_matcher(self.grammar, node) else {
                self.candidates.clear();
                self.state = MatchResult::UNMATCH;
                return;
            };
            self.candidates.push(matcher);
        }
    }
}

impl<'a> Matcher for OneOfMatcher <'a> {

    fn matches(& mut self, token: &cst::Node) -> MatchResult {
        if self.is_unique_match() {
            return MatchResult::MATCH;
        }
        if self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

        self.bound = Some(node_bound(token));

        self.initialize();

        if self.state.is(MatchResult::UNMATCH) { return self.state; }

        let mut result = MatchResult::NONE;
        self.candidates.retain_mut(|candidate| {
            let candidate_result = if candidate.is_unique_match() {
                MatchResult::MATCH
            } else {
                candidate.matches(token)
            };
            if candidate_result.contains(MatchResult::UNMATCH) {
                return false;
            }

            result |= candidate_result;
            true
        });

        self.state = if self.candidates.is_empty() {
            MatchResult::UNMATCH
        } else {
            result
        };

        if self.is_unique_match() {
            match self.candidates[0].node() {
                Some(nodes) => self.result = nodes,
                None => self.state = MatchResult::UNMATCH,
            }
        }

        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.state.is(MatchResult::UNMATCH) { return None; }
        if self.is_unique_match() { return Some(self.result.clone()); }

        self.initialize();
        if self.state.is(MatchResult::UNMATCH) { return None; }
        let mut selected = None;
        self.candidates.retain_mut(|candidate| {
            if let Some(nodes) = candidate.node() {
                selected = Some(nodes);
                true
            } else {
                false
            }
        });

        self.state = if self.candidates.is_empty() {
            MatchResult::UNMATCH
        } else {
            MatchResult::MATCH
        };

        if self.candidates.len() == 1 {
            self.result = selected?;
            Some(self.result.clone())
        } else {
            None
        }
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        if !self.nodes.iter().all(matcher_definition_is_supported) { return None; }
        for node in &self.nodes {
            if get_matcher(self.grammar, node)?.matches_all(tokens)? { return Some(true); }
        }
        Some(false)
    }

    fn is_unique_match(&self) -> bool {
        OneOfMatcher::is_unique_match(self)
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b> where Self: 'b {
        Box::new(self.clone())
    }

    fn fork<'b>(&self) -> Option<Vec<Box<dyn Matcher + 'b>>> where Self: 'b {
        if !self.initialized || self.state.is(MatchResult::UNMATCH) {
            return None;
        }
        if self.candidates.len() == 1 { return self.candidates[0].fork(); }
        Some(self.candidates.iter().flat_map(|candidate| {
            candidate.fork().unwrap_or_else(|| vec![candidate.clone_box()])
        }).collect())
    }

}


#[derive(Clone)]
struct GroupPath<'a> {
    cursor: usize,
    current: Option<Box<dyn Matcher + 'a>>,
    result: Vec<cst::Node>,
    // Original nodes examined by this element but not yet committed to its CST.
    pending: VecDeque<cst::Node>,
    checked: usize,
}

impl<'a> GroupPath<'a> {
    fn accept(&mut self, result: Vec<cst::Node>) -> bool {
        let count = result
            .last()
            .map(|last| {
                let end = node_bound(last).1;
                self.pending
                    .partition_point(|node| node_bound(node).1 <= end)
            })
            .unwrap_or(0);
        if count > self.checked || (!result.is_empty() && count == 0) {
            return false;
        }

        self.result.extend(result);
        self.pending.drain(..count);
        // Everything beyond the accepted end belongs to the next element,
        // including earlier lookahead, not just the most recent token.
        self.checked = 0;
        self.cursor += 1;
        self.current = None;
        true
    }

    fn advance_ready(&mut self, grammar: &'a Grammar, nodes: &[grammar::Node]) -> bool {
        loop {
            if self.cursor == nodes.len() {
                return true;
            }
            if self.current.is_none() {
                self.current = get_matcher(grammar, &nodes[self.cursor]);
            }
            let Some(current) = self.current.as_mut() else {
                return false;
            };
            if !current.is_unique_match() {
                return true;
            }
            let Some(result) = current.node() else {
                return false;
            };
            if !self.accept(result) {
                return false;
            }
        }
        true
    }
}

#[derive(Clone)]
pub struct GroupMatcher<'a> {
    grammar: &'a Grammar,
    nodes: Vec<grammar::Node>,
    paths: Vec<GroupPath<'a>>,
    state: MatchResult,
    bound: Option<(usize, usize)>,
}

impl<'a> GroupMatcher<'a> {
    fn new(grammar: &'a Grammar, nodes: Vec<grammar::Node>) -> Self {
        let supported = nodes.iter().all(matcher_definition_is_supported);
        let mut path = GroupPath {
            cursor: 0,
            current: None,
            result: vec![],
            pending: VecDeque::new(),
            checked: 0,
        };
        let valid = supported && path.advance_ready(grammar, &nodes);
        let complete = path.cursor == nodes.len();
        Self {
            grammar,
            nodes,
            paths: if valid { vec![path] } else { vec![] },
            state: if !valid {
                MatchResult::UNMATCH
            } else if complete {
                MatchResult::MATCH
            } else {
                MatchResult::NONE
            },
            bound: None,
        }
    }

    fn refresh_state(&mut self) {
        self.state = MatchResult::NONE;
        for path in &self.paths {
            self.state |= if path.cursor == self.nodes.len() {
                MatchResult::MATCH
            } else {
                MatchResult::PENDING
            };
        }
        if self.paths.is_empty() {
            self.state = MatchResult::UNMATCH;
        }
    }

    fn process_paths(&self, paths: Vec<GroupPath<'a>>, finalize: bool) -> Vec<GroupPath<'a>> {
        let mut work = VecDeque::from(paths);
        let mut surviving = vec![];
        while let Some(mut path) = work.pop_front() {
            if !path.advance_ready(self.grammar, &self.nodes) {
                continue;
            }
            if path.cursor == self.nodes.len() {
                surviving.push(path);
                continue;
            }

            if path.checked == path.pending.len() {
                if finalize {
                    // Closing a pending child can expose buffered input for
                    // later elements even when Source has reached EOF.
                    let result = path.current.as_mut().and_then(|current| current.node());
                    if let Some(result) = result {
                        if path.accept(result) {
                            work.push_back(path);
                        }
                    }
                } else {
                    surviving.push(path);
                }
                continue;
            }

            let Some(mut current) = path.current.take() else {
                continue;
            };
            let result = current.matches(&path.pending[path.checked]);
            path.checked += 1;
            if result.contains(MatchResult::UNMATCH) {
                continue;
            }

            if let Some(candidates) = current.fork() {
                for candidate in candidates {
                    let mut next = path.clone();
                    next.current = Some(candidate);
                    work.push_back(next);
                }
            } else {
                path.current = Some(current);
                work.push_back(path);
            }
        }
        surviving
    }
}

impl<'a> Matcher for GroupMatcher<'a> {
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

        self.bound = Some(node_bound(token));
        for path in &mut self.paths {
            // Completed paths stay frozen while pending paths consume further.
            if path.cursor != self.nodes.len() {
                path.pending.push_back(token.clone());
            }
        }
        let paths = std::mem::take(&mut self.paths);
        self.paths = self.process_paths(paths, false);
        self.refresh_state();
        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.state.is(MatchResult::UNMATCH) {
            return None;
        }
        let paths = std::mem::take(&mut self.paths);
        self.paths = self.process_paths(paths, true);
        self.refresh_state();
        if self.paths.len() == 1 {
            Some(self.paths[0].result.clone())
        } else {
            None
        }
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        if !self.nodes.iter().all(matcher_definition_is_supported) {
            return None;
        }
        sequence_matches_all(self.grammar, &self.nodes, tokens)
    }

    fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH) && self.paths.len() == 1
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b>
    where
        Self: 'b,
    {
        Box::new(self.clone())
    }

    fn fork<'b>(&self) -> Option<Vec<Box<dyn Matcher + 'b>>>
    where
        Self: 'b,
    {
        if self.paths.len() <= 1 {
            return None;
        }
        Some(
            self.paths
                .iter()
                .map(|path| {
                    let mut candidate = Self {
                        grammar: self.grammar,
                        nodes: self.nodes.clone(),
                        paths: vec![path.clone()],
                        state: self.state,
                        bound: self.bound,
                    };
                    candidate.refresh_state();
                    Box::new(candidate) as Box<dyn Matcher + 'b>
                })
                .collect(),
        )
    }
}


#[derive(Clone)]
pub struct OptionalMatcher<'a> {
    inner: Option<Box<dyn Matcher + 'a>>,
    state: MatchResult,
    result: Vec<cst::Node>,
}

impl<'a> OptionalMatcher <'a> {
    fn new(grammar: &'a Grammar, node: &grammar::Node) -> Self {
        let mut inner = get_matcher(grammar, node);
        let mut result = vec![];
        let state = match inner.as_mut() {
            Some(matcher) if matcher.is_unique_match() => match matcher.node() {
                Some(nodes) => { result = nodes; MatchResult::MATCH },
                None => MatchResult::UNMATCH,
            },
            Some(_) => MatchResult::NONE,
            None => MatchResult::UNMATCH,
        };
        Self { inner, state, result }
    }
}

impl<'a> Matcher for OptionalMatcher <'a> {
    fn matches(& mut self, token: &cst::Node) -> MatchResult {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

        let Some(inner) = self.inner.as_mut() else {
            self.state = MatchResult::UNMATCH;
            return self.state;
        };

        let result = inner.matches(token);
        self.state = if result.contains(MatchResult::UNMATCH) {
            if self.state.is(MatchResult::NONE)
                && inner.bound().is_some()
            {
                // Nothing started matching: the optional is absent.
                MatchResult::MATCH
            } else {
                // A started but incomplete optional cannot become an empty match.
                MatchResult::UNMATCH
            }
        } else if result.is(MatchResult::MATCH) && inner.is_unique_match() {
            match inner.node() {
                Some(nodes) => { self.result = nodes; MatchResult::MATCH },
                None => MatchResult::UNMATCH,
            }
        } else {
            MatchResult::PENDING
        };
        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.state.is(MatchResult::UNMATCH) { return None; }
        if self.state.is(MatchResult::MATCH) { return Some(self.result.clone()); }

        if self.state.is(MatchResult::NONE) {
            self.state = MatchResult::MATCH;
            return Some(vec![]);
        }

        match self.inner.as_mut().and_then(|matcher| matcher.node()) {
            Some(nodes) => {
                self.result = nodes;
                self.state = MatchResult::MATCH;
                Some(self.result.clone())
            },
            None => {
                self.state = MatchResult::UNMATCH;
                None
            },
        }
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.inner.as_ref().and_then(|matcher| matcher.bound())
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        let inner = self.inner.as_ref()?;
        if tokens.is_empty() { Some(true) } else { inner.matches_all(tokens) }
    }

    fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b> where Self: 'b {
        Box::new(self.clone())
    }

    fn fork<'b>(&self) -> Option<Vec<Box<dyn Matcher + 'b>>> where Self: 'b {
        if !self.state.is(MatchResult::PENDING) { return None; }
        let candidates = self.inner.as_ref()?.fork()?;
        Some(candidates.into_iter().map(|mut inner| {
            let mut candidate = Self { inner: None, state: self.state, result: self.result.clone() };
            if inner.is_unique_match() {
                match inner.node() {
                    Some(nodes) => {
                        candidate.result = nodes;
                        candidate.state = MatchResult::MATCH;
                    },
                    None => candidate.state = MatchResult::UNMATCH,
                }
            }
            candidate.inner = Some(inner);
            Box::new(candidate) as Box<dyn Matcher + 'b>
        }).collect())
    }
}


#[derive(Clone)]
pub struct RepeatedMatcher<'a> {
    grammar: &'a Grammar,
    pattern: grammar::Node,
    current: Option<Box<dyn Matcher + 'a>>,
    result: Vec<cst::Node>,
    // Nodes examined beyond the last complete occurrence, including lookahead.
    pending: VecDeque<cst::Node>,
    cursor: usize,
    state: MatchResult,
    bound: Option<(usize, usize)>,
}

impl<'a> RepeatedMatcher <'a> {
    fn new(grammar: &'a Grammar, node: &grammar::Node) -> Self {
        let mut matcher = Self {
            grammar,
            pattern: node.clone(),
            current: None,
            result: vec![],
            pending: VecDeque::new(),
            cursor: 0,
            state: MatchResult::NONE,
            bound: None,
        };
        matcher.start_occurrence();
        matcher
    }

    fn start_occurrence(&mut self) {
        self.current = get_matcher(self.grammar, &self.pattern);
        self.cursor = 0;
        self.state = MatchResult::NONE;
        match self.current.as_mut() {
            None => self.state = MatchResult::UNMATCH,
            Some(current) if current.is_unique_match() => {
                // A zero-width body must not start an endless repetition.
                self.state = match current.node() {
                    Some(nodes) if nodes.is_empty() => MatchResult::MATCH,
                    _ => MatchResult::UNMATCH,
                };
                self.current = None;
            },
            Some(_) => {},
        }
    }

    fn close(&mut self) {
        self.current = None;
        self.state = MatchResult::MATCH;
    }

    fn accept_occurrence(&mut self, nodes: Vec<cst::Node>) {
        let Some(last) = nodes.last() else {
            self.close();
            return;
        };
        let end = node_bound(last).1;
        let count = self.pending.partition_point(|node| node_bound(node).1 <= end);
        if count == 0 || count > self.cursor {
            self.state = MatchResult::UNMATCH;
            return;
        }

        self.result.extend(nodes);
        self.pending.drain(..count);
        self.start_occurrence();
    }

    fn process_pending(&mut self) {
        loop {
            if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
                return;
            }
            if self.cursor == self.pending.len() {
                // The repetition may stop at its complete prefix or continue.
                self.state = MatchResult::MATCH | MatchResult::PENDING;
                return;
            }

            let token = &self.pending[self.cursor];
            self.cursor += 1;
            let Some(current) = self.current.as_mut() else {
                self.state = MatchResult::UNMATCH;
                return;
            };
            let result = current.matches(token);
            if result.contains(MatchResult::UNMATCH) {
                // Do not restart after a failed partial occurrence: its entire
                // suffix must remain available after the last complete prefix.
                self.close();
                return;
            }
            if result.is(MatchResult::MATCH) && current.is_unique_match() {
                match current.node() {
                    Some(nodes) => self.accept_occurrence(nodes),
                    None => { self.state = MatchResult::UNMATCH; return; },
                }
            }
        }
    }
}

impl<'a> Matcher for RepeatedMatcher <'a> {
    fn matches(& mut self, token: &cst::Node) -> MatchResult {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

        self.bound = Some(node_bound(token));
        self.pending.push_back(token.clone());
        self.process_pending();
        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        loop {
            if self.state.is(MatchResult::UNMATCH) { return None; }
            if self.state.is(MatchResult::MATCH) { return Some(self.result.clone()); }
            if self.pending.is_empty() {
                self.close();
                return Some(self.result.clone());
            }

            match self.current.as_mut().and_then(|current| current.node()) {
                Some(nodes) => self.accept_occurrence(nodes),
                None => self.close(),
            }
            self.process_pending();
        }
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        let matcher = get_matcher(self.grammar, &self.pattern)?;
        let mut reachable = vec![false; tokens.len() + 1];
        reachable[0] = true;
        for start in 0..tokens.len() {
            if !reachable[start] { continue; }
            // Empty occurrences cannot advance a boundary. Zero occurrences
            // are already represented by reachable[0].
            for end in start + 1..=tokens.len() {
                if matcher.matches_all(&tokens[start..end])? {
                    reachable[end] = true;
                }
            }
        }
        Some(reachable[tokens.len()])
    }

    fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b> where Self: 'b {
        Box::new(self.clone())
    }
}


/// Build the included CST, then reject it if the excluded matcher recognizes
/// exactly its original input. Excluded CST ambiguity does not affect membership.
#[derive(Clone)]
pub struct ExceptMatcher<'a> {
    included: Option<Box<dyn Matcher + 'a>>,
    excluded: Option<Box<dyn Matcher + 'a>>,
    input: Vec<cst::Node>,
    result: Vec<cst::Node>,
    state: MatchResult,
    bound: Option<(usize, usize)>,
}

impl<'a> ExceptMatcher <'a> {
    fn new(grammar: &'a Grammar, nodes: Vec<grammar::Node>, excluded: Vec<grammar::Node>) -> Self {
        let included = get_factor_matcher(grammar, &nodes);
        let excluded = get_factor_matcher(grammar, &excluded);
        let state = if included.is_some() && excluded.is_some() {
            MatchResult::NONE
        } else {
            MatchResult::UNMATCH
        };
        Self { included, excluded, input: vec![], result: vec![], state, bound: None }
    }

    fn validate(&mut self, nodes: Vec<cst::Node>) {
        let count = nodes.last().map(|last| {
            let end = node_bound(last).1;
            self.input.partition_point(|node| node_bound(node).1 <= end)
        }).unwrap_or(0);

        // Check the original accepted input, not a rebuilt CST and not lookahead.
        let excluded = self.excluded.as_ref()
            .and_then(|matcher| matcher.matches_all(&self.input[..count]));
        self.state = match excluded {
            Some(false) => { self.result = nodes; MatchResult::MATCH },
            Some(true) | None => MatchResult::UNMATCH,
        };
    }
}

impl<'a> Matcher for ExceptMatcher <'a> {
    fn matches(& mut self, token: &cst::Node) -> MatchResult {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

        let Some(included) = self.included.as_mut() else {
            self.state = MatchResult::UNMATCH;
            return self.state;
        };
        self.bound = Some(node_bound(token));
        self.input.push(token.clone());
        let result = included.matches(token);
        if result.contains(MatchResult::UNMATCH) {
            self.state = MatchResult::UNMATCH;
        } else if result.is(MatchResult::MATCH) && included.is_unique_match() {
            match included.node() {
                Some(nodes) => self.validate(nodes),
                None => self.state = MatchResult::UNMATCH,
            }
        } else {
            self.state = MatchResult::PENDING;
        }
        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.state.is(MatchResult::UNMATCH) { return None; }
        if self.state.is(MatchResult::MATCH) { return Some(self.result.clone()); }

        match self.included.as_mut().and_then(|matcher| matcher.node()) {
            Some(nodes) => self.validate(nodes),
            None => self.state = MatchResult::UNMATCH,
        }
        if self.state.is(MatchResult::MATCH) { Some(self.result.clone()) } else { None }
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        if !self.included.as_ref()?.matches_all(tokens)? { return Some(false); }
        self.excluded.as_ref()?.matches_all(tokens).map(|excluded| !excluded)
    }

    fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
    }

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b> where Self: 'b {
        Box::new(self.clone())
    }

    fn fork<'b>(&self) -> Option<Vec<Box<dyn Matcher + 'b>>> where Self: 'b {
        if !self.state.is(MatchResult::PENDING) { return None; }
        let candidates = self.included.as_ref()?.fork()?;
        Some(candidates.into_iter().filter_map(|mut included| {
            let mut candidate = Self {
                included: None, excluded: self.excluded.clone(), input: self.input.clone(),
                result: self.result.clone(), state: self.state, bound: self.bound,
            };
            if included.is_unique_match() {
                match included.node() {
                    Some(nodes) => candidate.validate(nodes),
                    None => candidate.state = MatchResult::UNMATCH,
                }
            }
            candidate.included = Some(included);
            if candidate.state.is(MatchResult::UNMATCH) { None }
            else { Some(Box::new(candidate) as Box<dyn Matcher + 'b>) }
        }).collect())
    }
}
