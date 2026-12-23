use std::{
    char,
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
};

use crate::{
    cst::{self},
    grammar::{self, Grammar, Node, Term},
};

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

#[cfg(test)]
mod tree_tests;

#[cfg(test)]
mod word_tests;

#[cfg(test)]
mod parser_tests;

#[cfg(test)]
mod expression_tests;

mod native;
mod parser;
pub use parser::{ParseError, Parser};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Consumed,
    /// Nodes consumed; more characters are needed to complete the production.
    Pending,
    Unmatched,
    Rejected,
    Complete,
}

pub trait Consumer {
    fn consume(&mut self, token: &cst::Node) -> State;
    fn is_valid(&self) -> bool;
    fn get(&self) -> Option<cst::Node>;
    fn accumulated(&self) -> Vec<cst::Node>;
    fn reset(&mut self);
    fn clone_box<'a>(&self) -> Box<dyn Consumer + 'a>
    where
        Self: 'a;
}

impl<'a> Clone for Box<dyn Consumer + 'a> {
    fn clone(&self) -> Self {
        self.as_ref().clone_box()
    }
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
    fn matches(&mut self, token: &cst::Node) -> MatchResult;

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

    /// Named nodes that the current paths can accept next. Parser uses this
    /// to schedule lower stages; matching still consumes their completed CSTs.
    fn expected_productions(&self) -> HashSet<String> {
        HashSet::new()
    }

    /// Whether a primitive input can advance a live path. Completed prefixes
    /// are published separately; they do not consume arbitrary lookahead.
    fn accepts_primitive(&self, _token: &cst::Node) -> bool {
        false
    }

    /// Keep nullable stopping paths when the parser needs complete alternatives.
    fn enable_alternatives(&mut self) {}

    /// Deep-copy matching state without tying the copy to the borrow of self.
    fn clone_box<'a>(&self) -> Box<dyn Matcher + 'a>
    where
        Self: 'a;

    /// Independent snapshots when a surrounding group must branch. None keeps
    /// the current matcher in place without copying its accumulated CST.
    fn fork<'a>(&self) -> Option<Vec<Box<dyn Matcher + 'a>>>
    where
        Self: 'a,
    {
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

#[derive(Clone)]
pub struct CharConsumer<'a> {
    value: Option<cst::Node>,
    alternatives: Vec<cst::Node>,
    grammar: &'a Grammar,
}

impl<'a> CharConsumer<'a> {
    fn new(grammar: &'a Grammar) -> Self {
        Self {
            grammar,
            value: None,
            alternatives: vec![],
        }
    }
}

impl<'a> Consumer for CharConsumer<'a> {
    fn consume(&mut self, node: &cst::Node) -> State {
        if self.is_valid() {
            return State::Unmatched;
        }

        match &node {
            cst::Node::Char(token) => {
                let term = Term::Terminal(token.value.to_string());
                let candidates = match self.grammar.index.get(&term) {
                    Some(candidates) => candidates,
                    _ => return State::Rejected,
                };

                let mut candidates: Vec<_> = candidates.iter().collect();
                candidates.sort_unstable();
                for production_name in candidates {
                    if let Some(production) = self.grammar.chars.get(production_name) {
                        let mut char_token = token.clone();
                        char_token.production_name = production.name.clone();

                        self.alternatives.push(cst::Node::Char(char_token));
                    }
                }
                self.value = self.alternatives.first().cloned();
                if self.value.is_some() {
                    return State::Complete;
                }
            }
            _ => return State::Unmatched,
        }

        State::Unmatched
    }

    fn is_valid(&self) -> bool {
        match &self.value {
            Some(cst::Node::Char(token)) => !token.production_name.is_empty(),
            _ => false,
        }
    }

    fn get(&self) -> Option<cst::Node> {
        self.value.clone()
    }

    fn accumulated(&self) -> Vec<cst::Node> {
        self.value.iter().cloned().collect()
    }

    fn reset(&mut self) {
        self.value = None;
        self.alternatives.clear();
    }

    fn clone_box<'b>(&self) -> Box<dyn Consumer + 'b>
    where
        Self: 'b,
    {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
pub struct WordConsumer<'a> {
    grammar: &'a Grammar,
    word: Option<cst::Word>,
    nodes: Vec<cst::Node>,
    prefixes: Rc<HashSet<String>>,
    words: Rc<HashSet<String>>,
    checkpoint: Option<cst::Word>,
    initialized: bool,
    state: State,
}

impl<'a> WordConsumer<'a> {
    fn new(grammar: &'a Grammar) -> Self {
        fn collect(node: &Node, words: &mut HashSet<String>) {
            match node {
                Node::Terminal(text) if text.chars().count() > 1 => {
                    words.insert(text.clone());
                }
                Node::OneOf(nodes)
                | Node::Group(nodes)
                | Node::Optional(nodes)
                | Node::Repeated(nodes)
                | Node::Sequence(nodes) => {
                    for node in nodes {
                        collect(node, words);
                    }
                }
                Node::Except(left, right) => {
                    for node in left.iter().chain(right) {
                        collect(node, words);
                    }
                }
                _ => {}
            }
        }
        let mut words = HashSet::new();
        for production in grammar
            .identifiers
            .values()
            .chain(grammar.assembled.values())
            .chain(grammar.syntaxical.values())
        {
            for node in &production.children {
                collect(node, &mut words);
            }
        }
        let mut prefixes = HashSet::new();
        for text in &words {
            for (offset, _) in text.char_indices().skip(1) {
                prefixes.insert(text[..offset].to_owned());
            }
        }
        Self {
            grammar,
            word: None,
            nodes: vec![],
            prefixes: Rc::new(prefixes),
            words: Rc::new(words),
            checkpoint: None,
            initialized: false,
            state: State::Consumed,
        }
    }

