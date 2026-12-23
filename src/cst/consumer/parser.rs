use super::network::{Boundary, Network, RuleId, StateId};
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    MissingProduction(String),
    UnsupportedProduction(String),
    UnexpectedInput {
        start: usize,
        end: usize,
    },
    Ambiguous {
        production: String,
        start: usize,
        end: usize,
    },
    NativeSyntax {
        start: usize,
        end: usize,
        message: String,
    },
    Source(SourceError),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingProduction(name) => write!(formatter, "unknown production {name}"),
            Self::UnsupportedProduction(name) => write!(formatter, "unsupported production {name}"),
            Self::UnexpectedInput { start, end } => {
                write!(formatter, "unexpected input at {start}..{end}")
            }
            Self::Ambiguous {
                production,
                start,
                end,
            } => write!(
                formatter,
                "ambiguous CST for {production} at {start}..{end}"
            ),
            Self::NativeSyntax {
                start,
                end,
                message,
            } => write!(formatter, "native syntax at {start}..{end}: {message}"),
            Self::Source(error) => write!(formatter, "source buffer error: {error:?}"),
        }
    }
}

impl std::error::Error for ParseError {}

pub struct Parser<'a> {
    grammar: Grammar,
    source: &'a mut Source,
}

impl<'a> Parser<'a> {
    pub fn new(grammar: Grammar, source: &'a mut Source) -> Self {
        Self { grammar, source }
    }

    /// Parse the remaining source as a complete source_file. Success commits
    /// its input; errors leave the original source buffered for replay.
    pub fn parse(&mut self) -> Result<cst::Node, ParseError> {
        self.parse_production("source_file")
    }

    pub fn parse_production(&mut self, root: &str) -> Result<cst::Node, ParseError> {
        CompiledParser::new(&self.grammar, root)?.parse(self.source)
    }
}

/// One immutable grammar and transition table for every file of a package.
/// A public Parser can also request a different root on the same source.
pub(crate) struct CompiledParser<'g> {
    grammar: &'g Grammar,
    primitive: HashSet<String>,
    words: WordConsumer<'g>,
    graph: Network<'g>,
}

impl<'g> CompiledParser<'g> {
    pub(crate) fn new(grammar: &'g Grammar, root: &str) -> Result<Self, ParseError> {
        let names = reachable(grammar, root)?;
        let mut primitive_names: HashSet<_> = grammar.chars.keys().cloned().collect();
        loop {
            let before = primitive_names.len();
            for production in grammar.assembled.values() {
                if matches!(production.children.as_slice(), [node] if primitive(node, &primitive_names))
                {
                    primitive_names.insert(production.name.clone());
                }
            }
            if primitive_names.len() == before {
                break;
            }
        }
        Ok(Self {
            grammar,
            words: WordConsumer::new(grammar),
            graph: Network::compile(grammar, &names, &primitive_names, root),
            primitive: primitive_names,
        })
    }

    pub(crate) fn parse(&self, source: &mut Source) -> Result<cst::Node, ParseError> {
        let start = source.position();
        // Source's standalone API keeps its existing comment-skipping behavior.
        // Parser needs original characters to preserve trivia and quoted //.
        let skip_comments = source.skip_comments;
        source.skip_comments = false;
        let original: Vec<_> = std::iter::from_fn(|| source.get_next_char()).collect();
        source.skip_comments = skip_comments;
        let end = source.position();
        let input = match Input::new(
            original,
            (start, source.line, source.column + 1),
            self.graph.native,
        ) {
            Ok(input) => input,
            Err(error) => {
                source.rewind(start).map_err(ParseError::Source)?;
                return Err(error);
            }
        };
        let mut stages = Stages::new(self, &input);
        stages.seed();
        stages.run();
        let result = stages.result(start, end);
        match result {
            Ok(node) => {
                source.commit(end).map_err(ParseError::Source)?;
                Ok(node)
            }
            Err(error) => {
                source.rewind(start).map_err(ParseError::Source)?;
                Err(error)
            }
        }
    }
}

pub(super) fn references(node: &Node, names: &mut HashSet<String>) {
    match node {
        Node::ProductionName(name) => {
            names.insert(name.clone());
        }
        Node::OneOf(nodes)
        | Node::Group(nodes)
        | Node::Optional(nodes)
        | Node::Repeated(nodes)
        | Node::Sequence(nodes) => {
            for node in nodes {
                references(node, names);
            }
        }
        Node::Except(left, right) => {
            for node in left.iter().chain(right) {
                references(node, names);
            }
        }
        _ => {}
    }
}

