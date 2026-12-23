//! Translate a result's logical component into the storage already supplied
//! by this invocation. Keep ambiguous choices as dynamic projections.
use super::*;

/// Resolve a component at the instant a value crosses a call boundary.
/// The set includes every possible live occupant, never an old field that
/// was overwritten before this point. Only an inactive enum alternative
/// can legitimately have no child at a particular exit.
fn components(
    storage: &PhysicalLifetimes,
    mut parents: BTreeSet<(MemoryPointId, AddressId)>,
    path: &[Component],
) -> Option<BTreeSet<(MemoryPointId, AddressId)>> {
    for &part in path {
        let mut children = BTreeSet::new();
        for &(at, value) in &parents {
            let mut found = false;
            for (child, parent, key) in storage.parent_relations() {
                if parent == value && key == part && storage.has_link(at, (child, (parent, key))) {
                    children.insert((at, child));
                    found = true;
                }
            }
            if !found && !matches!(part, Component::Alternative(..)) {
                return None;
            }
        }
        if children.is_empty() {
            return None;
        }
        parents = children;
    }
    Some(parents)
}

/// An exact field of an input is distinct from its enclosing argument.
/// Resolve through physical projections until reaching the formal root.
fn input_path(plan: &BodyMemoryPlan, mut child: AddressId) -> Option<(usize, Vec<Component>)> {
    let mut path = vec![];
    let mut visited = BTreeSet::new();
    while visited.insert(child) {
        let place = plan.place(child)?;
        if place.offset != 0 {
            return None;
        }
        match place.base {
            StorageBase::Input(index) => {
                path.reverse();
                return Some((index, path));
            }
            StorageBase::Projection(parent, component) => {
                path.push(component);
                child = parent;
            }
            _ => return None,
        }
    }
    None
}

fn supplied_input(plan: &BodyMemoryPlan, path: &[Component]) -> Option<(usize, Vec<Component>)> {
    let parents = plan
        .returns
        .iter()
        .filter_map(|&(_, at, root)| Some((at, root?)))
        .collect();
    let mut input = None;
    for (_, child) in components(&plan.storage, parents, path)? {
        let origin = input_path(plan, child)?;
        if input.as_ref().is_some_and(|prior| prior != &origin) {
            return None;
        }
        input = Some(origin);
    }
    input
}

impl Pass<'_> {
    pub(super) fn component_sources(
        &mut self,
        places: &BTreeMap<AddressId, StoragePlace>,
        callees: &HashMap<BodyKey, BodyMemoryPlan>,
    ) -> BTreeMap<AddressId, AddressId> {
        let mut choices = BTreeMap::<AddressId, BTreeSet<Option<(AddressId, bool)>>>::new();
        for &index in &self.invocations {
            let step = &self.body.state.steps[index];
            if !step.calls.is_empty() || step.source.body != self.body.effects.key {
                continue;
            }
            let Some(point) = step.instruction else {
                continue;
            };
            let FlowInstruction::Invoke { callee, .. } =
                &self.body.effects.graph.blocks[step.block.0].instructions[point].instruction
            else {
                continue;
            };
            let Some(Ok(call)) = &step.invocation else {
                continue;
            };
            for node in &call.output_nodes {
                let storage = node.value;
                let mut parent = storage;
                let mut path = vec![];
                while let Some(StoragePlace {
                    base: StorageBase::Projection(root, component),
                    ..
                }) = places.get(&parent)
                {
                    path.push(*component);
                    parent = *root;
                    if path.len() > places.len() {
                        break;
                    }
                }
                if path.is_empty() || !call.outputs.iter().any(|out| out.value == parent) {
                    continue;
                }
                path.reverse();
                let options = choices.entry(storage).or_default();
                let Some((input, source_path)) = callees
                    .get(callee)
                    .and_then(|plan| supplied_input(plan, &path))
                else {
                    options.insert(None);
                    continue;
                };
                let Some(actuals) = call.inputs.get(input).filter(|v| !v.is_empty()) else {
                    options.insert(None);
                    continue;
                };
                let retained = source_path.is_empty()
                    && self.info.effects().get(callee).is_some_and(|code| {
                        code.parameters
                            .get(input)
                            .is_some_and(|p| p.contract.retain)
                    });
                let Some(at) = self.observations.lookup(step.before) else {
                    options.insert(None);
                    continue;
                };
                let roots = actuals.iter().map(|actual| (at, actual.value)).collect();
                let Some(inputs) = components(&self.observations.storage, roots, &source_path)
                else {
                    options.insert(None);
                    continue;
                };
                for (_, source) in inputs {
                    options.insert(
                        (source != storage && places.contains_key(&source))
                            .then_some((source, retained)),
                    );
                }
            }
        }
        let mut sources = BTreeMap::new();
        for (logical, options) in choices {
            if options.len() != 1 {
                continue;
            }
            let Some((source, retained)) = options.into_iter().next().flatten() else {
                continue;
            };
            let StorageBase::Projection(parent, component) = places[&logical].base else {
                continue;
            };
            let identities = self.info.identities();
            if identities.address(logical).map(|a| a.ty) != identities.address(source).map(|a| a.ty)
                || self.contains_address(source, parent)
            {
                continue;
            }
            // Only definitive input roots can supply new inline destinations.
            // Temporary components keep their input's original location.
            if retained && self.births.contains_key(&source) && self.births.contains_key(&parent) {
                let parent = canonical_address(parent, &self.aliases);
                self.parents
                    .entry(source)
                    .or_default()
                    .insert((parent, component));
            }
            sources.insert(logical, source);
        }
        sources
    }
}

pub(super) fn resolve_components(
    places: &mut BTreeMap<AddressId, StoragePlace>,
    sources: &BTreeMap<AddressId, AddressId>,
) -> Result<(), MemoryErrorKind> {
    for (&logical, &source) in sources {
        let mut root = source;
        let mut seen = BTreeSet::new();
        while let Some(&next) = sources.get(&root) {
            if !seen.insert(root) {
                return Err(MemoryErrorKind::IncompatiblePlacement(
                    "cyclic result component binding".into(),
                ));
            }
            root = next;
        }
        places.insert(logical, places[&root].clone());
    }
    Ok(())
}