    /// Close at the last unique complete word; preserve later prefix nodes for replay.
    pub fn finish(&mut self) -> State {
        if self.state == State::Rejected {
            return State::Rejected;
        }
        self.initialized = true;
        self.state = if let Some(word) = &self.checkpoint {
            self.word = Some(word.clone());
            State::Complete
        } else {
            State::Unmatched
        };
        self.state.clone()
    }
}

impl<'a> Consumer for WordConsumer<'a> {
    fn consume(&mut self, node: &cst::Node) -> State {
        if self.is_valid() {
            return State::Unmatched;
        }
        if self.initialized && matches!(self.state, State::Unmatched | State::Rejected) {
            return self.state.clone();
        }

        let token = match node {
            cst::Node::Char(token) => token,
            _ => return State::Unmatched,
        };

        self.initialized = true;
        let mut value = self
            .word
            .as_ref()
            .map(|word| word.value.clone())
            .unwrap_or_default();
        value.push(token.value);
        let names: Vec<_> = self
            .grammar
            .index
            .get(&Term::Terminal(value.clone()))
            .into_iter()
            .flatten()
            .filter(|name| self.grammar.identifiers.contains_key(*name))
            .collect();
        let extends = self.prefixes.contains(&value);
        let exact = self.words.contains(&value);
        if !exact && !extends {
            // This node was not accepted. The caller forwards it separately
            // from accumulated(), or replays it after the checkpoint's end.
            return self.finish();
        }

        let word = self.word.get_or_insert_with(|| cst::Word {
            value: String::new(),
            production_name: String::new(),
            start: token.start,
            end: token.end,
            line: token.line,
            column: token.column,
        });
        word.value = value;
        word.end = token.end;
        self.nodes.push(node.clone());
        if exact && names.len() <= 1 {
            let mut checkpoint = word.clone();
            checkpoint.production_name = names
                .first()
                .map(|name| (*name).clone())
                .unwrap_or_default();
            self.checkpoint = Some(checkpoint);
        }
        self.state = if extends {
            State::Pending
        } else if exact && names.len() <= 1 {
            return self.finish();
        } else {
            State::Rejected
        };
        self.state.clone()
    }

    fn is_valid(&self) -> bool {
        self.state == State::Complete && self.word.is_some()
    }

    fn get(&self) -> Option<cst::Node> {
        if !self.is_valid() {
            return None;
        }
        self.word.clone().map(cst::Node::Word)
    }

    fn accumulated(&self) -> Vec<cst::Node> {
        self.nodes.clone()
    }

    fn reset(&mut self) {
        self.word = None;
        self.nodes.clear();
        self.checkpoint = None;
        self.initialized = false;
        self.state = State::Consumed;
    }

    fn clone_box<'b>(&self) -> Box<dyn Consumer + 'b>
    where
        Self: 'b,
    {
        Box::new(self.clone())
    }
}

#[derive(Clone)]
struct TreeCandidate<'a> {
    name: String,
    matcher: Box<dyn Matcher + 'a>,
    state: MatchResult,
    tree: Option<cst::Node>,
}

/// One construction stage. Inputs remain CST nodes: production-name matchers
/// do not descend into or reparse constructions built by earlier stages.
#[derive(Clone)]
pub struct TreeConsumer<'a> {
    grammar: &'a Grammar,
    productions: &'a HashMap<String, grammar::Production>,
    production: Option<&'a grammar::Production>,
    nodes: Vec<cst::Node>,
    candidates: Vec<TreeCandidate<'a>>,
    initialized: bool,
    state: State,
    result: Option<cst::Node>,
    exhaustive: bool,
}

impl<'a> TreeConsumer<'a> {
    /// Assemble productions after the character and word stages.
    pub fn new(grammar: &'a Grammar) -> Self {
        Self::with_productions(grammar, &grammar.assembled)
    }

    /// Use a different production set, such as grammar.syntaxical for the
    /// final stage, without mixing candidates from different stages.
    pub fn with_productions(
        grammar: &'a Grammar,
        productions: &'a HashMap<String, grammar::Production>,
    ) -> Self {
        Self {
            grammar,
            productions,
            production: None,
            nodes: vec![],
            candidates: vec![],
            initialized: false,
            state: State::Unmatched,
            result: None,
            exhaustive: false,
        }
    }

    /// Keep a production's candidates separate while Parser resolves context
    /// across stages, rather than choosing between overlapping productions here.
    fn with_production(grammar: &'a Grammar, production: &'a grammar::Production) -> Self {
        let mut consumer = Self::new(grammar);
        consumer.production = Some(production);
        consumer.exhaustive = true;
        consumer
    }

    fn initialize(&mut self, node: &cst::Node) -> bool {
        self.initialized = true;
        let mut names = HashSet::new();
        let (production_name, text) = match node {
            cst::Node::Char(node) => (node.production_name.as_str(), Some(node.value.to_string())),
            cst::Node::Word(node) => (node.production_name.as_str(), Some(node.value.clone())),
            cst::Node::Tree(node) => (node.production_name.as_str(), None),
        };
        if !production_name.is_empty() {
            if let Some(indexed) = self
                .grammar
                .index
                .get(&Term::ProductionName(production_name.into()))
            {
                names.extend(indexed.iter());
            }
        }
        if let Some(text) = text {
            if let Some(indexed) = self.grammar.index.get(&Term::Terminal(text)) {
                names.extend(indexed.iter());
            }
        }
        names.extend(self.grammar.resolvable.iter());
        let mut productions: Vec<_> = names
            .into_iter()
            .filter_map(|name| match self.production {
                Some(production) => (production.name == *name).then_some(production),
                None => self.productions.get(name),
            })
            .collect();
        productions.sort_unstable_by(|left, right| left.name.cmp(&right.name));
        for production in productions {
            let Some(mut matcher) = get_factor_matcher(self.grammar, &production.children) else {
                // A construction failure cannot silently remove an alternative.
                self.candidates.clear();
                self.state = State::Rejected;
                return false;
            };
            if self.exhaustive {
                matcher.enable_alternatives();
            }
            self.candidates.push(TreeCandidate {
                name: production.name.clone(),
                matcher,
                state: MatchResult::NONE,
                tree: None,
            });
        }
        true
    }

