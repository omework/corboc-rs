//! Guarded control frontier for one invocation. Entries contain only a cursor,
//! activation and guard. Ownership always remains in the evolving scope ledger.
use super::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlowLocation {
    Instruction {
        block: BlockId,
        instruction: usize,
    },
    Edge {
        from: BlockId,
        target: BlockId,
        remaining: usize,
        carry: Option<SlotId>,
    },
    Terminate {
        block: BlockId,
        remaining: usize,
    },
    Return {
        block: BlockId,
        remaining: usize,
        value: Option<SlotId>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    activation: ActivationId,
    location: FlowLocation,
}
#[derive(Debug)]
pub struct FlowAgenda {
    pending: BTreeMap<Key, GuardId>,
    order: Vec<Option<(usize, usize)>>,
    lengths: Vec<usize>,
    components: Vec<Option<usize>>,
    cyclic: BTreeSet<usize>,
}
fn gap(message: &str) -> ValidationError {
    ValidationError::ImplementationGap(message.into())
}
fn successors(terminator: &Terminator) -> Vec<BlockId> {
    match terminator {
        Terminator::Jump(edge) => vec![edge.target],
        Terminator::Branch {
            truth: Truth::True,
            yes,
            ..
        } => vec![yes.target],
        Terminator::Branch {
            truth: Truth::False,
            no,
            ..
        } => vec![no.target],
        Terminator::Branch { yes, no, .. }
        | Terminator::TestAlternative { yes, no, .. }
        | Terminator::TestBoolean { yes, no, .. }
        | Terminator::TestEqual { yes, no, .. } => vec![yes.target, no.target],
        Terminator::Choice(edges) => edges.iter().map(|edge| edge.target).collect(),
        Terminator::Exit { .. } | Terminator::Halt => vec![],
    }
}
impl FlowAgenda {
    /// Rank the saved CFG's SCC condensation. All predecessors of an acyclic
    /// join are visited before its common suffix, so their guards coalesce.
    /// Cyclic edges remain work; this order is not a convergence assumption.
    pub fn new(graph: &FlowGraph) -> Result<Self, ValidationError> {
        let count = graph.blocks.len();
        if graph.entry.0 >= count {
            return Err(gap("invalid ownership graph entry"));
        }
        let mut edges = vec![vec![]; count];
        let mut incoming = vec![vec![]; count];
        let mut reached = vec![false; count];
        let mut pending = vec![graph.entry.0];
        while let Some(block) = pending.pop() {
            if reached[block] {
                continue;
            }
            reached[block] = true;
            for next in successors(&graph.blocks[block].terminator) {
                if next.0 >= count {
                    return Err(gap("invalid ownership graph successor"));
                }
                edges[block].push(next.0);
                incoming[next.0].push(block);
                pending.push(next.0);
            }
        }
        let mut visited = vec![false; count];
        let mut finished = vec![];
        let mut stack = vec![(graph.entry.0, false)];
        while let Some((block, exiting)) = stack.pop() {
            if exiting {
                finished.push(block);
                continue;
            }
            if visited[block] {
                continue;
            }
            visited[block] = true;
            stack.push((block, true));
            for &next in edges[block].iter().rev() {
                if !visited[next] {
                    stack.push((next, false));
                }
            }
        }
        let mut component = vec![None; count];
        let mut components = 0;
        for &block in finished.iter().rev() {
            if component[block].is_some() {
                continue;
            }
            let mut work = vec![block];
            while let Some(block) = work.pop() {
                if component[block].is_some() {
                    continue;
                }
                component[block] = Some(components);
                work.extend(incoming[block].iter().copied());
            }
            components += 1;
        }
        let mut outgoing = vec![BTreeSet::new(); components];
        let mut indegree = vec![0; components];
        for block in 0..count {
            let Some(from) = component[block] else {
                continue;
            };
            for &next in &edges[block] {
                let to = component[next].unwrap();
                if from != to && outgoing[from].insert(to) {
                    indegree[to] += 1;
                }
            }
        }
        let mut roots: VecDeque<_> = indegree
            .iter()
            .enumerate()
            .filter_map(|(id, &degree)| (degree == 0).then_some(id))
            .collect();
        let mut ranks = vec![0; components];
        let mut processed = 0;
        while let Some(from) = roots.pop_front() {
            processed += 1;
            for &to in &outgoing[from] {
                ranks[to] = ranks[to].max(ranks[from] + 1);
                indegree[to] -= 1;
                if indegree[to] == 0 {
                    roots.push_back(to);
                }
            }
        }
        if processed != components {
            return Err(gap("ownership control condensation is cyclic"));
        }
        let mut order = vec![None; count];
        for (rpo, &block) in finished.iter().rev().enumerate() {
            order[block] = Some((ranks[component[block].unwrap()], rpo));
        }
        let mut cyclic = BTreeSet::new();
        for (block, component_id) in component.iter().enumerate() {
            if let Some(id) = component_id {
                if edges[block].contains(&block)
                    || component
                        .iter()
                        .filter(|other| **other == Some(*id))
                        .count()
                        > 1
                {
                    cyclic.insert(*id);
                }
            }
        }
        Ok(Self {
            components: component,
            cyclic,
            pending: BTreeMap::new(),
            order,
            lengths: graph
                .blocks
                .iter()
                .map(|block| block.instructions.len())
                .collect(),
        })
    }
    pub fn cyclic_block(&self, block: BlockId) -> bool {
        self.components
            .get(block.0)
            .and_then(|c| *c)
            .is_some_and(|c| self.cyclic.contains(&c))
    }
    pub fn cyclic_edge(&self, from: BlockId, target: BlockId) -> bool {
        self.cyclic_block(target) && self.components.get(from.0) == self.components.get(target.0)
    }
    fn priority(
        &self,
        location: &FlowLocation,
    ) -> Result<(usize, usize, usize, u8), ValidationError> {
        let (block, instruction, phase) = match location {
            FlowLocation::Instruction { block, instruction } => {
                if *instruction
                    > *self
                        .lengths
                        .get(block.0)
                        .ok_or_else(|| gap("unknown ownership flow cursor"))?
                {
                    return Err(gap("ownership instruction cursor exceeds its block"));
                }
                (*block, *instruction, 0)
            }
            FlowLocation::Edge { from, target, .. } => {
                if self.order.get(target.0).and_then(|order| *order).is_none() {
                    return Err(gap("unknown ownership edge continuation"));
                }
                (
                    *from,
                    *self
                        .lengths
                        .get(from.0)
                        .ok_or_else(|| gap("unknown ownership edge source"))?,
                    1,
                )
            }
            FlowLocation::Terminate { block, .. } => (
                *block,
                *self
                    .lengths
                    .get(block.0)
                    .ok_or_else(|| gap("unknown ownership termination source"))?,
                3,
            ),
            FlowLocation::Return { block, .. } => (
                *block,
                *self
                    .lengths
                    .get(block.0)
                    .ok_or_else(|| gap("unknown ownership return source"))?,
                2,
            ),
        };
        let (rank, rpo) = self
            .order
            .get(block.0)
            .and_then(|order| *order)
            .ok_or_else(|| gap("unreachable ownership flow cursor"))?;
        Ok((rank, rpo, instruction, phase))
    }
    pub fn enqueue(
        &mut self,
        guards: &mut GuardArena,
        activation: ActivationId,
        location: FlowLocation,
        when: GuardId,
    ) -> Result<(), ValidationError> {
        if guards
            .is_false(when)
            .map_err(|error| gap(&format!("invalid control guard: {error:?}")))?
        {
            return Ok(());
        }
        self.priority(&location)?;
        let key = Key {
            activation,
            location,
        };
        let previous = self
            .pending
            .get(&key)
            .copied()
            .unwrap_or(guards.falsehood());
        let joined = guards
            .or(previous, when)
            .map_err(|error| gap(&format!("invalid control guard: {error:?}")))?;
        self.pending.insert(key, joined);
        Ok(())
    }
    /// Parent continuations remain parked until their activation is current.
    /// This does not restore any current ownership facts or discard loop work.
    pub fn pop(&mut self, activation: ActivationId) -> Option<(FlowLocation, GuardId)> {
        let key = self
            .pending
            .keys()
            .filter(|key| key.activation == activation)
            .min_by_key(|key| {
                (
                    self.priority(&key.location)
                        .expect("validated frontier cursor"),
                    &key.location,
                )
            })
            .cloned()?;
        let guard = self.pending.remove(&key).unwrap();
        Some((key.location, guard))
    }
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
    pub fn len(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn block(terminator: Terminator) -> FlowBlock {
        FlowBlock {
            instructions: vec![],
            terminator,
        }
    }
    fn point(block: usize) -> FlowLocation {
        FlowLocation::Instruction {
            block: BlockId(block),
            instruction: 0,
        }
    }
    fn parent() -> ActivationId {
        ActivationId::from_index(0)
    }
    #[test]
    fn independent_branch_guards_join_before_the_common_suffix_without_state_packets() {
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(Terminator::Choice(vec![
                    Edge::direct(BlockId(1)),
                    Edge::direct(BlockId(2)),
                ])),
                block(Terminator::Jump(Edge::direct(BlockId(3)))),
                block(Terminator::Jump(Edge::direct(BlockId(3)))),
                block(Terminator::Halt),
            ],
        };
        let mut agenda = FlowAgenda::new(&graph).unwrap();
        let mut guards = GuardArena::new();
        let g = guards.new_predicate();
        let other = guards.not(g).unwrap();
        agenda.enqueue(&mut guards, parent(), point(1), g).unwrap();
        agenda
            .enqueue(&mut guards, parent(), point(2), other)
            .unwrap();
        for _ in 0..2 {
            let (location, when) = agenda.pop(parent()).unwrap();
            assert!(matches!(
                location,
                FlowLocation::Instruction {
                    block: BlockId(1) | BlockId(2),
                    ..
                }
            ));
            agenda
                .enqueue(&mut guards, parent(), point(3), when)
                .unwrap();
        }
        assert_eq!(agenda.len(), 1);
        assert_eq!(agenda.pop(parent()), Some((point(3), guards.truth())));
        assert!(agenda.is_empty());
    }
    #[test]
    fn scope_and_invocation_continuations_do_not_merge_with_each_other() {
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(Terminator::Halt)],
        };
        let mut agenda = FlowAgenda::new(&graph).unwrap();
        let mut guards = GuardArena::new();
        let all = guards.truth();
        let child = ActivationId::from_index(1);
        agenda
            .enqueue(&mut guards, parent(), point(0), all)
            .unwrap();
        agenda.enqueue(&mut guards, child, point(0), all).unwrap();
        assert_eq!(agenda.pop(child), Some((point(0), all)));
        assert_eq!(agenda.len(), 1);
        assert_eq!(agenda.pop(child), None);
        assert_eq!(agenda.pop(parent()), Some((point(0), all)));
    }
    #[test]
    fn a_backedge_is_not_discarded_merely_because_its_cursor_was_previously_popped() {
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![
                block(Terminator::Jump(Edge::direct(BlockId(1)))),
                block(Terminator::Jump(Edge::direct(BlockId(0)))),
            ],
        };
        let mut agenda = FlowAgenda::new(&graph).unwrap();
        let mut guards = GuardArena::new();
        let all = guards.truth();
        for _ in 0..3 {
            agenda
                .enqueue(&mut guards, parent(), point(0), all)
                .unwrap();
            assert_eq!(agenda.pop(parent()), Some((point(0), all)));
        }
    }
    #[test]
    fn invalid_or_foreign_control_cursors_never_replace_pending_work() {
        let graph = FlowGraph {
            entry: BlockId(0),
            blocks: vec![block(Terminator::Halt)],
        };
        let mut agenda = FlowAgenda::new(&graph).unwrap();
        let mut guards = GuardArena::new();
        let all = guards.truth();
        agenda
            .enqueue(&mut guards, parent(), point(0), all)
            .unwrap();
        assert!(
            agenda
                .enqueue(&mut guards, parent(), point(1), all)
                .is_err()
        );
        assert!(
            agenda
                .enqueue(&mut guards, parent(), point(0), GuardArena::new().truth())
                .is_err()
        );
        assert_eq!(agenda.pop(parent()), Some((point(0), all)));
    }
}