fn reachable(grammar: &Grammar, root: &str) -> Result<HashSet<String>, ParseError> {
    let mut reachable = HashSet::new();
    let mut pending = vec![root.to_owned()];
    while let Some(name) = pending.pop() {
        if !reachable.insert(name.clone()) {
            continue;
        }
        let production = grammar
            .get(&name)
            .ok_or_else(|| ParseError::MissingProduction(name.clone()))?;
        if production.children.len() > 1
            || !production
                .children
                .iter()
                .all(matcher_definition_is_supported)
        {
            return Err(ParseError::UnsupportedProduction(name));
        }
        let mut next = HashSet::new();
        for node in &production.children {
            references(node, &mut next);
        }
        pending.extend(next);
    }
    Ok(reachable)
}

struct Input {
    original: Vec<cst::Char>,
    chars: Vec<cst::Char>,
    words_enabled: Vec<bool>,
    trivia: Vec<cst::Char>,
    native: Vec<(usize, usize, cst::Node)>,
    base: (usize, usize, usize),
}

impl Input {
    fn new(
        original: Vec<cst::Char>,
        base: (usize, usize, usize),
        native_enabled: bool,
    ) -> Result<Self, ParseError> {
        let mut chars = vec![];
        let mut words_enabled = vec![];
        let mut trivia = vec![];
        let mut quote = None;
        let mut escaped = false;
        let mut comment = false;
        let mut native = vec![];
        let mut pending_native = None;
        for (index, node) in original.iter().enumerate() {
            if native_enabled
                && !comment
                && quote.is_none()
                && pending_native.is_none()
                && node.value == '@'
            {
                pending_native = native::body_at(&original, index)?;
            }
            if let Some((begin, end, body)) = &pending_native {
                if index == *begin {
                    native.push((chars.len(), chars.len() + end - begin, body.clone()));
                }
                if index >= *begin && index < *end {
                    chars.push(node.clone());
                    words_enabled.push(false);
                    if index + 1 == *end {
                        pending_native = None;
                    }
                    continue;
                }
            }
            if comment {
                trivia.push(node.clone());
                if matches!(node.value, '\n' | '\r') {
                    comment = false;
                }
                continue;
            }
            if let Some(delimiter) = quote {
                chars.push(node.clone());
                words_enabled.push(false);
                if escaped {
                    escaped = false;
                } else if node.value == '\\' {
                    escaped = true;
                } else if node.value == delimiter {
                    quote = None;
                }
            } else if node.value == '/'
                && original
                    .get(index + 1)
                    .is_some_and(|next| next.value == '/' && next.start == node.end)
            {
                trivia.push(node.clone());
                comment = true;
            } else if node.value.is_whitespace() {
                trivia.push(node.clone());
            } else {
                chars.push(node.clone());
                words_enabled.push(true);
                if matches!(node.value, '\'' | '"') {
                    quote = Some(node.value);
                }
            }
        }
        Ok(Self {
            original,
            chars,
            words_enabled,
            trivia,
            native,
            base,
        })
    }

    fn location(&self, position: usize) -> (usize, usize, usize) {
        self.chars
            .get(position)
            .map(|node| (node.start, node.line, node.column))
            .or_else(|| {
                self.original
                    .last()
                    .map(|node| (node.end, node.line, node.column))
            })
            .unwrap_or(self.base)
    }
}

fn primitive(node: &Node, known: &HashSet<String>) -> bool {
    match node {
        Node::Terminal(text) => text.chars().count() == 1,
        Node::SpecialSequence(text) => text.trim() != native::BODY_PATTERN,
        Node::ProductionName(name) => known.contains(name),
        Node::OneOf(nodes) => !nodes.is_empty() && nodes.iter().all(|node| primitive(node, known)),
        Node::Group(nodes) => matches!(nodes.as_slice(), [node] if primitive(node, known)),
        Node::Except(left, _) => matches!(left.as_slice(), [node] if primitive(node, known)),
        _ => false,
    }
}