    fn make_tree(name: &str, nodes: Vec<cst::Node>) -> Option<cst::Node> {
        // A stage must accept some input before it can emit a construction.
        let first = nodes.first()?;
        let (start, line, column) = match first {
            cst::Node::Char(node) => (node.start, node.line, node.column),
            cst::Node::Word(node) => (node.start, node.line, node.column),
            cst::Node::Tree(node) => (node.start, node.line, node.column),
        };
        let end = node_bound(nodes.last()?).1;
        Some(cst::Node::Tree(cst::Tree {
            production_name: name.into(),
            subtrees: nodes.into(),
            start,
            end,
            line,
            column,
        }))
    }

    fn settle(&mut self, empty: State) -> State {
        self.state = if self.candidates.is_empty() {
            empty
        } else if self
            .candidates
            .iter()
            .all(|candidate| candidate.state.is(MatchResult::MATCH))
        {
            if self.candidates.len() == 1 && self.candidates[0].tree.is_some() {
                self.result = self.candidates[0].tree.clone();
                State::Complete
            } else {
                // Several closed constructions, including ambiguity inside a
                // single production, cannot become unique with more input.
                State::Rejected
            }
        } else {
            State::Pending
        };
        self.state.clone()
    }

    /// Finalize pending candidates at EOF or an explicit construction boundary.
    /// Does not read Source, commit input, or invent an extra node.
    pub fn finish(&mut self) -> State {
        if !self.initialized {
            self.initialized = true;
            return State::Unmatched;
        }
        if self.state != State::Pending {
            return self.state.clone();
        }

        let mut completed = vec![];
        for candidate in std::mem::take(&mut self.candidates) {
            if candidate.tree.is_some() {
                completed.push(candidate);
                continue;
            }
            // Resolve independent branches so two complete CSTs cannot be
            // mistaken for an incomplete alternative and silently discarded.
            let branches = candidate
                .matcher
                .fork()
                .unwrap_or_else(|| vec![candidate.matcher.clone_box()]);
            for mut matcher in branches {
                if let Some(nodes) = matcher.node() {
                    if let Some(tree) = Self::make_tree(&candidate.name, nodes) {
                        completed.push(TreeCandidate {
                            name: candidate.name.clone(),
                            matcher,
                            state: MatchResult::MATCH,
                            tree: Some(tree),
                        });
                    }
                }
            }
        }
        self.candidates = completed;
        self.settle(State::Rejected)
    }
}

impl<'a> Consumer for TreeConsumer<'a> {
    fn consume(&mut self, node: &cst::Node) -> State {
        if self.is_valid() {
            return State::Unmatched;
        }
        if self.initialized && self.state != State::Pending {
            return self.state.clone();
        }
        let started = self.initialized;
        self.nodes.push(node.clone());
        if !self.initialized && !self.initialize(node) {
            return self.state.clone();
        }

        self.candidates.retain_mut(|candidate| {
            // Closed candidates keep their CST and never consume lookahead.
            if !candidate.state.is(MatchResult::MATCH) {
                candidate.state = candidate.matcher.matches(node);
            }
            if candidate.state.contains(MatchResult::UNMATCH) {
                return false;
            }
            if candidate.state.is(MatchResult::MATCH) && candidate.matcher.is_unique_match() {
                if candidate.tree.is_none() {
                    candidate.tree = candidate
                        .matcher
                        .node()
                        .and_then(|nodes| Self::make_tree(&candidate.name, nodes));
                }
                return candidate.tree.is_some();
            }
            true
        });
        self.settle(if started {
            State::Rejected
        } else {
            State::Unmatched
        })
    }

    fn is_valid(&self) -> bool {
        self.state == State::Complete && self.result.is_some()
    }

    fn get(&self) -> Option<cst::Node> {
        self.result.clone()
    }

    /// Original input checked by this stage, including any unaccepted lookahead.
    fn accumulated(&self) -> Vec<cst::Node> {
        self.nodes.clone()
    }

    fn reset(&mut self) {
        self.nodes.clear();
        self.candidates.clear();
        self.initialized = false;
        self.state = State::Unmatched;
        self.result = None;
    }

    fn clone_box<'b>(&self) -> Box<dyn Consumer + 'b>
    where
        Self: 'b,
    {
        Box::new(self.clone())
    }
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
    skip_comments: bool,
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
            skip_comments: true,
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

    fn inc_cursor(&mut self) {
        if let Some(last_char) = self.last_char {
            self.bytes_cursor += last_char.len_utf8();
            self.cursor += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.source[self.bytes_cursor..].chars().next()
    }

    fn peek_at(&mut self, offset: usize) -> Option<char> {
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

    fn dropn(&mut self, n: usize) {
        let mut i = 0;
        while i < n {
            _ = self.consume();
            i += 1;
        }
    }

    fn consume_comment_line(&mut self) {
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
                if self.skip_comments
                    && c == '/'
                    && self.peek_at(c.len_utf8()).unwrap_or('\0') == '/'
                {
                    self.consume_comment_line();
                    continue;
                }
                let start = self.cursor;
                return self.consume().map(|value| cst::Char {
                    value,
                    production_name: String::new(),
                    start,
                    end: self.cursor,
                    line: self.line,
                    column: self.column,
                });
            }
            return None;
        }
    }
}

// Check every nested definition, including alternatives and group elements
// that matching might never reach. Unsupported syntax is a construction error.
fn matcher_definition_is_supported(node: &grammar::Node) -> bool {
    match node {
        grammar::Node::Empty | grammar::Node::Terminal(_) | grammar::Node::ProductionName(_) => {
            true
        }
        grammar::Node::SpecialSequence(text) => {
            text.trim() == native::BODY_PATTERN || SpecialSequenceMatcher::new(text).is_some()
        }
        grammar::Node::OneOf(nodes) | grammar::Node::Group(nodes) => {
            nodes.iter().all(matcher_definition_is_supported)
        }
        grammar::Node::Optional(nodes) | grammar::Node::Repeated(nodes) => {
            matches!(nodes.as_slice(), [node] if matcher_definition_is_supported(node))
        }
        grammar::Node::Except(included, excluded) => {
            included.len() <= 1
                && excluded.len() <= 1
                && included
                    .iter()
                    .chain(excluded)
                    .all(matcher_definition_is_supported)
        }
        _ => false,
    }
}

