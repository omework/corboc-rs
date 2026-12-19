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
        let reachable = reachable(&self.grammar, root)?;
        let start = self.source.position();
        // Source's standalone API keeps its existing comment-skipping behavior.
        // Parser needs original characters to preserve trivia and quoted //.
        let skip_comments = self.source.skip_comments;
        self.source.skip_comments = false;
        let original: Vec<_> = std::iter::from_fn(|| self.source.get_next_char()).collect();
        self.source.skip_comments = skip_comments;
        let end = self.source.position();
        let native_enabled = reachable
            .iter()
            .filter_map(|name| self.grammar.get(name))
            .any(|production| production.children.iter().any(native::uses_body));
        let input = match Input::new(
            original,
            (start, self.source.line, self.source.column + 1),
            native_enabled,
        ) {
            Ok(input) => input,
            Err(error) => {
                self.source.rewind(start).map_err(ParseError::Source)?;
                return Err(error);
            }
        };
        let mut stages = Stages::new(&self.grammar, &input, reachable);
        stages.seed();
        stages.predict(root, 0);
        stages.run();
        let result = stages.result(root, start, end);
        match result {
            Ok(node) => {
                self.source.commit(end).map_err(ParseError::Source)?;
                Ok(node)
            }
            Err(error) => {
                self.source.rewind(start).map_err(ParseError::Source)?;
                Err(error)
            }
        }
    }
}