/// A continuation keeps its parent's history and the graph state after
/// the call. Histories and nested factor boundaries are persistent lists
/// in file-local arenas. Forking never clones a matcher or a partial CST.
type EdgeId = usize;
type PathId = usize;

struct Edge {
    end: usize,
    node: cst::Node,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Item {
    rule: RuleId,
    start: usize,
    at: usize,
    state: StateId,
    path: PathId,
    mark: Option<usize>,
}

#[derive(Default)]
struct Calls {
    requested: bool,
    waiting: Vec<Item>,
    completed: Vec<EdgeId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Mark {
    previous: Option<usize>,
    at: usize,
    path: PathId,
}

#[derive(Default)]
struct Longest {
    end: usize,
    paths: Vec<PathId>,
}

struct Stages<'a, 'g> {
    compiled: &'a CompiledParser<'g>,
    input: &'a Input,
    edges: Vec<Edge>,
    raw: Vec<Vec<EdgeId>>,
    calls: HashMap<(RuleId, usize), Calls>,
    work: VecDeque<Item>,
    lexical: VecDeque<Item>,
    longest: HashMap<(RuleId, usize), Longest>,
    seen: HashSet<Item>,
    accepted: HashSet<(RuleId, usize, PathId)>,
    paths: Vec<(PathId, EdgeId)>,
    extensions: HashMap<(PathId, EdgeId), PathId>,
    marks: Vec<Mark>,
    mark_ids: HashMap<Mark, usize>,
    furthest: usize,
}

impl<'a, 'g> Stages<'a, 'g> {
    fn new(compiled: &'a CompiledParser<'g>, input: &'a Input) -> Self {
        Self {
            compiled,
            input,
            edges: vec![],
            raw: vec![vec![]; input.chars.len() + 1],
            calls: HashMap::new(),
            work: VecDeque::new(),
            lexical: VecDeque::new(),
            longest: HashMap::new(),
            seen: HashSet::new(),
            accepted: HashSet::new(),
            paths: vec![],
            extensions: HashMap::new(),
            marks: vec![],
            mark_ids: HashMap::new(),
            furthest: 0,
        }
    }

    fn enqueue(&mut self, item: Item) {
        if self.seen.insert(item) {
            if self.compiled.graph.rules[item.rule].contiguous {
                self.lexical.push_back(item);
            } else {
                self.work.push_back(item);
            }
        }
    }

    fn predict(&mut self, rule: RuleId, at: usize) {
        let slot = self.calls.entry((rule, at)).or_default();
        if std::mem::replace(&mut slot.requested, true) {
            return;
        }
        if let Some(state) = self.compiled.graph.rules[rule].entry {
            self.enqueue(Item {
                rule,
                start: at,
                at,
                state,
                path: 0,
                mark: None,
            });
        }
    }

    fn advance(&mut self, mut item: Item, id: EdgeId) {
        let end = self.edges[id].end;
        if self.compiled.graph.rules[item.rule].contiguous
            && item.at > item.start
            && end > item.at
            && self.input.chars[item.at - 1].end != self.input.chars[item.at].start
        {
            return;
        }
        let link = (item.path, id);
        item.path = *self.extensions.entry(link).or_insert_with(|| {
            self.paths.push(link);
            self.paths.len()
        });
        item.at = end;
        self.furthest = self.furthest.max(end);
        self.enqueue(item);
    }

    /// The two directions of the same indexed join. Each pair is scheduled
    /// on arrival of its second member, regardless of prediction order.
    fn wait(&mut self, rule: RuleId, caller: Item) {
        let key = (rule, caller.at);
        self.predict(rule, caller.at);
        let slot = self.calls.get_mut(&key).unwrap();
        slot.waiting.push(caller);
        for i in 0..slot.completed.len() {
            self.advance(caller, self.calls[&key].completed[i]);
        }
    }

    fn publish(&mut self, rule: RuleId, start: usize, end: usize, node: cst::Node) {
        let id = self.edges.len();
        self.edges.push(Edge { end, node });
        let key = (rule, start);
        let slot = self.calls.entry(key).or_default();
        slot.completed.push(id);
        for i in 0..slot.waiting.len() {
            self.advance(self.calls[&key].waiting[i], id);
        }
    }

