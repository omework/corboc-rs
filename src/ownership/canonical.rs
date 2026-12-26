//! Alpha-equivalence of live ownership graphs, preserving aliases and correlated
//! restitution edges. Allocation counters and unreachable tombstones are not facts.
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};

pub(super) fn key(
    state: &OwnershipCheckpoint,
    ids: &OwnershipIdentities,
) -> Result<String, ValidationError> {
    Ok(describe(state, ids)?.key)
}

pub(super) struct Description {
    pub key: String,
    pub addresses: Vec<AddressId>,
}

pub(super) fn describe(
    state: &OwnershipCheckpoint,
    ids: &OwnershipIdentities,
) -> Result<Description, ValidationError> {
    describe_current(&state.facts, &state.effects, ids)
}

pub(super) fn describe_current(
    state: &CurrentOwnership,
    effects: &AccessEffects,
    ids: &OwnershipIdentities,
) -> Result<Description, ValidationError> {
    let mut c = Canonical {
        state,
        ids,
        labels: HashMap::new(),
        addresses: HashMap::new(),
        owners: HashMap::new(),
        selections: HashMap::new(),
        stacks: HashSet::new(),
        expanded: HashSet::new(),
        pending: VecDeque::new(),
        records: vec![],
    };
    c.records.push(format!(
        "scopes:{:?};writes:{:?};reads:{:?}",
        state
            .path
            .scopes()
            .iter()
            .map(|s| s.scope())
            .collect::<Vec<_>>(),
        effects.writes,
        effects.reads
    ));
    c.records.push(format!("constants:{:?}", state.constants));
    // Open descriptors are current storage dependencies, not past operations.
    c.records
        .push(format!("open-captures:{:?}", state.open_captures));
    for (node, selection) in &state.selections {
        let selection = c.selection(*selection)?;
        c.records
            .push(format!("saved:{}:{selection}", node.index()));
    }
    for (node, component) in &state.projections {
        let component = c.component(*component)?;
        c.records
            .push(format!("projection:{}:{component}", node.index()));
    }
    for (node, (region, position, value)) in &state.captured_regions {
        let label = c.label(region.label)?;
        let path = region
            .path
            .iter()
            .map(|component| c.component(*component))
            .collect::<Result<Vec<_>, _>>()?;
        let position = c.position(position)?;
        let value = c.address(*value)?;
        c.records.push(format!(
            "captured:{}:L{label}:{path:?}:{position}:A{value}",
            node.index()
        ));
    }
    for (slot, &label) in &state.bindings {
        let label_id = c.label(label)?;
        if let Some(view) = state.path.lookup(label) {
            let address = c.address(view.address)?;
            c.records.push(format!(
                "slot:{}:L{label_id}:A{address}:scope{}",
                slot.0,
                view.binding_scope.index()
            ));
            c.stack(view.address)?;
        } else {
            c.records
                .push(format!("slot:{}:L{label_id}:missing", slot.0));
        }
    }
    // Include unnamed live roots for finalization. Roots already reachable from
    // bindings are references; consumed unreachable snapshots need no expansion.
    let mut live: Vec<_> = super::boundary::effective_owners(&state.path)
        .into_iter()
        .filter(|o| {
            state
                .path
                .stack(o.tree().address())
                .and_then(|v| v.stack.active())
                .is_some_and(|active| active.id() == o.id())
                && !(o.tree().availability() == Availability::Transferred
                    && o.tree().transfer().is_none()
                    && matches!(o.tree().possession(), Possession::Definitive))
        })
        .collect();
    live.sort_by_key(|o| {
        (
            format!("{:?}", ids.label_origin(o.label())),
            o.scope(),
            o.id(),
        )
    });
    for owner in live {
        c.stack(owner.tree().address())?;
    }
    for (index, address) in state.inputs.iter().enumerate() {
        c.stack(*address)?;
        let address = c.address(*address)?;
        c.records.push(format!("input:{index}:A{address}"));
    }
    while let Some(owner_id) = c.pending.pop_front() {
        if !c.expanded.insert(owner_id) {
            continue;
        }
        let owner = state
            .path
            .scopes()
            .iter()
            .rev()
            .find_map(|frame| {
                frame
                    .ownership()
                    .owners()
                    .values()
                    .find_map(|stack| stack.get(owner_id))
            })
            .ok_or_else(|| {
                ValidationError::ImplementationGap("dangling owner in ownership graph".into())
            })?
            .clone();
        let rank = c.owners[&owner_id];
        let label = c.label(owner.label())?;
        let tree = c.tree(owner.tree())?;
        let activation = owner.activation().and_then(|id| {
            state
                .path
                .scopes()
                .iter()
                .position(|f| f.activation() == id)
        });
        c.records.push(format!(
            "owner:O{rank}:scope{}:activation{activation:?}:L{label}:{tree}",
            owner.scope().index()
        ));
    }
    let mut facts = vec![];
    for (address, fact) in &state.booleans {
        if let Some(rank) = c.addresses.get(address) {
            facts.push((*rank, *fact));
        }
    }
    facts.sort();
    c.records.push(format!("booleans:{facts:?}"));
    let mut equalities: Vec<_> = state
        .boolean_snapshots
        .groups()
        .iter()
        .filter_map(|group| {
            let mut members: Vec<_> = group
                .iter()
                .filter_map(|a| c.addresses.get(a).copied())
                .collect();
            members.sort_unstable();
            (members.len() > 1).then_some(members)
        })
        .collect();
    equalities.sort();
    c.records.push(format!("boolean-snapshots:{equalities:?}"));
    let mut constants = vec![];
    for (address, fields) in &state.constant_fields {
        if let Some(rank) = c.addresses.get(address) {
            constants.push((*rank, fields));
        }
    }
    constants.sort_by_key(|(rank, _)| *rank);
    c.records.push(format!("constant-fields:{constants:?}"));

    let mut addresses: Vec<_> = c.addresses.into_iter().collect();
    addresses.sort_by_key(|(_, rank)| *rank);
    Ok(Description {
        key: c.records.join("\n"),
        addresses: addresses.into_iter().map(|(address, _)| address).collect(),
    })
}