fn references(node: &Node, names: &mut HashSet<String>) {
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
        if get_factor_matcher(grammar, &production.children).is_none() {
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

struct Edge {
    start: usize,
    end: usize,
    node: Rc<cst::Node>,
    ambiguous: bool,
}

#[derive(Clone)]
struct Branch<'a> {
    production: &'a grammar::Production,
    consumer: TreeConsumer<'a>,
    start: usize,
    at: usize,
    inputs: Vec<usize>,
    ambiguous: bool,
}

/// Shares completed CST nodes between stage consumers and schedules pending
/// matchers. Each branch owns its TreeConsumer and matcher snapshots.
struct Stages<'a> {
    grammar: &'a Grammar,
    input: &'a Input,
    reachable: HashSet<String>,
    primitive: HashSet<String>,
    contiguous: HashSet<String>,
    edges: Vec<Edge>,
    unique_edges: HashSet<(usize, usize, Rc<cst::Node>, bool)>,
    by_start: Vec<Vec<usize>>,
    waiting: Vec<Vec<Rc<Branch<'a>>>>,
    work: VecDeque<(Rc<Branch<'a>>, usize)>,
    predicted: HashSet<(String, usize)>,
    consumed: HashSet<(String, usize, Vec<usize>)>,
    furthest: usize,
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

impl<'a> Stages<'a> {
    fn new(grammar: &'a Grammar, input: &'a Input, reachable: HashSet<String>) -> Self {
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
        let contiguous = grammar
            .assembled
            .values()
            .filter_map(|production| {
                let mut names = HashSet::new();
                for node in &production.children {
                    references(node, &mut names);
                }
                names
                    .iter()
                    .all(|name| primitive_names.contains(name))
                    .then(|| production.name.clone())
            })
            .collect();
        let positions = input.chars.len() + 1;
        Self {
            grammar,
            input,
            reachable,
            primitive: primitive_names,
            contiguous,
            edges: vec![],
            unique_edges: HashSet::new(),
            by_start: vec![vec![]; positions],
            waiting: vec![vec![]; positions],
            work: VecDeque::new(),
            predicted: HashSet::new(),
            consumed: HashSet::new(),
            furthest: 0,
        }
    }

    fn insert(&mut self, start: usize, end: usize, node: cst::Node, ambiguous: bool) {
        fn cycles(node: &cst::Node, name: &str, bounds: (usize, usize)) -> bool {
            if let cst::Node::Tree(tree) = node {
                if tree.production_name == name && (tree.start, tree.end) == bounds {
                    return true;
                }
                return tree
                    .subtrees
                    .iter()
                    .any(|child| cycles(child, name, bounds));
            }
            false
        }
        if let cst::Node::Tree(tree) = &node {
            if tree
                .subtrees
                .iter()
                .any(|child| cycles(child, &tree.production_name, (tree.start, tree.end)))
            {
                return;
            }
            if self.contiguous.contains(&tree.production_name)
                && start < end
                && tree.end - tree.start != end - start
            {
                return;
            }
        }
        let node = Rc::new(node);
        if !self
            .unique_edges
            .insert((start, end, node.clone(), ambiguous))
        {
            return;
        }
        let id = self.edges.len();
        self.edges.push(Edge {
            start,
            end,
            node,
            ambiguous,
        });
        self.by_start[start].push(id);
        for branch in &self.waiting[start] {
            self.work.push_back((branch.clone(), id));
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
            self.insert(*start, *end, body.clone(), false);
        }
        let mut chars = CharConsumer::new(self.grammar);
        let words = WordConsumer::new(self.grammar);
        let mut active: Vec<(usize, WordConsumer<'a>)> = vec![];
        for (position, node) in self.input.chars.iter().enumerate() {
            let raw = cst::Node::Char(node.clone());
            self.insert(position, position + 1, raw.clone(), false);
            chars.reset();
            chars.consume(&raw);
            for alternative in &chars.alternatives {
                self.insert(
                    position,
                    position + 1,
                    Self::wrap(alternative.clone()),
                    false,
                );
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
                active.push((position, words.clone()));
            }
            let mut pending = vec![];
            for (start, mut consumer) in active {
                let state = consumer.consume(&raw);
                if let Some(word) = &consumer.word {
                    if consumer.words.contains(&word.value) && word.end == node.end {
                        let mut literal = word.clone();
                        literal.production_name.clear();
                        self.insert(start, position + 1, cst::Node::Word(literal), false);
                        if let Some(names) =
                            self.grammar.index.get(&Term::Terminal(word.value.clone()))
                        {
                            for name in names {
                                if self.grammar.identifiers.contains_key(name) {
                                    let mut named = word.clone();
                                    named.production_name = name.clone();
                                    self.insert(
                                        start,
                                        position + 1,
                                        Self::wrap(cst::Node::Word(named)),
                                        false,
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

    fn register(&mut self, branch: Branch<'a>) -> HashSet<String> {
        let expected = if branch.consumer.initialized {
            branch
                .consumer
                .candidates
                .iter()
                .flat_map(|candidate| candidate.matcher.expected_productions())
                .collect()
        } else {
            get_factor_matcher(self.grammar, &branch.production.children)
                .unwrap()
                .expected_productions()
        };
        let at = branch.at;
        let branch = Rc::new(branch);
        for id in &self.by_start[at] {
            self.work.push_back((branch.clone(), *id));
        }
        self.waiting[at].push(branch);
        expected
    }

    fn predict(&mut self, name: &str, position: usize) {
        let mut pending = vec![name.to_owned()];
        while let Some(name) = pending.pop() {
            if !self.reachable.contains(&name) || !self.predicted.insert((name.clone(), position)) {
                continue;
            }
            if self.grammar.chars.contains_key(&name)
                || self.grammar.identifiers.contains_key(&name)
            {
                continue;
            }
            let production = self.grammar.get(&name).unwrap();
            let mut matcher = get_factor_matcher(self.grammar, &production.children).unwrap();
            if matcher.node().is_some_and(|nodes| nodes.is_empty()) {
                let (offset, line, column) = self.input.location(position);
                self.insert(
                    position,
                    position,
                    cst::Node::Tree(cst::Tree {
                        production_name: name.clone(),
                        subtrees: vec![].into(),
                        start: offset,
                        end: offset,
                        line,
                        column,
                    }),
                    false,
                );
            }
            let expected = self.register(Branch {
                production,
                consumer: TreeConsumer::with_production(self.grammar, production),
                start: position,
                at: position,
                inputs: vec![],
                ambiguous: false,
            });
            pending.extend(expected);
        }
    }

    fn completions(&mut self, branch: &Branch<'a>) {
        let lexical = self.contiguous.contains(&branch.production.name)
            && !self.primitive.contains(&branch.production.name);
        let boundary = branch.at == self.input.chars.len()
            || (branch.at > branch.start
                && self.input.chars[branch.at - 1].end != self.input.chars[branch.at].start);
        if lexical && branch.consumer.state == State::Pending && !boundary {
            return;
        }
        let mut completed = vec![];
        for candidate in &branch.consumer.candidates {
            if let Some(tree) = &candidate.tree {
                completed.push(tree.clone());
                continue;
            }
            let alternatives = candidate
                .matcher
                .fork()
                .unwrap_or_else(|| vec![candidate.matcher.clone_box()]);
            for mut alternative in alternatives {
                if let Some(nodes) = alternative.node() {
                    if let Some(tree) = TreeConsumer::make_tree(&candidate.name, nodes) {
                        completed.push(tree);
                    }
                }
            }
        }
        let mut unique = HashSet::new();
        completed.retain(|node| unique.insert(node.clone()));
        if lexical {
            // A pending lexical construction accumulates until its grammar
            // stops matching, a source boundary, or EOF. Keep the longest
            // completed token, preserving alternatives with different names.
            let end = completed.iter().map(|node| node_bound(node).1).max();
            completed.retain(|node| Some(node_bound(node).1) == end);
        }
        let mut alternatives = HashMap::new();
        for node in &completed {
            *alternatives.entry(node_bound(node)).or_insert(0) += 1;
        }
        for node in completed {
            let ambiguous = branch.ambiguous || alternatives[&node_bound(&node)] > 1;
            let bound = node_bound(&node).1;
            let end = self.input.chars.partition_point(|node| node.end <= bound);
            if end >= branch.start {
                self.insert(branch.start, end, node, ambiguous);
            }
        }
    }

    fn run(&mut self) {
        while let Some((branch, id)) = self.work.pop_front() {
            let edge = &self.edges[id];
            debug_assert_eq!(edge.start, branch.at);
            // Higher-stage constructions match production names. Publishing a
            // completed prefix already handles stopping/lookahead; feeding an
            // unrelated tree only duplicates pending continuations.
            if matches!(edge.node.as_ref(), cst::Node::Tree(_)) {
                let expected: HashSet<_> = if branch.consumer.initialized {
                    branch
                        .consumer
                        .candidates
                        .iter()
                        .flat_map(|c| c.matcher.expected_productions())
                        .collect()
                } else {
                    get_factor_matcher(self.grammar, &branch.production.children)
                        .unwrap()
                        .expected_productions()
                };
                if !expected
                    .iter()
                    .any(|name| production_matches(name, &edge.node))
                {
                    continue;
                }
            }
            if !matches!(edge.node.as_ref(), cst::Node::Tree(_))
                && !self.contiguous.contains(&branch.production.name)
            {
                let accepts = if branch.consumer.initialized {
                    branch
                        .consumer
                        .candidates
                        .iter()
                        .any(|c| c.matcher.accepts_primitive(&edge.node))
                } else {
                    get_factor_matcher(self.grammar, &branch.production.children)
                        .unwrap()
                        .accepts_primitive(&edge.node)
                };
                if !accepts {
                    continue;
                }
            }
            if branch.at > branch.start
                && self.contiguous.contains(&branch.production.name)
                && !self.primitive.contains(&branch.production.name)
                && branch.at < self.input.chars.len()
                && self.input.chars[branch.at - 1].end != self.input.chars[branch.at].start
            {
                self.completions(&branch);
                continue;
            }
            let mut inputs = branch.inputs.clone();
            inputs.push(id);
            if !self
                .consumed
                .insert((branch.production.name.clone(), branch.start, inputs.clone()))
            {
                continue;
            }
            let mut next = branch.as_ref().clone();
            next.inputs = inputs;
            next.at = edge.end;
            next.ambiguous |= edge.ambiguous;
            let state = next.consumer.consume(&edge.node);
            if state == State::Unmatched {
                continue;
            }
            self.furthest =
                self.furthest
                    .max(if matches!(state, State::Complete | State::Pending) {
                        edge.end
                    } else {
                        edge.start
                    });
            self.completions(&next);
            if state == State::Pending {
                let expected = self.register(next);
                for name in expected {
                    self.predict(&name, self.edges[id].end);
                }
            }
        }
    }

    fn result(&self, root: &str, start: usize, end: usize) -> Result<cst::Node, ParseError> {
        // A raw character and its named character-class node are alternative
        // views at one position. One view failing cannot terminate a lexical
        // token while another still extends it. Resolve maximal token spans
        // after the shared queue has exhausted all such views.
        let mut longest = HashMap::new();
        for edge in &self.edges {
            if let cst::Node::Tree(tree) = edge.node.as_ref() {
                if self.contiguous.contains(&tree.production_name)
                    && !self.primitive.contains(&tree.production_name)
                {
                    let end = longest
                        .entry((tree.production_name.as_str(), tree.start))
                        .or_insert(tree.end);
                    *end = (*end).max(tree.end);
                }
            }
        }
        fn maximal(node: &cst::Node, longest: &HashMap<(&str, usize), usize>) -> bool {
            if let cst::Node::Tree(tree) = node {
                if longest
                    .get(&(tree.production_name.as_str(), tree.start))
                    .is_some_and(|end| *end > tree.end)
                {
                    return false;
                }
                return tree.subtrees.iter().all(|node| maximal(node, longest));
            }
            true
        }
        let mut results = vec![];
        for edge in &self.edges {
            if edge.start == 0
                && edge.end == self.input.chars.len()
                && production_matches(root, &edge.node)
                && maximal(&edge.node, &longest)
            {
                results.push((edge.node.as_ref().clone(), edge.ambiguous));
            }
        }
        results.sort_by_key(|(node, _)| format!("{node:?}"));
        results.dedup();
        if results.len() > 1 || results.iter().any(|(_, ambiguous)| *ambiguous) {
            return Err(ParseError::Ambiguous {
                production: root.into(),
                start,
                end,
            });
        }
        let Some((mut result, _)) = results.pop() else {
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
            if self.primitive.contains(&tree.production_name) {
                if let cst::Node::Char(mut char) = tree.subtrees[0].clone() {
                    char.production_name = tree.production_name.clone();
                    *node = cst::Node::Char(char);
                }
            } else if self.grammar.identifiers.contains_key(&tree.production_name) {
                if let cst::Node::Word(mut word) = tree.subtrees[0].clone() {
                    word.production_name = tree.production_name.clone();
                    *node = cst::Node::Word(word);
                }
            }
        }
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
            if let Some(trivia) = cst::Node::from_trivia(
                self.input
                    .trivia
                    .iter()
                    .filter(|node| node.start >= position && node.end <= start)
                    .cloned()
                    .map(cst::Node::Char)
                    .collect(),
            ) {
                children.push(trivia);
            }
            children.push(child);
            position = end;
        }
        if let Some(trivia) = cst::Node::from_trivia(
            self.input
                .trivia
                .iter()
                .filter(|node| node.start >= position && node.end <= tree.end)
                .cloned()
                .map(cst::Node::Char)
                .collect(),
        ) {
            children.push(trivia);
        }
        tree.subtrees = children.into();
    }
}