    fn seed_edge(&mut self, start: usize, end: usize, node: cst::Node) {
        if let cst::Node::Tree(t) = &node {
            if let Some(&rule) = self.compiled.graph.ids.get(t.production_name.as_str()) {
                self.publish(rule, start, end, node);
            }
        } else {
            self.raw[start].push(self.edges.len());
            self.edges.push(Edge { end, node });
        }
    }

    fn nodes(&self, mut path: PathId, until: PathId) -> Vec<cst::Node> {
        let mut nodes = vec![];
        while path != until {
            let (previous, id) = self.paths[path - 1];
            nodes.push(self.edges[id].node.clone());
            path = previous;
        }
        nodes.reverse();
        nodes
    }

    fn complete(&mut self, rule: RuleId, start: usize, end: usize, path: PathId) {
        let name = self.compiled.graph.rules[rule].name;
        let node = if path == 0 {
            let (offset, line, column) = self.input.location(start);
            cst::Node::Tree(cst::Tree {
                production_name: name.to_owned(),
                subtrees: vec![].into(),
                start: offset,
                end: offset,
                line,
                column,
            })
        } else {
            let nodes = self.nodes(path, 0);
            let span = (node_bound(&nodes[0]).0, node_bound(nodes.last().unwrap()).1);
            // Only an equal-span descendant can make a recursive wrapper
            // cycle. An ordinary recursive child has strictly smaller bounds.
            fn repeats(node: &cst::Node, name: &str, span: (usize, usize)) -> bool {
                matches!(node,cst::Node::Tree(t) if (t.start,t.end)==span &&
                    (t.production_name==name || t.subtrees.iter().any(|n| repeats(n,name,span))))
            }
            if nodes.iter().any(|n| repeats(n, name, span)) {
                return;
            }
            if self.compiled.graph.rules[rule].contiguous && span.1 - span.0 != end - start {
                return;
            }
            TreeConsumer::make_tree(name, nodes).expect("nonempty path")
        };
        self.publish(rule, start, end, node);
    }

    fn accept(&mut self, item: Item) {
        if !self.accepted.insert((item.rule, item.start, item.path)) {
            return;
        }
        if self.compiled.graph.rules[item.rule].maximal {
            let best = self.longest.entry((item.rule, item.start)).or_default();
            if item.at > best.end {
                best.end = item.at;
                best.paths.clear();
            }
            if item.at == best.end {
                best.paths.push(item.path);
            }
        } else {
            self.complete(item.rule, item.start, item.at, item.path);
        }
    }

    fn boundary(&mut self, op: Boundary, mut item: Item) {
        if op == Boundary::Mark {
            let mark = Mark {
                previous: item.mark,
                at: item.at,
                path: item.path,
            };
            item.mark = Some(*self.mark_ids.entry(mark).or_insert_with(|| {
                self.marks.push(mark);
                self.marks.len() - 1
            }));
        } else {
            let mark = self.marks[item.mark.expect("balanced graph boundary")];
            match op {
                Boundary::Progress if item.at == mark.at => return,
                Boundary::Except(check) => {
                    let nodes = self.nodes(item.path, mark.path);
                    if self.compiled.graph.exclusions[check].excluded_matches(&nodes) != Some(false)
                    {
                        return;
                    }
                }
                _ => {}
            }
            item.mark = mark.previous;
        }
        self.enqueue(item);
    }

    fn step(&mut self, item: Item) {
        let state = &self.compiled.graph.states[item.state];
        if state.accepting {
            self.accept(item);
        }
        for &(op, to) in &state.boundaries {
            self.boundary(op, Item { state: to, ..item });
        }
        for &(name, to) in &state.calls {
            self.wait(name, Item { state: to, ..item });
        }
        if state.literals.is_empty() && state.predicates.is_empty() {
            return;
        }
        for i in 0..self.raw[item.at].len() {
            let id = self.raw[item.at][i];
            let mut utf8 = [0; 4];
            let spelling = match &self.edges[id].node {
                cst::Node::Char(c) => {
                    let ch = c.value;
                    for &(test, to) in &state.predicates {
                        if test(ch) {
                            self.advance(Item { state: to, ..item }, id);
                        }
                    }
                    &*ch.encode_utf8(&mut utf8)
                }
                cst::Node::Word(w) => &w.value,
                _ => unreachable!("only primitives are indexed as raw"),
            };
            if let Some(targets) = state.literals.get(spelling) {
                for &to in targets {
                    self.advance(Item { state: to, ..item }, id);
                }
            }
        }
    }