fn get_matcher<'a>(grammar: &'a Grammar, node: &grammar::Node) -> Option<Box<dyn Matcher + 'a>> {
    if !matcher_definition_is_supported(node) {
        return None;
    }
    let matcher: Box<dyn Matcher> = match node {
        grammar::Node::Empty => Box::new(GroupMatcher::new(grammar, vec![])),
        grammar::Node::OneOf(nodes) => Box::new(OneOfMatcher::new(grammar, nodes.clone())),
        grammar::Node::Except(nodes, excluded) => {
            Box::new(ExceptMatcher::new(grammar, nodes.clone(), excluded.clone()))
        }
        grammar::Node::Repeated(nodes) => {
            let [inner] = nodes.as_slice() else {
                return None;
            };
            Box::new(RepeatedMatcher::new(grammar, inner))
        }
        grammar::Node::Group(nodes) => {
            let matcher = GroupMatcher::new(grammar, nodes.clone());
            if matcher.state.is(MatchResult::UNMATCH) {
                return None;
            }
            Box::new(matcher)
        }
        grammar::Node::Optional(nodes) => {
            let [inner] = nodes.as_slice() else {
                return None;
            };
            Box::new(OptionalMatcher::new(grammar, inner))
        }
        grammar::Node::Terminal(text) => Box::new(TerminalMatcher::new(text.to_string())),
        grammar::Node::ProductionName(text) => {
            Box::new(ProductionNameMatcher::new(text.to_string()))
        }
        grammar::Node::SpecialSequence(text) if text.trim() == native::BODY_PATTERN => {
            Box::new(ProductionNameMatcher::new(native::BODY_TOKEN.into()))
        }
        grammar::Node::SpecialSequence(text) => Box::new(SpecialSequenceMatcher::new(text)?),
        _ => return None,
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
    fn new(production_name: String) -> Self {
        Self {
            production_name,
            result: vec![],
            bound: None,
        }
    }
}

impl Matcher for ProductionNameMatcher {
    fn expected_productions(&self) -> HashSet<String> {
        if self.is_unique_match() {
            HashSet::new()
        } else {
            [self.production_name.clone()].into()
        }
    }
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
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
        if self.result.is_empty() {
            None
        } else {
            Some(self.result.clone())
        }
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

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b>
    where
        Self: 'b,
    {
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
        Self {
            word,
            result: vec![],
            bound: None,
        }
    }
}

impl Matcher for TerminalMatcher {
    fn accepts_primitive(&self, token: &cst::Node) -> bool {
        !self.is_unique_match() && terminal_matches(&self.word, token)
    }
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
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
        if self.result.is_empty() {
            None
        } else {
            Some(self.result.clone())
        }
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

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b>
    where
        Self: 'b,
    {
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
        Some(Self {
            predicate,
            result: vec![],
            bound: None,
        })
    }

    fn accepts(&self, node: &cst::Node) -> bool {
        matches!(node, cst::Node::Char(node) if (self.predicate)(node.value))
    }
}

impl Matcher for SpecialSequenceMatcher {
    fn accepts_primitive(&self, token: &cst::Node) -> bool {
        !self.is_unique_match() && self.accepts(token)
    }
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
        if self.result.is_empty() {
            None
        } else {
            Some(self.result.clone())
        }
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

    fn clone_box<'b>(&self) -> Box<dyn Matcher + 'b>
    where
        Self: 'b,
    {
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
    exhaustive: bool,
}

impl<'a> OneOfMatcher<'a> {
    fn new(grammar: &'a Grammar, nodes: Vec<grammar::Node>) -> Self {
        let state = if nodes.iter().all(matcher_definition_is_supported) {
            MatchResult::NONE
        } else {
            MatchResult::UNMATCH
        };
        Self {
            grammar,
            nodes,
            candidates: vec![],
            initialized: false,
            result: vec![],
            state,
            bound: None,
            exhaustive: false,
        }
    }

    /// Exactly one alternative matched, and no alternative can continue.
    pub fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
            && self.candidates.len() == 1
            && self.candidates[0].is_unique_match()
    }

    fn initialize(&mut self) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        for node in &self.nodes {
            let Some(mut matcher) = get_matcher(self.grammar, node) else {
                self.candidates.clear();
                self.state = MatchResult::UNMATCH;
                return;
            };
            if self.exhaustive {
                matcher.enable_alternatives();
            }
            self.candidates.push(matcher);
        }
    }
}

impl<'a> Matcher for OneOfMatcher<'a> {
    fn accepts_primitive(&self, token: &cst::Node) -> bool {
        let mut snapshot = self.clone();
        snapshot.initialize();
        snapshot
            .candidates
            .iter()
            .any(|c| c.accepts_primitive(token))
    }
    fn enable_alternatives(&mut self) {
        self.exhaustive = true;
        for candidate in &mut self.candidates {
            candidate.enable_alternatives();
        }
    }
    fn expected_productions(&self) -> HashSet<String> {
        let mut snapshot = self.clone();
        snapshot.initialize();
        snapshot
            .candidates
            .iter()
            .flat_map(|candidate| candidate.expected_productions())
            .collect()
    }

    fn matches(&mut self, token: &cst::Node) -> MatchResult {
        if self.is_unique_match() {
            return MatchResult::MATCH;
        }
        if self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

        self.bound = Some(node_bound(token));

        self.initialize();

        if self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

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
        if self.state.is(MatchResult::UNMATCH) {
            return None;
        }
        if self.is_unique_match() {
            return Some(self.result.clone());
        }

        self.initialize();
        if self.state.is(MatchResult::UNMATCH) {
            return None;
        }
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
        if !self.nodes.iter().all(matcher_definition_is_supported) {
            return None;
        }
        for node in &self.nodes {
            if get_matcher(self.grammar, node)?.matches_all(tokens)? {
                return Some(true);
            }
        }
        Some(false)
    }