struct Canonical<'a> {
    state: &'a CurrentOwnership,
    ids: &'a OwnershipIdentities,
    labels: HashMap<LabelId, usize>,
    addresses: HashMap<AddressId, usize>,
    owners: HashMap<OwnerId, usize>,
    selections: HashMap<SelectionId, usize>,
    stacks: HashSet<AddressId>,
    expanded: HashSet<OwnerId>,
    pending: VecDeque<OwnerId>,
    records: Vec<String>,
}

impl Canonical<'_> {
    fn label(&mut self, label: LabelId) -> Result<usize, ValidationError> {
        if let Some(&rank) = self.labels.get(&label) {
            return Ok(rank);
        }
        let origin = self
            .ids
            .label_origin(label)
            .ok_or(StateError::InvalidLabel(label))?;
        let rank = self.labels.len();
        self.labels.insert(label, rank);
        self.records.push(format!("label:L{rank}:{origin:?}"));
        Ok(rank)
    }
    fn address(&mut self, address: AddressId) -> Result<usize, ValidationError> {
        if let Some(&rank) = self.addresses.get(&address) {
            return Ok(rank);
        }
        let ty = self
            .ids
            .address(address)
            .ok_or(StateError::InvalidAddress(address))?
            .ty;
        let rank = self.addresses.len();
        self.addresses.insert(address, rank);
        self.records
            .push(format!("address:A{rank}:type{}", ty.index()));
        Ok(rank)
    }
    fn selection(&mut self, selection: SelectionId) -> Result<usize, ValidationError> {
        if let Some(&rank) = self.selections.get(&selection) {
            return Ok(rank);
        }
        let origin = self
            .ids
            .selection_origin(selection)
            .ok_or_else(|| ValidationError::ImplementationGap("missing selection origin".into()))?;
        let rank = self.selections.len();
        self.selections.insert(selection, rank);
        self.records.push(format!(
            "selection:{rank}:node{}:{:?}",
            origin.index(),
            self.ids.selection_region(selection)
        ));
        Ok(rank)
    }
    fn owner(&mut self, owner: OwnerId) -> usize {
        if let Some(&rank) = self.owners.get(&owner) {
            return rank;
        }
        let rank = self.owners.len();
        self.owners.insert(owner, rank);
        self.pending.push_back(owner);
        rank
    }
    fn component(&mut self, component: Component) -> Result<String, ValidationError> {
        Ok(match component {
            Component::Target => "target".into(),
            Component::Field(symbol) => format!("field{}", symbol.index()),
            Component::Index(index) => format!("index{index}"),
            Component::Interval(range, selection) => format!(
                "interval{}..{}:{}",
                range.start,
                range.end,
                self.selection(selection)?
            ),
            Component::Alternative(tag, index) => format!("alternative{}:{index}", tag.index()),
            Component::Selected(selection) => format!("selected{}", self.selection(selection)?),
            Component::Element(selection) => format!("element{}", self.selection(selection)?),
        })
    }
    fn position(&mut self, position: &OwnershipPosition) -> Result<String, ValidationError> {
        let owner = self.owner(position.owner);
        let address = self.address(position.address)?;
        self.stack(position.address)?;
        let mut path = vec![];
        for &component in &position.path {
            path.push(self.component(component)?);
        }
        Ok(format!(
            "scope{}:O{owner}:A{address}:{path:?}",
            position.scope.index()
        ))
    }
    fn stack(&mut self, address: AddressId) -> Result<(), ValidationError> {
        if !self.stacks.insert(address) {
            return Ok(());
        }
        let rank = self.address(address)?;
        let view = self.state.path.stack(address);
        let scope = view.map(|view| view.scope);
        let ids: Vec<_> = view
            .map(|view| view.stack.entries().iter().map(Owner::id).collect())
            .unwrap_or_default();
        let owners: Vec<_> = ids.into_iter().map(|owner| self.owner(owner)).collect();
        self.records
            .push(format!("stack:A{rank}:scope{scope:?}:{owners:?}"));
        Ok(())
    }
    fn tree(&mut self, tree: &OwnershipTree) -> Result<String, ValidationError> {
        let address = self.address(tree.address())?;
        let bounds = tree.bounds();
        let storage = self.address(bounds.storage)?;
        self.records.push(format!(
            "bounds:A{address}:storage{storage}:{:?}:{:?}:derived{}",
            bounds.address_range, bounds.bounds, bounds.derived
        ));
        let possession = match tree.possession() {
            Possession::Definitive => "definitive".into(),
            Possession::Temporary(target) => {
                format!("temporary:{}", self.position(&target.position)?)
            }
        };
        let transfer = tree.transfer().map(|p| self.position(p)).transpose()?;
        let mut children = vec![];
        for (&component, child) in tree.children() {
            children.push((self.component(component)?, self.tree(child)?));
        }
        if let Some(contents) = tree.sequence_contents() {
            let inserted = contents
                .inserted()
                .iter()
                .map(|entry| {
                    Ok((
                        self.selection(entry.selection)?,
                        self.component(entry.component)?,
                    ))
                })
                .collect::<Result<Vec<_>, ValidationError>>()?;
            self.records.push(format!(
                "contents:A{address}:prefix{:?}:{inserted:?}",
                contents.incoming_elements()
            ));
        }
        Ok(format!(
            "A{address}:{:?}:initialization{:?}:initializing{:?}:read{}:alternatives{:?}:opaque{}:{possession}:to{transfer:?}:children{children:?}",
            tree.availability(),
            tree.initialization(),
            (tree.is_initializing(), tree.initialized_elements()),
            tree.is_read(),
            tree.alternatives(),
            tree.is_opaque()
        ))
    }
}