    fn run(&mut self) {
        self.predict(self.compiled.graph.root, 0);
        loop {
            if let Some(item) = self.lexical.pop_front() {
                self.step(item);
            } else if !self.longest.is_empty() {
                // A contiguous lexical rule depends only on primitives.
                // Finish that closure before exposing maximal tokens to syntax.
                for ((rule, start), best) in std::mem::take(&mut self.longest) {
                    for path in best.paths {
                        self.complete(rule, start, best.end, path);
                    }
                }
            } else if let Some(item) = self.work.pop_front() {
                self.step(item);
            } else {
                break;
            }
        }
    }
    fn wrap(node: cst::Node) -> cst::Node {
        let (name, start, end, line, column) = match &node {
            cst::Node::Char(node) => (
                &node.production_name,
                node.start,
                node.end,
                node.line,
                node.column,
            ),
            cst::Node::Word(node) => (
                &node.production_name,
                node.start,
                node.end,
                node.line,
                node.column,
            ),
            cst::Node::Tree(_) => unreachable!(),
        };
        cst::Node::Tree(cst::Tree {
            production_name: name.clone(),
            start,
            end,
            line,
            column,
            subtrees: vec![node].into(),
        })
    }

    fn seed(&mut self) {
        for (start, end, body) in &self.input.native {
            self.seed_edge(*start, *end, body.clone());
        }
        let mut chars = CharConsumer::new(self.compiled.grammar);
        let words = &self.compiled.words;
        let mut active: Vec<(usize, WordConsumer<'g>)> = vec![];
        for (position, node) in self.input.chars.iter().enumerate() {
            let raw = cst::Node::Char(node.clone());
            self.seed_edge(position, position + 1, raw.clone());
            chars.reset();
            chars.consume(&raw);
            for alternative in &chars.alternatives {
                self.seed_edge(position, position + 1, Self::wrap(alternative.clone()));
            }
            if !self.input.words_enabled[position] {
                // A grammar terminal may include its surrounding quotes, as
                // in the system-condition terminal '"linux"'. Continue only
                // a word begun at that opening quote; never seed keywords
                // inside literal/native content.
                active.retain(|(start, _)| {
                    self.input.words_enabled[*start]
                        && matches!(self.input.chars[*start].value, '\'' | '"')
                });
            }
            if position > 0 && self.input.chars[position - 1].end != node.start {
                active.clear();
            }
            if self.input.words_enabled[position] {
                active.push((position, (*words).clone()));
            }
            let mut pending = vec![];
            for (start, mut consumer) in active {
                let state = consumer.consume(&raw);
                if let Some(word) = &consumer.word {
                    if consumer.words.contains(&word.value) && word.end == node.end {
                        let mut literal = word.clone();
                        literal.production_name.clear();
                        self.seed_edge(start, position + 1, cst::Node::Word(literal));
                        if let Some(names) = self
                            .compiled
                            .grammar
                            .index
                            .get(&Term::Terminal(word.value.clone()))
                        {
                            for name in names {
                                if self.compiled.grammar.identifiers.contains_key(name) {
                                    let mut named = word.clone();
                                    named.production_name = name.clone();
                                    self.seed_edge(
                                        start,
                                        position + 1,
                                        Self::wrap(cst::Node::Word(named)),
                                    );
                                }
                            }
                        }
                    }
                }
                if matches!(state, State::Pending | State::Consumed) {
                    pending.push((start, consumer));
                }
            }
            active = pending;
        }
    }

    fn result(&self, start: usize, end: usize) -> Result<cst::Node, ParseError> {
        let root = self.compiled.graph.root;
        let mut results = self
            .calls
            .get(&(root, 0))
            .into_iter()
            .flat_map(|slot| &slot.completed)
            .map(|&id| &self.edges[id])
            .filter(|edge| edge.end == self.input.chars.len());
        let selected = results.next();
        if results.next().is_some() {
            return Err(ParseError::Ambiguous {
                production: self.compiled.graph.rules[root].name.to_owned(),
                start,
                end,
            });
        }
        let Some(mut result) = selected.map(|e| e.node.clone()) else {
            let (start, _, _) = self.input.location(self.furthest);
            let end = self
                .input
                .chars
                .get(self.furthest)
                .map(|node| node.end)
                .unwrap_or(start);
            return Err(ParseError::UnexpectedInput { start, end });
        };
        self.flatten(&mut result, true);
        if let cst::Node::Tree(tree) = &mut result {
            tree.start = start;
            tree.end = end;
            if let Some(first) = self.input.original.first() {
                tree.line = first.line;
                tree.column = first.column;
            }
            self.trivia(&mut result);
        }
        Ok(result)
    }

    fn flatten(&self, node: &mut cst::Node, root: bool) {
        let cst::Node::Tree(tree) = node else {
            return;
        };
        for child in std::sync::Arc::make_mut(&mut tree.subtrees) {
            self.flatten(child, false);
        }
        if !root && tree.subtrees.len() == 1 {
            if self.compiled.primitive.contains(&tree.production_name) {
                if let cst::Node::Char(mut char) = tree.subtrees[0].clone() {
                    char.production_name = tree.production_name.clone();
                    *node = cst::Node::Char(char);
                }
            } else if self
                .compiled
                .grammar
                .identifiers
                .contains_key(&tree.production_name)
            {
                if let cst::Node::Word(mut word) = tree.subtrees[0].clone() {
                    word.production_name = tree.production_name.clone();
                    *node = cst::Node::Word(word);
                }
            }
        }
    }

    // Trivia is in source order. Never scan the whole file per CST child.
    fn gap(&self, start: usize, end: usize) -> Option<cst::Node> {
        if start >= end {
            return None;
        }
        let trivia = &self.input.trivia;
        let first = trivia.partition_point(|c| c.start < start);
        let last = trivia.partition_point(|c| c.end <= end);
        cst::Node::from_trivia(
            trivia[first..last]
                .iter()
                .cloned()
                .map(cst::Node::Char)
                .collect(),
        )
    }

    fn trivia(&self, node: &mut cst::Node) {
        let cst::Node::Tree(tree) = node else {
            return;
        };
        for child in std::sync::Arc::make_mut(&mut tree.subtrees) {
            self.trivia(child);
        }
        let mut children = vec![];
        let mut position = tree.start;
        for child in std::sync::Arc::unwrap_or_clone(std::mem::take(&mut tree.subtrees)) {
            let (start, end) = node_bound(&child);
            if let Some(trivia) = self.gap(position, start) {
                children.push(trivia);
            }
            children.push(child);
            position = end;
        }
        if let Some(trivia) = self.gap(position, tree.end) {
            children.push(trivia);
        }
        tree.subtrees = children.into();
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;

    #[test]
    fn optional_and_alternative_entries_are_closed_before_parsing() {
        let mut grammar = grammar::Parser::new(r#"A="a"; B="b"; C="c"; source_file=[A],(B|C);"#);
        grammar.parse().unwrap();
        let parser = CompiledParser::new(&grammar.grammar, "source_file").unwrap();
        let net = &parser.graph;
        let entry = net.rules[net.root].entry.unwrap();
        let next = |id: StateId| {
            net.states[id]
                .calls
                .iter()
                .map(|(rule, _)| net.rules[*rule].name)
                .collect::<HashSet<_>>()
        };
        assert_eq!(next(entry), HashSet::from(["A", "B", "C"]));
        for &(name, to) in &net.states[entry].calls {
            if net.rules[name].name == "A" {
                assert_eq!(next(to), HashSet::from(["B", "C"]));
                assert!(!net.states[to].accepting);
            } else {
                assert!(net.states[to].accepting);
            }
        }
    }

    #[test]
    fn recursive_definitions_use_a_finite_back_edge() {
        let mut grammar = grammar::Parser::new(r#"A="a"; expr=A|("(",expr,")");"#);
        grammar.parse().unwrap();
        let parser = CompiledParser::new(&grammar.grammar, "expr").unwrap();
        let net = &parser.graph;
        let entry = net.rules[net.root].entry.unwrap();
        let after_open = net.states[entry].literals["("][0];
        let [(rule, after_child)] = net.states[after_open].calls.as_slice() else {
            panic!()
        };
        assert_eq!(net.rules[*rule].entry, Some(entry));
        let end = net.states[*after_child].literals[")"][0];
        assert!(net.states[end].accepting);
    }
}