    fn is_unique_match(&self) -> bool {
        OneOfMatcher::is_unique_match(self)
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
        if !self.initialized || self.state.is(MatchResult::UNMATCH) {
            return None;
        }
        if self.candidates.len() == 1 {
            return self.candidates[0].fork();
        }
        Some(
            self.candidates
                .iter()
                .flat_map(|candidate| {
                    candidate
                        .fork()
                        .unwrap_or_else(|| vec![candidate.clone_box()])
                })
                .collect(),
        )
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

    fn advance_ready(
        &mut self,
        grammar: &'a Grammar,
        nodes: &[grammar::Node],
        exhaustive: bool,
    ) -> bool {
        loop {
            if self.cursor == nodes.len() {
                return true;
            }
            if self.current.is_none() {
                self.current = get_matcher(grammar, &nodes[self.cursor]);
                if exhaustive {
                    if let Some(current) = &mut self.current {
                        current.enable_alternatives();
                    }
                }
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
    }
}

#[derive(Clone)]
pub struct GroupMatcher<'a> {
    grammar: &'a Grammar,
    nodes: Vec<grammar::Node>,
    paths: Vec<GroupPath<'a>>,
    state: MatchResult,
    bound: Option<(usize, usize)>,
    exhaustive: bool,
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
        let valid = supported && path.advance_ready(grammar, &nodes, false);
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
            exhaustive: false,
        }
    }

    fn refresh_state(&mut self) {
        if self
            .paths
            .iter()
            .any(|path| path.cursor == self.nodes.len() && !path.result.is_empty())
        {
            self.paths
                .retain(|path| path.cursor != self.nodes.len() || !path.result.is_empty());
        }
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
            if !path.advance_ready(self.grammar, &self.nodes, self.exhaustive) {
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
            // Nullable alternatives must be split before the next node is
            // offered, so a following required element can consume that node.
            if let Some(candidates) = current.fork() {
                for candidate in candidates {
                    let mut next = path.clone();
                    next.current = Some(candidate);
                    work.push_back(next);
                }
                continue;
            }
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
    fn accepts_primitive(&self, token: &cst::Node) -> bool {
        for path in &self.paths {
            let Some(current) = &path.current else {
                continue;
            };
            if current.accepts_primitive(token) {
                return true;
            }
            let can_complete = current
                .fork()
                .unwrap_or_else(|| vec![current.clone_box()])
                .into_iter()
                .any(|mut branch| branch.node().is_some());
            if !can_complete {
                continue;
            }
            for node in &self.nodes[path.cursor + 1..] {
                let Some(mut matcher) = get_matcher(self.grammar, node) else {
                    break;
                };
                if matcher.accepts_primitive(token) {
                    return true;
                }
                if matcher.node().is_none() {
                    break;
                }
            }
        }
        false
    }
    fn enable_alternatives(&mut self) {
        self.exhaustive = true;
        for path in &mut self.paths {
            if let Some(current) = &mut path.current {
                current.enable_alternatives();
            }
        }
    }
    fn expected_productions(&self) -> HashSet<String> {
        let mut expected = HashSet::new();
        for path in &self.paths {
            let Some(current) = &path.current else {
                continue;
            };
            expected.extend(current.expected_productions());
            // Several complete alternatives can make node() ambiguous even
            // though the following group element is reachable. Keep scheduling
            // that element; only the full CST may resolve the ambiguity.
            let can_complete = current
                .fork()
                .unwrap_or_else(|| vec![current.clone_box()])
                .into_iter()
                .any(|mut branch| branch.node().is_some());
            if !can_complete {
                continue;
            }
            for node in &self.nodes[path.cursor + 1..] {
                let Some(mut matcher) = get_matcher(self.grammar, node) else {
                    break;
                };
                expected.extend(matcher.expected_productions());
                if matcher.node().is_none() {
                    break;
                }
            }
        }
        expected
    }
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
                        exhaustive: self.exhaustive,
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
    forked: bool,
    exhaustive: bool,
}

impl<'a> OptionalMatcher<'a> {
    fn new(grammar: &'a Grammar, node: &grammar::Node) -> Self {
        let mut inner = get_matcher(grammar, node);
        let mut result = vec![];
        let state = match inner.as_mut() {
            Some(matcher) if matcher.is_unique_match() => match matcher.node() {
                Some(nodes) => {
                    result = nodes;
                    MatchResult::MATCH
                }
                None => MatchResult::UNMATCH,
            },
            Some(_) => MatchResult::NONE,
            None => MatchResult::UNMATCH,
        };
        Self {
            inner,
            state,
            result,
            forked: false,
            exhaustive: false,
        }
    }
}

impl<'a> Matcher for OptionalMatcher<'a> {
    fn accepts_primitive(&self, token: &cst::Node) -> bool {
        !self.state.is(MatchResult::MATCH)
            && !self.state.is(MatchResult::UNMATCH)
            && self
                .inner
                .as_ref()
                .is_some_and(|inner| inner.accepts_primitive(token))
    }
    fn enable_alternatives(&mut self) {
        self.exhaustive = true;
        if let Some(inner) = &mut self.inner {
            inner.enable_alternatives();
        }
    }
    fn expected_productions(&self) -> HashSet<String> {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            HashSet::new()
        } else {
            self.inner
                .as_ref()
                .map(|inner| inner.expected_productions())
                .unwrap_or_default()
        }
    }
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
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
                && !(self.exhaustive && self.forked)
            {
                // Nothing started matching: the optional is absent.
                MatchResult::MATCH
            } else {
                // A started but incomplete optional cannot become an empty match.
                MatchResult::UNMATCH
            }
        } else if result.is(MatchResult::MATCH) && inner.is_unique_match() {
            match inner.node() {
                Some(nodes) => {
                    self.result = nodes;
                    MatchResult::MATCH
                }
                None => MatchResult::UNMATCH,
            }
        } else {
            MatchResult::PENDING
        };
        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        if self.state.is(MatchResult::UNMATCH) {
            return None;
        }
        if self.state.is(MatchResult::MATCH) {
            return Some(self.result.clone());
        }

        if self.state.is(MatchResult::NONE) {
            self.state = MatchResult::MATCH;
            return Some(vec![]);
        }

