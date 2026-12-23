//! A recursive transition network shared by all sources in a compilation.
//! A named arc calls a rule. The destination is its return address, so even
//! recursive calls share the definition without unrolling its graph.
use super::*;

pub(super) type RuleId = usize;
pub(super) type StateId = usize;

pub(super) struct Rule<'g> {
    pub name: &'g str,
    /// Character classes and keyword aliases are supplied by the seed stage.
    pub entry: Option<StateId>,
    pub contiguous: bool,
    pub maximal: bool,
}

/// Zero-width operations which need a run-time path boundary. Ordinary
/// epsilon arcs are closed once, before the first source character is read.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Boundary {
    Mark,
    Progress,
    Except(usize),
}

#[derive(Default)]
pub(super) struct State<'g> {
    pub accepting: bool,
    pub calls: Vec<(RuleId, StateId)>,
    pub literals: HashMap<&'g str, Vec<StateId>>,
    pub predicates: Vec<(fn(char) -> bool, StateId)>,
    pub boundaries: Vec<(Boundary, StateId)>,
}

pub(super) struct Network<'g> {
    pub ids: HashMap<&'g str, RuleId>,
    pub rules: Vec<Rule<'g>>,
    pub states: Vec<State<'g>>,
    pub root: RuleId,
    pub exclusions: Vec<ExceptMatcher<'g>>,
    pub native: bool,
}

#[derive(Clone, Copy)]
enum Transition<'g> {
    Skip,
    Call(RuleId),
    Literal(&'g str),
    Test(fn(char) -> bool),
    Boundary(Boundary),
}

struct Builder<'g> {
    grammar: &'g Grammar,
    ids: HashMap<&'g str, RuleId>,
    arcs: Vec<Vec<(Transition<'g>, StateId)>>,
    exits: HashSet<StateId>,
    exclusions: Vec<ExceptMatcher<'g>>,
}

impl<'g> Builder<'g> {
    fn state(&mut self) -> StateId {
        let id = self.arcs.len();
        self.arcs.push(vec![]);
        id
    }

    fn sequence(&mut self, nodes: &'g [Node], mut from: StateId, end: StateId) {
        if nodes.is_empty() {
            self.arcs[from].push((Transition::Skip, end));
        }
        for (i, node) in nodes.iter().enumerate() {
            let to = if i + 1 == nodes.len() {
                end
            } else {
                self.state()
            };
            self.lower(node, from, to);
            from = to;
        }
    }

    fn lower(&mut self, node: &'g Node, from: StateId, to: StateId) {
        let arc = match node {
            Node::Empty => Transition::Skip,
            Node::ProductionName(name) => Transition::Call(self.ids[name.as_str()]),
            Node::Terminal(text) => Transition::Literal(text),
            Node::SpecialSequence(pattern) if pattern.trim() == native::BODY_PATTERN => {
                Transition::Call(self.ids[native::BODY_TOKEN])
            }
            Node::SpecialSequence(pattern) => Transition::Test(
                SpecialSequenceMatcher::new(pattern)
                    .expect("validated predicate")
                    .predicate,
            ),
            Node::OneOf(nodes) => {
                for arm in nodes {
                    self.lower(arm, from, to);
                }
                return;
            }
            Node::Group(nodes) => return self.sequence(nodes, from, to),
            Node::Optional(nodes) => {
                self.sequence(nodes, from, to);
                Transition::Skip
            }
            Node::Repeated(nodes) => {
                // A loop may start inside a choice. Returning directly to
                // 'from' would incorrectly allow switching to another arm.
                let head = self.state();
                let body = self.state();
                let exit = self.state();
                self.arcs[from].push((Transition::Skip, head));
                self.arcs[head].push((Transition::Skip, to));
                self.arcs[head].push((Transition::Boundary(Boundary::Mark), body));
                self.sequence(nodes, body, exit);
                self.arcs[exit].push((Transition::Boundary(Boundary::Progress), head));
                return;
            }
            Node::Except(yes, no) => {
                // The right side is a membership test on the complete
                // included span. It never advances the parent cursor.
                let test = self.exclusions.len();
                self.exclusions
                    .push(ExceptMatcher::new(self.grammar, vec![], no.clone()));
                let body = self.state();
                let exit = self.state();
                self.arcs[from].push((Transition::Boundary(Boundary::Mark), body));
                self.sequence(yes, body, exit);
                self.arcs[exit].push((Transition::Boundary(Boundary::Except(test)), to));
                return;
            }
            _ => unreachable!("unsupported nodes rejected before lowering"),
        };
        self.arcs[from].push((arc, to));
    }

    fn close(&self, start: StateId) -> State<'g> {
        let mut state = State::default();
        let mut pending = vec![start];
        let mut seen = HashSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            state.accepting |= self.exits.contains(&id);
            for &(arc, to) in &self.arcs[id] {
                match arc {
                    Transition::Skip => pending.push(to),
                    Transition::Boundary(op) => state.boundaries.push((op, to)),
                    Transition::Call(name) => state.calls.push((name, to)),
                    Transition::Literal(text) => state.literals.entry(text).or_default().push(to),
                    Transition::Test(test) => state.predicates.push((test, to)),
                }
            }
        }
        state
    }
}

impl<'g> Network<'g> {
    pub fn compile(
        grammar: &'g Grammar,
        names: &HashSet<String>,
        primitive: &HashSet<String>,
        root: &str,
    ) -> Self {
        let mut rules = Vec::new();
        let mut ids = HashMap::new();
        let mut native = false;
        for name in names {
            let p = grammar.get(name).unwrap();
            let name = p.name.as_str();
            native |= p.children.iter().any(native::uses_body);
            let contiguous = grammar.assembled.contains_key(name) && {
                let mut refs = HashSet::new();
                for node in &p.children {
                    parser::references(node, &mut refs);
                }
                refs.is_subset(primitive)
            };
            ids.insert(name, rules.len());
            rules.push(Rule {
                name,
                entry: None,
                contiguous,
                maximal: contiguous && !primitive.contains(name),
            });
        }
        if native && !ids.contains_key(native::BODY_TOKEN) {
            ids.insert(native::BODY_TOKEN, rules.len());
            rules.push(Rule {
                name: native::BODY_TOKEN,
                entry: None,
                contiguous: false,
                maximal: false,
            });
        }
        let mut b = Builder {
            grammar,
            ids,
            arcs: vec![],
            exits: HashSet::new(),
            exclusions: vec![],
        };
        for rule in &mut rules {
            if grammar.chars.contains_key(rule.name) || grammar.identifiers.contains_key(rule.name)
            {
                continue;
            }
            let Some(p) = grammar.get(rule.name) else {
                continue;
            };
            let start = b.state();
            let end = b.state();
            b.exits.insert(end);
            b.sequence(&p.children, start, end);
            rule.entry = Some(start);
        }
        Self {
            root: b.ids[root],
            states: (0..b.arcs.len()).map(|id| b.close(id)).collect(),
            ids: b.ids,
            rules,
            exclusions: b.exclusions,
            native,
        }
    }
}
