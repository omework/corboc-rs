//! Structural current facts are independent fields of a typed position, not a
//! conditional OwnershipTree or conditional map of complete object contents.
use super::position_queries::{IntrinsicRead, position_queries};
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StructuralField {
    /// Active creator of this concrete instance on the selected path.
    ScopeLimit(ActivationId),
    /// The binding is owned inline. Its external target lives on a
    /// separate stack and must be restored after the binding ends.
    AddressBinding,
    Storage,
    StoredConstant(Component),
    Region,
    Child(Component),
    Alternative(crate::symbol::SymbolId),
    Opaque,
    InitializedElements,
    IncomingElements,
    SequenceContents,
    Insertion(SelectionId),
    /// An acquired resource held by this binding, without a guessed payload
    /// field. Its owner stack remains the authoritative restitution relation.
    Resource(StackRegion),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructuralValue {
    Storage(Option<AddressId>),
    Constant(Option<ConstantValue>),
    Region(Option<StackRegion>),
    Flag(bool),
    Count(Option<u64>),
    Insertion(Option<Component>),
    Resource(Option<OwnershipPosition>),
}
impl StructuralField {
    pub(super) fn absent(&self) -> StructuralValue {
        match self {
            Self::Storage => StructuralValue::Storage(None),
            Self::StoredConstant(_) => StructuralValue::Constant(None),
            Self::Region => StructuralValue::Region(None),
            Self::ScopeLimit(_)
            | Self::AddressBinding
            | Self::Child(_)
            | Self::Alternative(_)
            | Self::Opaque
            | Self::SequenceContents => StructuralValue::Flag(false),
            Self::InitializedElements | Self::IncomingElements => StructuralValue::Count(None),
            Self::Insertion(_) => StructuralValue::Insertion(None),
            Self::Resource(_) => StructuralValue::Resource(None),
        }
    }
    fn accepts(&self, value: &StructuralValue) -> bool {
        matches!(
            (self, value),
            (Self::Storage, StructuralValue::Storage(_))
                | (Self::StoredConstant(_), StructuralValue::Constant(_))
                | (Self::Region, StructuralValue::Region(_))
                | (
                    Self::ScopeLimit(_)
                        | Self::AddressBinding
                        | Self::Child(_)
                        | Self::Alternative(_)
                        | Self::Opaque
                        | Self::SequenceContents,
                    StructuralValue::Flag(_)
                )
                | (
                    Self::InitializedElements | Self::IncomingElements,
                    StructuralValue::Count(_)
                )
                | (Self::Insertion(_), StructuralValue::Insertion(_))
                | (Self::Resource(_), StructuralValue::Resource(_))
        )
    }
}
pub(super) type StructuralKey = (OwnershipPosition, StructuralField);
pub(super) type StructuralFacts =
    HashMap<OwnershipPosition, HashMap<StructuralField, ConditionalFact<StructuralValue>>>;

impl EvolvingScopeState {
    pub fn structural_fields(&self, position: &OwnershipPosition) -> Vec<StructuralField> {
        let mut fields = std::collections::BTreeSet::new();
        for frame in &self.frames {
            if let Some(record) = frame.structure.get(position) {
                fields.extend(record.keys().cloned());
            }
        }
        fields.into_iter().collect()
    }
    pub fn structural(
        &self,
        position: &OwnershipPosition,
        field: StructuralField,
    ) -> ConditionalFact<StructuralValue> {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| frame.structure.get(position)?.get(&field))
            .cloned()
            .unwrap_or_else(|| ConditionalFact::known(field.absent()))
    }
    pub fn update_structural(
        &mut self,
        position: OwnershipPosition,
        field: StructuralField,
        value: ConditionalFact<StructuralValue>,
    ) -> Result<(), EvolvingError> {
        let valid = value.predicate(&mut self.guards, |value| field.accepts(value))?;
        if !self.guards.implies(self.reachable, valid)? {
            return Err(EvolvingError::InvalidStructuralField);
        }
        let old = self.structural(&position, field.clone());
        let value = ConditionalFact::select(&self.guards, self.reachable, &value, &old)?;
        let index = self.frames.len() - 1;
        if field == StructuralField::Region {
            self.links.invalidate(position.owner);
        }
        self.frames[index]
            .index
            .track_child(&position, &field, Some(&value));
        let key = (position, field);
        let old = self.frames[index]
            .structure
            .entry(key.0.clone())
            .or_default()
            .insert(key.1.clone(), value);
        self.note_edit(Edit::Structural(index, key, old));
        Ok(())
    }
    pub fn child_fields(&self, position: &OwnershipPosition) -> Vec<Component> {
        let mut children = std::collections::BTreeSet::new();
        for frame in &self.frames {
            if let Some(fields) = frame.structure.get(position) {
                for field in fields.keys() {
                    if let StructuralField::Child(component) = field {
                        children.insert(*component);
                    }
                }
            }
        }
        children.into_iter().collect()
    }

    /// Resource membership is compiler ownership metadata, not a component
    /// layout or a second debt table. Each fact uses the same decision domain
    /// as the resource stack and survives ordinary structural transactions.
    pub fn resource_memberships(&self, position: &OwnershipPosition) -> Vec<ConditionalFact<Option<OwnershipPosition>>> {
        self.structural_fields(position).into_iter().filter_map(|field| {
            matches!(field, StructuralField::Resource(_)).then(|| self.structural(position, field)
                .map(|value| match value { StructuralValue::Resource(member) => member.clone(), _ => None }))
        }).collect()
    }
}