        match self.inner.as_mut().and_then(|matcher| matcher.node()) {
            Some(nodes) => {
                self.result = nodes;
                self.state = MatchResult::MATCH;
                Some(self.result.clone())
            }
            None => {
                self.state = MatchResult::UNMATCH;
                None
            }
        }
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.inner.as_ref().and_then(|matcher| matcher.bound())
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        let inner = self.inner.as_ref()?;
        if tokens.is_empty() {
            Some(true)
        } else {
            inner.matches_all(tokens)
        }
    }

    fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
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
        if self.exhaustive && self.state.is(MatchResult::NONE) && !self.forked {
            let mut absent = self.clone();
            absent.state = MatchResult::MATCH;
            absent.forked = true;
            let mut present = self.clone();
            present.forked = true;
            return Some(vec![Box::new(absent), Box::new(present)]);
        }
        if !self.state.is(MatchResult::PENDING) {
            return None;
        }
        let candidates = self.inner.as_ref()?.fork()?;
        Some(
            candidates
                .into_iter()
                .map(|mut inner| {
                    let mut candidate = Self {
                        inner: None,
                        state: self.state,
                        result: self.result.clone(),
                        forked: true,
                        exhaustive: self.exhaustive,
                    };
                    if inner.is_unique_match() {
                        match inner.node() {
                            Some(nodes) => {
                                candidate.result = nodes;
                                candidate.state = MatchResult::MATCH;
                            }
                            None => candidate.state = MatchResult::UNMATCH,
                        }
                    }
                    candidate.inner = Some(inner);
                    Box::new(candidate) as Box<dyn Matcher + 'b>
                })
                .collect(),
        )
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
    forked: bool,
    exhaustive: bool,
    must_extend: bool,
}

impl<'a> RepeatedMatcher<'a> {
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
            forked: false,
            exhaustive: false,
            must_extend: false,
        };
        matcher.start_occurrence();
        matcher
    }

    fn start_occurrence(&mut self) {
        self.current = get_matcher(self.grammar, &self.pattern);
        if self.exhaustive {
            if let Some(current) = &mut self.current {
                current.enable_alternatives();
            }
        }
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
            }
            Some(_) => {}
        }
    }

    fn close(&mut self) {
        self.current = None;
        self.state = MatchResult::MATCH;
    }

    fn accept_occurrence(&mut self, nodes: Vec<cst::Node>) {
        let Some(last) = nodes.last() else {
            if self.must_extend {
                self.state = MatchResult::UNMATCH;
            } else {
                self.close();
            }
            return;
        };
        let end = node_bound(last).1;
        if nodes
            .first()
            .is_some_and(|first| node_bound(first).0 == end)
        {
            // A named nullable production is zero-width too, even though its
            // CST contains a Tree node. Do not repeat it indefinitely.
            if self.must_extend {
                self.state = MatchResult::UNMATCH;
            } else {
                self.close();
            }
            return;
        }
        let count = self
            .pending
            .partition_point(|node| node_bound(node).1 <= end);
        if count == 0 || count > self.cursor {
            self.state = MatchResult::UNMATCH;
            return;
        }

        self.result.extend(nodes);
        self.must_extend = false;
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
                if self.must_extend {
                    self.state = MatchResult::UNMATCH;
                } else {
                    self.close();
                }
                return;
            }
            if result.is(MatchResult::MATCH) && current.is_unique_match() {
                match current.node() {
                    Some(nodes) => self.accept_occurrence(nodes),
                    None => {
                        self.state = MatchResult::UNMATCH;
                        return;
                    }
                }
            }
        }
    }
}

impl<'a> Matcher for RepeatedMatcher<'a> {
    fn accepts_primitive(&self, token: &cst::Node) -> bool {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            return false;
        }
        let Some(current) = &self.current else {
            return false;
        };
        if current.accepts_primitive(token) {
            return true;
        }
        let can_complete = current
            .fork()
            .unwrap_or_else(|| vec![current.clone_box()])
            .into_iter()
            .any(|mut branch| branch.node().is_some());
        can_complete
            && get_matcher(self.grammar, &self.pattern)
                .is_some_and(|next| next.accepts_primitive(token))
    }
    fn enable_alternatives(&mut self) {
        self.exhaustive = true;
        if let Some(current) = &mut self.current {
            current.enable_alternatives();
        }
    }
    fn expected_productions(&self) -> HashSet<String> {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            return HashSet::new();
        }
        let Some(current) = &self.current else {
            return HashSet::new();
        };
        let mut expected = current.expected_productions();
        // A nullable suffix may finish the current occurrence without consuming
        // the next node. That node must also be offered to a new occurrence.
        let can_complete = current
            .fork()
            .unwrap_or_else(|| vec![current.clone_box()])
            .into_iter()
            .any(|mut branch| branch.node().is_some());
        if can_complete {
            if let Some(next) = get_matcher(self.grammar, &self.pattern) {
                expected.extend(next.expected_productions());
            }
        }
        expected
    }
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            return self.state;
        }

        self.bound = Some(node_bound(token));
        self.forked = false;
        self.pending.push_back(token.clone());
        self.process_pending();
        self.state
    }

    fn node(&mut self) -> Option<Vec<cst::Node>> {
        loop {
            if self.state.is(MatchResult::UNMATCH) {
                return None;
            }
            if self.state.is(MatchResult::MATCH) {
                return Some(self.result.clone());
            }
            if self.pending.is_empty() {
                if self.must_extend {
                    self.state = MatchResult::UNMATCH;
                    return None;
                }
                self.close();
                return Some(self.result.clone());
            }

            match self.current.as_mut().and_then(|current| current.node()) {
                Some(nodes) => self.accept_occurrence(nodes),
                None if self.must_extend => {
                    self.state = MatchResult::UNMATCH;
                    return None;
                }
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
            if !reachable[start] {
                continue;
            }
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
        if !self.exhaustive
            || self.forked
            || self.state.is(MatchResult::MATCH)
            || self.state.is(MatchResult::UNMATCH)
        {
            return None;
        }
        // An occurrence can itself have a complete prefix and a continuing
        // branch (for example a group ending in an optional). Preserve these
        // branches before choosing an occurrence boundary; node() alone would
        // collapse the longer valid occurrence into an ambiguous failure.
        if !self.pending.is_empty() {
            let candidates = self.current.as_ref()?.fork()?;
            return Some(
                candidates
                    .into_iter()
                    .map(|mut current| {
                        let mut candidate = RepeatedMatcher {
                            grammar: self.grammar,
                            pattern: self.pattern.clone(),
                            current: None,
                            result: self.result.clone(),
                            pending: self.pending.clone(),
                            cursor: self.cursor,
                            state: self.state,
                            bound: self.bound,
                            forked: true,
                            exhaustive: self.exhaustive,
                            must_extend: self.must_extend,
                        };
                        if current.is_unique_match() {
                            match current.node() {
                                Some(nodes) => {
                                    candidate.accept_occurrence(nodes);
                                    candidate.process_pending();
                                    candidate.forked = false;
                                }
                                None => candidate.state = MatchResult::UNMATCH,
                            }
                        } else {
                            candidate.current = Some(current);
                        }
                        Box::new(candidate) as Box<dyn Matcher + 'b>
                    })
                    .collect(),
            );
        }
        let mut stopped = self.clone();
        stopped.close();
        stopped.forked = true;
        let mut continuing = self.clone();
        continuing.forked = true;
        continuing.must_extend = true;
        Some(vec![Box::new(stopped), Box::new(continuing)])
    }
}

// Compile character exclusions once so differently named views of the same
// primitive character still denote the same EBNF terminal sequence.
fn character_pattern(
    grammar: &Grammar,
    node: &Node,
    visiting: &mut HashSet<String>,
) -> Option<Node> {
    match node {
        Node::Terminal(text) if text.chars().count() == 1 => Some(node.clone()),
        Node::SpecialSequence(_) => Some(node.clone()),
        Node::ProductionName(name) => {
            if !visiting.insert(name.clone()) {
                return None;
            }
            let result =
                grammar
                    .get(name)
                    .and_then(|production| match production.children.as_slice() {
                        [node] => character_pattern(grammar, node, visiting),
                        _ => None,
                    });
            visiting.remove(name);
            result
        }
        Node::OneOf(nodes) if !nodes.is_empty() => nodes
            .iter()
            .map(|node| character_pattern(grammar, node, visiting))
            .collect::<Option<Vec<_>>>()
            .map(Node::OneOf),
        Node::Group(nodes) => match nodes.as_slice() {
            [node] => character_pattern(grammar, node, visiting),
            _ => None,
        },
        _ => None,
    }
}

/// Build the included CST, then reject it if the excluded matcher recognizes
/// exactly its original input. Excluded CST ambiguity does not affect membership.
#[derive(Clone)]
pub struct ExceptMatcher<'a> {
    grammar: &'a Grammar,
    included: Option<Box<dyn Matcher + 'a>>,
    excluded: Option<Box<dyn Matcher + 'a>>,
    character_exclusion: Option<Box<dyn Matcher + 'a>>,
    terminal_exclusion: Option<Vec<String>>,
    input: Vec<cst::Node>,
    result: Vec<cst::Node>,
    state: MatchResult,
    bound: Option<(usize, usize)>,
}

impl<'a> ExceptMatcher<'a> {
    fn new(grammar: &'a Grammar, nodes: Vec<grammar::Node>, excluded: Vec<grammar::Node>) -> Self {
        let character_exclusion = match excluded.as_slice() {
            [node] => character_pattern(grammar, node, &mut HashSet::new())
                .and_then(|node| get_matcher(grammar, &node)),
            _ => None,
        };
        fn terminal(
            grammar: &Grammar,
            nodes: &[grammar::Node],
            seen: &mut HashSet<String>,
        ) -> Option<Vec<String>> {
            match nodes {
                [grammar::Node::Terminal(value)] => Some(vec![value.clone()]),
                [grammar::Node::ProductionName(name)] if seen.insert(name.clone()) => {
                    terminal(grammar, &grammar.get(name)?.children, seen)
                }
                [grammar::Node::Group(nodes)] => terminal(grammar, nodes, seen),
                [grammar::Node::OneOf(nodes)] => {
                    let mut values = vec![];
                    for node in nodes {
                        values.extend(terminal(
                            grammar,
                            std::slice::from_ref(node),
                            &mut seen.clone(),
                        )?);
                    }
                    Some(values)
                }
                _ => None,
            }
        }
        let terminal_exclusion = terminal(grammar, &excluded, &mut HashSet::new());
        let included = get_factor_matcher(grammar, &nodes);
        let excluded = get_factor_matcher(grammar, &excluded);
        let state = if included.is_some() && excluded.is_some() {
            MatchResult::NONE
        } else {
            MatchResult::UNMATCH
        };
        Self {
            grammar,
            included,
            excluded,
            character_exclusion,
            terminal_exclusion,
            input: vec![],
            result: vec![],
            state,
            bound: None,
        }
    }