position_queries!(EvolvingScopeState);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ast::{BuiltinTypeKind, NodeId},
        symbol::SymbolTable,
        types::{Type, TypeTable},
    };
    fn register(state: &mut EvolvingScopeState, p: &OwnershipPosition, storage: AddressId) {
        state
            .update_position(
                p.clone(),
                EvolvingPositionFacts {
                    initialization: ConditionalFact::known(Initialization::Initialized),
                    initializing: state.guards.falsehood(),
                    read: state.guards.falsehood(),
                    bounds: ConditionalFact::known(PositionBounds::unknown(storage)),
                },
            )
            .unwrap();
        let region = StackRegion::whole(storage);
        let root = state
            .stacks
            .push(&mut state.guards, state.stacks.empty(), p.clone())
            .unwrap();
        state.update_stack(region.clone(), root).unwrap();
        state
            .update_structural(
                p.clone(),
                StructuralField::Storage,
                ConditionalFact::known(StructuralValue::Storage(Some(storage))),
            )
            .unwrap();
        state
            .update_structural(
                p.clone(),
                StructuralField::Region,
                ConditionalFact::known(StructuralValue::Region(Some(region))),
            )
            .unwrap();
    }
    fn context() -> (
        SymbolTable,
        TypeTable,
        OwnershipIdentities,
        EvolvingScopeState,
        OwnershipPosition,
    ) {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
        let tree = ids.tree(&ValueShape::leaf(ty));
        let p = ids
            .owner(symbols.root_scope(), label, tree)
            .unwrap()
            .position();
        let mut state = EvolvingScopeState::new(&symbols);
        register(&mut state, &p, p.address);
        state
            .declare(
                label,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: p.clone(),
                    region: StackRegion::whole(p.address),
                }),
            )
            .unwrap();
        (symbols, types, ids, state, p)
    }
    #[test]
    fn independent_field_masks_use_shared_tops_without_building_complete_object_choices() {
        let (_, types, mut ids, mut state, parent) = context();
        let ty = ids.address(parent.address).unwrap().ty;
        let always = state.guards.truth();
        let mut available = always;
        let mut receivers = vec![];
        for index in 0..24 {
            let component = Component::Index(index);
            let mut field = parent.clone();
            field.path.push(component);
            let storage = ids.tree(&ValueShape::leaf(ty)).address();
            register(&mut state, &field, storage);
            state
                .update_structural(
                    parent.clone(),
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .unwrap();
            let g = state.guards.new_predicate();
            let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(index as usize + 1)));
            let tree = ids.tree(&ValueShape::leaf(ty));
            let receiver = OwnershipPosition {
                address: storage,
                ..ids.owner(state.scope(), label, tree).unwrap().position()
            };
            let region = StackRegion::whole(storage);
            let root = state.stack(&region).unwrap();
            let next = state
                .stacks
                .push_when(&mut state.guards, root, receiver.clone(), g)
                .unwrap();
            state.update_stack(region.clone(), next).unwrap();
            let not_g = state.guards.not(g).unwrap();
            available = state.guards.and(available, not_g).unwrap();
            assert_eq!(state.position_available_when(&field, &ids).unwrap(), not_g);
            receivers.push((region, receiver, g));
        }
        assert_eq!(
            state.position_available_when(&parent, &ids).unwrap(),
            available
        );
        assert_eq!(state.child_fields(&parent).len(), 24);
        assert!(state.stacks.node_count() < 200);
        assert!(state.guards.node_count() < 1500);
        assert!(
            state.frames[0]
                .structure
                .values()
                .map(HashMap::len)
                .sum::<usize>()
                < 100
        );
        for (region, receiver, g) in receivers {
            let root = state.stack(&region).unwrap();
            let root = state
                .stacks
                .pop_when(&mut state.guards, root, &receiver, g)
                .unwrap();
            state.update_stack(region, root).unwrap();
        }
        assert_eq!(
            state.position_available_when(&parent, &ids).unwrap(),
            always
        );
        assert_eq!(
            state.position_read_when(&parent, &ids, &types).unwrap(),
            state.guards.falsehood()
        );
    }
    #[test]
    fn guarded_storage_edits_and_transitive_read_are_fields_not_whole_tree_alternatives() {
        let (_, types, mut ids, mut state, parent) = context();
        let ty = ids.address(parent.address).unwrap().ty;
        let mut child = parent.clone();
        child.path.push(Component::Index(0));
        let storage = ids.tree(&ValueShape::leaf(ty)).address();
        register(&mut state, &child, storage);
        state
            .update_structural(
                parent.clone(),
                StructuralField::Child(Component::Index(0)),
                ConditionalFact::known(StructuralValue::Flag(true)),
            )
            .unwrap();
        let g = state.guards.new_predicate();
        let h = state.guards.new_predicate();
        let mut facts = state.position(&parent).unwrap().clone();
        facts.read = g;
        state.update_position(parent.clone(), facts).unwrap();
        let mut facts = state.position(&child).unwrap().clone();
        facts.read = h;
        state.update_position(child.clone(), facts).unwrap();
        let expected = state.guards.or(g, h).unwrap();
        assert_eq!(
            state.position_read_when(&child, &ids, &types).unwrap(),
            expected
        );
        let before = state.structural(&child, StructuralField::Storage);
        let replacement = ids.tree(&ValueShape::leaf(ty)).address();
        let result: Result<(), EvolvingError> = state.transaction(|state| {
            state.set_reachable(g)?;
            state.update_structural(
                child.clone(),
                StructuralField::Storage,
                ConditionalFact::known(StructuralValue::Storage(Some(replacement))),
            )?;
            assert_eq!(state.edits.len(), 2);
            Err(EvolvingError::InvalidStructuralField)
        });
        assert_eq!(result, Err(EvolvingError::InvalidStructuralField));
        assert_eq!(state.structural(&child, StructuralField::Storage), before);
        assert_eq!(
            state.update_structural(
                child.clone(),
                StructuralField::Region,
                ConditionalFact::known(StructuralValue::Flag(true))
            ),
            Err(EvolvingError::InvalidStructuralField)
        );
    }
    #[test]
    fn empty_interval_masks_no_parent_bytes_but_retains_its_exact_predecessor() {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let byte = types.intern(Type::Builtin(BuiltinTypeKind::U8)).unwrap();
        let sequence = types.intern(Type::Sequence(byte)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
        let tree = ids.tree(&ValueShape::leaf(sequence));
        let parent = ids.owner(state.scope(), label, tree).unwrap().position();
        register(&mut state, &parent, parent.address);
        let always = state.guards.truth();
        for index in 0..2 {
            let selection = ids.fresh_selection(NodeId::new(index + 1));
            let empty = ByteRange::new(0, 0).unwrap();
            ids.record_selection_region(selection, SelectionRegion::Bytes(Some(empty)))
                .unwrap();
            let component = if index == 0 {
                Component::Interval(empty, selection)
            } else {
                Component::Selected(selection)
            };
            let mut field = parent.clone();
            field.path.push(component);
            let storage = ids.tree(&ValueShape::leaf(sequence)).address();
            register(&mut state, &field, storage);
            state
                .update_structural(
                    parent.clone(),
                    StructuralField::Child(component),
                    ConditionalFact::known(StructuralValue::Flag(true)),
                )
                .unwrap();
            let receiver_label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(index + 4)));
            let tree = ids.tree(&ValueShape::leaf(sequence));
            let receiver = OwnershipPosition {
                address: storage,
                ..ids
                    .owner(state.scope(), receiver_label, tree)
                    .unwrap()
                    .position()
            };
            let region = StackRegion::whole(storage);
            let previous = state.stack(&region).unwrap();
            let root = state
                .stacks
                .push(&mut state.guards, previous, receiver.clone())
                .unwrap();
            state.update_stack(region.clone(), root).unwrap();
            assert_eq!(
                state.position_available_when(&field, &ids).unwrap(),
                state.guards.falsehood()
            );
            assert_eq!(
                state.position_available_when(&parent, &ids).unwrap(),
                always
            );
            assert_eq!(
                state
                    .stacks
                    .predecessor(&mut state.guards, root, &receiver, always)
                    .unwrap()
                    .as_known(),
                Some(&ConditionalTop::Owner(field))
            );
        }
    }
}