    fn excluded_matches(&self, tokens: &[cst::Node]) -> Option<bool> {
        let nominal = self.excluded.as_ref()?.matches_all(tokens)?;
        if nominal {
            return Some(true);
        }
        // A lexical construction keeps its already recognized spelling. Exact
        // terminal exclusion can inspect that spelling without re-parsing syntax.
        fn lexical_pattern(
            node: &grammar::Node,
            grammar: &Grammar,
            seen: &mut HashSet<String>,
        ) -> bool {
            match node {
                grammar::Node::Terminal(s) => s.chars().count() == 1,
                grammar::Node::SpecialSequence(_) => true,
                grammar::Node::ProductionName(name) => {
                    if grammar.syntaxical.contains_key(name) || !seen.insert(name.clone()) {
                        return false;
                    }
                    let valid = grammar.get(name).is_some_and(|p| {
                        p.children.iter().all(|n| lexical_pattern(n, grammar, seen))
                    });
                    seen.remove(name);
                    valid
                }
                grammar::Node::OneOf(n)
                | grammar::Node::Group(n)
                | grammar::Node::Optional(n)
                | grammar::Node::Repeated(n)
                | grammar::Node::Sequence(n) => n.iter().all(|n| lexical_pattern(n, grammar, seen)),
                grammar::Node::Except(n, _) => n.iter().all(|n| lexical_pattern(n, grammar, seen)),
                grammar::Node::Empty => true,
                _ => false,
            }
        }
        fn lexical(node: &cst::Node, grammar: &Grammar, out: &mut String) -> bool {
            match node {
                cst::Node::Char(c) => {
                    out.push(c.value);
                    true
                }
                cst::Node::Word(w) => {
                    out.push_str(&w.value);
                    true
                }
                cst::Node::Tree(t)
                    if lexical_pattern(
                        &grammar::Node::ProductionName(t.production_name.clone()),
                        grammar,
                        &mut HashSet::new(),
                    ) =>
                {
                    t.subtrees.iter().all(|n| lexical(n, grammar, out))
                }
                // A forwarding construction can wrap one already recognized
                // lexical token. Reuse its spelling only when it covers the
                // complete wrapper; do not rematch a general syntax tree.
                cst::Node::Tree(t)
                    if grammar.get(&t.production_name).is_some()
                        && t.subtrees.len() == 1
                        && node_bound(&t.subtrees[0]) == (t.start, t.end) =>
                {
                    lexical(&t.subtrees[0], grammar, out)
                }
                _ => false,
            }
        }
        if let Some(excluded) = &self.terminal_exclusion {
            let mut value = String::new();
            if tokens
                .iter()
                .all(|node| lexical(node, self.grammar, &mut value))
                && excluded.contains(&value)
            {
                return Some(true);
            }
        }
        let (Some(checker), [node]) = (&self.character_exclusion, tokens) else {
            return Some(false);
        };
        fn leaf<'a>(node: &'a cst::Node, grammar: &Grammar) -> Option<&'a cst::Char> {
            match node {
                cst::Node::Char(node) => Some(node),
                cst::Node::Tree(tree) => {
                    // Only character productions have a primitive view. A
                    // general parsed Tree remains opaque to later matchers.
                    let production = grammar.get(&tree.production_name)?;
                    let [definition] = production.children.as_slice() else {
                        return None;
                    };
                    character_pattern(grammar, definition, &mut HashSet::new())?;
                    let [child] = tree.subtrees.as_slice() else {
                        return None;
                    };
                    leaf(child, grammar)
                }
                _ => None,
            }
        }
        if let Some(char) = leaf(node, self.grammar) {
            checker.matches_all(&[cst::Node::Char(char.clone())])
        } else {
            Some(false)
        }
    }

    fn validate(&mut self, nodes: Vec<cst::Node>) {
        let count = nodes
            .last()
            .map(|last| {
                let end = node_bound(last).1;
                self.input.partition_point(|node| node_bound(node).1 <= end)
            })
            .unwrap_or(0);

        // Check the original accepted input, not a rebuilt CST and not lookahead.
        let excluded = self.excluded_matches(&self.input[..count]);
        self.state = match excluded {
            Some(false) => {
                self.result = nodes;
                MatchResult::MATCH
            }
            Some(true) | None => MatchResult::UNMATCH,
        };
    }
}

impl<'a> Matcher for ExceptMatcher<'a> {
    fn accepts_primitive(&self, token: &cst::Node) -> bool {
        !self.state.is(MatchResult::MATCH)
            && !self.state.is(MatchResult::UNMATCH)
            && self
                .included
                .as_ref()
                .is_some_and(|inner| inner.accepts_primitive(token))
    }
    fn enable_alternatives(&mut self) {
        if let Some(included) = &mut self.included {
            included.enable_alternatives();
        }
    }
    fn expected_productions(&self) -> HashSet<String> {
        if self.state.is(MatchResult::MATCH) || self.state.is(MatchResult::UNMATCH) {
            HashSet::new()
        } else {
            self.included
                .as_ref()
                .map(|included| included.expected_productions())
                .unwrap_or_default()
        }
    }
    fn matches(&mut self, token: &cst::Node) -> MatchResult {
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
        if self.state.is(MatchResult::UNMATCH) {
            return None;
        }
        if self.state.is(MatchResult::MATCH) {
            return Some(self.result.clone());
        }

        match self.included.as_mut().and_then(|matcher| matcher.node()) {
            Some(nodes) => self.validate(nodes),
            None => self.state = MatchResult::UNMATCH,
        }
        if self.state.is(MatchResult::MATCH) {
            Some(self.result.clone())
        } else {
            None
        }
    }

    fn bound(&self) -> Option<(usize, usize)> {
        self.bound
    }

    fn matches_all(&self, tokens: &[cst::Node]) -> Option<bool> {
        if !self.included.as_ref()?.matches_all(tokens)? {
            return Some(false);
        }
        self.excluded_matches(tokens).map(|excluded| !excluded)
    }

    fn is_unique_match(&self) -> bool {
        self.state.is(MatchResult::MATCH)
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
        if !self.state.is(MatchResult::PENDING) {
            return None;
        }
        let candidates = self.included.as_ref()?.fork()?;
        Some(
            candidates
                .into_iter()
                .filter_map(|mut included| {
                    let mut candidate = Self {
                        grammar: self.grammar,
                        character_exclusion: self.character_exclusion.clone(),
                        terminal_exclusion: self.terminal_exclusion.clone(),
                        included: None,
                        excluded: self.excluded.clone(),
                        input: self.input.clone(),
                        result: self.result.clone(),
                        state: self.state,
                        bound: self.bound,
                    };
                    if included.is_unique_match() {
                        match included.node() {
                            Some(nodes) => candidate.validate(nodes),
                            None => candidate.state = MatchResult::UNMATCH,
                        }
                    }
                    candidate.included = Some(included);
                    if candidate.state.is(MatchResult::UNMATCH) {
                        None
                    } else {
                        Some(Box::new(candidate) as Box<dyn Matcher + 'b>)
                    }
                })
                .collect(),
        )
    }
}
