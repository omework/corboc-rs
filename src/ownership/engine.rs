//! Shared, transactional ownership transitions. No AST construct is recognized here.
use super::*;
use crate::symbol::{SymbolId, SymbolKind};
use crate::{
    ast::{BuiltinTypeKind, ScopeId},
    symbol::SymbolTable,
    types::{ParameterContract, Type, TypeId, TypeTable},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Region {
    pub label: LabelId,
    pub path: Vec<Component>,
}
impl Region {
    pub fn whole(label: LabelId) -> Self {
        Self {
            label,
            path: vec![],
        }
    }
    pub fn component(&self, component: Component) -> Self {
        let mut region = self.clone();
        region.path.push(component);
        region
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    SelectElement {
        source: Region,
        index: Option<u64>,
        selection: SelectionId,
        shape: ValueShape,
    },
    BindAddressRange {
        source: Region,
        address_range: ByteRange,
        bounds: ByteRange,
    },
    UpdateBounds {
        source: Region,
        bounds: ByteRange,
    },
    SelectInterval {
        source: Region,
        interval: ByteRange,
        selection: SelectionId,
    },
    SelectDynamicInterval {
        source: Region,
        selection: SelectionId,
    },
    /// Construct an empty descriptor in eligible uninitialized sequence storage.
    InitializeSequence {
        source: Region,
    },
    /// Retain an item and attach its existing mirror to sequence contents.
    /// Selection identity names this insertion instance when length is dynamic.
    AppendSequence {
        sequence: Region,
        item: Region,
        selection: SelectionId,
    },
    BeginInitialization {
        source: Region,
    },
    /// Publish an initialized structural region after checking every required component.
    CompleteInitialization {
        source: Region,
    },
    AccessOperand {
        source: Operand,
        write: bool,
    },
    Materialize {
        source: ConstantValue,
        destination: LabelId,
        shape: ValueShape,
    },
    Reserve {
        destination: LabelId,
        shape: ValueShape,
    },
    Assign {
        target: AssignmentTarget,
        source: Region,
        effect: AssignmentEffect,
    },
    CheckTemporarySource {
        source: Region,
    },
    Create {
        destination: LabelId,
        shape: ValueShape,
    },
    Access {
        source: Region,
        write: bool,
    },
    Write {
        target: Region,
        source: Region,
    },
    Copy {
        source: Region,
        destination: LabelId,
    },
    RestrictAlternatives {
        source: Region,
        allowed: BTreeSet<SymbolId>,
    },
    Transfer {
        source: Region,
        destination: LabelId,
        contract: ParameterContract,
    },
    /// One metadata group of selected acquisitions, never a partial retain.
    AcquireView {
        source: Region,
        destination: LabelId,
        shape: ValueShape,
        read: bool,
    },
    /// Atomic consumption of an aggregate wrapper, or projection acquisitions
    /// when the wrapper itself owes restitution. No field is retained alone.
    Unpack {
        source: Region,
        destinations: BTreeMap<Component, LabelId>,
    },
    /// Keep a rebound binding in its existing activation, even when its value
    /// was initialized in a nested evaluation scope.
    Relocate {
        source: Region,
        activation: ActivationId,
    },
    Move {
        source: Region,
        destination: LabelId,
    },
    Replace {
        target: Region,
        source: Region,
    },
    Expand {
        source: Region,
        shape: ValueShape,
    },
    PruneSelections,
    Compose {
        destination: LabelId,
        ty: TypeId,
        components: BTreeMap<Component, Region>,
    },
    Select {
        source: Region,
        selection: SelectionId,
        shape: ValueShape,
    },
    Restore {
        source: Region,
    },
    Destroy {
        source: Region,
    },
    Finalize {
        source: Region,
    },
    EnterScope(ScopeId),
    EnterEffectScope(ScopeId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    InitializeSequence,
    /// Execute the element finalizer over the runtime initialized contents.
    FinalizeElements,
    Reserve,
    BeginInitialization,
    CompleteInitialization,
    Create,
    Materialize,
    Read,
    Mutate,
    Copy,
    Acquire,
    Retain,
    Move,
    Restore,
    Clean,
    Destroy,
    Release,
    FinalizeRecursive,
    SaveSelection,
    CreateInterval,
    Rebase,
    Rebind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub kind: ActionKind,
    pub position: OwnershipPosition,
    pub related: Option<OwnershipPosition>,
    pub ty: TypeId,
    pub region: AddressId,
    pub guards: Vec<(OwnershipPosition, SymbolId)>,
    /// Origin data for a materialized value; no fictitious source address.
    pub constant: Option<ConstantValue>,
    /// Value source for scalar Copy/Write, independent of ownership aliasing.
    pub copied_from: Option<AddressId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transition {
    pub value: Option<OwnershipPosition>,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationError {
    UnprovenDisjointness,
    InvalidUniqueSelection(&'static str),
    ReturnRelationship {
        declaration: crate::ast::NodeId,
        expected: Vec<Vec<crate::types::ReturnSource>>,
        possible_inputs: Vec<InputRegion>,
    },
    Bounds(BoundsError),
    ConstantReadOnly(ConstantValue),
    ConstantAssignment(ConstantValue),
    InvalidConstant(ConstantValue),
    DestinationState {
        target: Region,
        state: PositionState,
    },
    NotAssignmentPlace(Region),
    NoRestitutionOrigin(Region),
    NotProducedValue(Region),
    State(StateError),
    UnknownLabel(LabelId),
    Inactive(Region),
    Unavailable(Region),
    ReadOnly(Region),
    NotScalar(TypeId),
    InvalidType(TypeId),
    PartialRetain(Region),
    ExistingObligation(OwnershipPosition),
    /// A stored component would owe a value outside its containing struct.
    FieldRestitution(SymbolId),
    /// A retained argument left a contained acquisition outstanding on exit.
    UnsettledInput(InputRegion),
    NoRestitution(OwnershipPosition),
    DanglingTarget(OwnershipPosition),
    InvalidLink(OwnershipPosition),
    TypeMismatch {
        expected: TypeId,
        actual: TypeId,
    },
    OverlappingRegions,
    SelfAssignment,
    ImpossibleAlternative,
    /// Internal unreachable continuation: clean has no reachable return.
    DivergingCleanup,
    RootRequired,
    RootScopeExit,
    UnresolvedExit,
    EscapingLocalTarget(OwnershipPosition),
    ImplementationGap(String),
    InitializationInProgress(Region),
}
impl From<StateError> for ValidationError {
    fn from(e: StateError) -> Self {
        Self::State(e)
    }
}
impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ownership: {self:?}")
    }
}
impl std::error::Error for ValidationError {}

pub struct Engine<'a> {
    pub(super) ids: &'a mut OwnershipIdentities,
    pub(super) symbols: &'a SymbolTable,
    pub(super) types: &'a TypeTable,
    // Historical combined checking remains the normal pipeline until its
    // consumers are migrated. The state-only stage does not check permissions.
    pub(super) permissions: bool,
    #[cfg(test)]
    pub(super) cleanup: Option<super::cleanup::CleanupChoice<'a>>,
}

impl<'a> Engine<'a> {
    pub fn new(
        ids: &'a mut OwnershipIdentities,
        symbols: &'a SymbolTable,
        types: &'a TypeTable,
    ) -> Self {
        Self {
            ids,
            symbols,
            types,
            permissions: true,
            #[cfg(test)]
            cleanup: None,
        }
    }

    /// The same ownership invariants without write authorization. Read metadata
    /// is retained unchanged for the separate Permission pass.
    pub fn ownership_only(
        ids: &'a mut OwnershipIdentities,
        symbols: &'a SymbolTable,
        types: &'a TypeTable,
    ) -> Self {
        let mut engine = Self::new(ids, symbols, types);
        engine.permissions = false;
        engine
    }

    /// Path state, IDs and action publication all commit together.
    #[cfg(test)]
    pub fn apply(
        &mut self,
        state: &mut PathState,
        operation: &Operation,
    ) -> Result<Transition, ValidationError> {
        let checkpoint = self.ids.checkpoint();
        let transaction = state.begin_transaction();
        match self.execute(state, operation) {
            Ok(result) => {
                state.commit_transaction(transaction);
                self.ids.commit(checkpoint);
                Ok(result)
            }
            Err(error) => {
                state.rollback_transaction(transaction);
                self.ids.rollback(checkpoint);
                Err(error)
            }
        }
    }

    pub fn is_scalar(&self, ty: TypeId) -> bool {
        matches!(self.types.get(ty), Some(Type::NativeAddress))
            || matches!(self.types.get(ty), Some(Type::Builtin(kind)) if *kind != BuiltinTypeKind::Str)
    }

    #[cfg(test)]
    fn complete_initialization(
        &mut self,
        state: &mut PathState,
        position: &OwnershipPosition,
        tree: &OwnershipTree,
        label: LabelId,
    ) -> Result<(), ValidationError> {
        if tree.initialization() == Initialization::Ended {
            return Err(ValidationError::Unavailable(Region {
                label,
                path: position.path.clone(),
            }));
        }
        if tree.initialization() != Initialization::Initialized {
            let ty = self.type_of(tree)?;
            if tree.children().is_empty()
                && (!matches!(
                    self.types.get(ty),
                    Some(Type::Struct { .. } | Type::Tuple(_) | Type::Unit)
                ) || tree.is_opaque())
            {
                return Err(ValidationError::Unavailable(Region {
                    label,
                    path: position.path.clone(),
                }));
            }
            for (component, child) in tree.children() {
                let mut child_position = position.clone();
                child_position.path.push(*component);
                self.complete_initialization(state, &child_position, child, label)?;
            }
            self.owner_tree_mut(state, position)?
                .set_initialization(&position.path, Initialization::Initialized)?;
        }
        Ok(())
    }

    pub(super) fn type_of(&self, tree: &OwnershipTree) -> Result<TypeId, ValidationError> {
        let ty = self
            .ids
            .address(tree.address())
            .ok_or(StateError::InvalidAddress(tree.address()))?
            .ty;
        self.types.get(ty).ok_or(ValidationError::InvalidType(ty))?;
        Ok(ty)
    }

    /// Combines stored restrictions, intrinsic nominal qualifiers and active
    /// initialization phases without rebuilding any semantic data.
    #[cfg(test)]
    pub fn effective_read(
        &self,
        tree: &OwnershipTree,
        path: &[Component],
    ) -> Result<bool, ValidationError> {
        let mut node = tree;
        let restricted = |node: &OwnershipTree| -> Result<bool, ValidationError> {
            Ok(node.is_read()
                || (!node.is_initializing() && self.types.is_read(self.type_of(node)?)))
        };
        let mut read = restricted(node)?;
        for component in path {
            node = node
                .children()
                .get(component)
                .ok_or_else(|| StateError::UnknownPath(path.to_vec()))?;
            read |= restricted(node)?;
        }
        Ok(read)
    }

    #[cfg(test)]
    pub(super) fn resolve<'s>(
        &self,
        state: &'s PathState,
        region: &Region,
        write: bool,
    ) -> Result<(OwnershipPosition, &'s OwnershipTree), ValidationError> {
        let view = state
            .lookup(region.label)
            .ok_or(ValidationError::UnknownLabel(region.label))?;
        let owner = view
            .owners
            .and_then(|v| v.stack.active())
            .filter(|o| o.label() == region.label)
            .ok_or_else(|| ValidationError::Inactive(region.clone()))?;
        if owner.tree().effective_availability(&region.path)? != Availability::Available {
            return Err(ValidationError::Unavailable(region.clone()));
        }
        if write && self.effective_read(owner.tree(), &region.path)? {
            return Err(ValidationError::ReadOnly(region.clone()));
        }
        let mut node = owner.tree();
        for component in &region.path {
            self.check_sibling_regions(node, *component)?;
            if let Component::Alternative(tag, _) = component {
                if !node
                    .alternatives()
                    .is_some_and(|tags| tags.len() == 1 && tags.contains(tag))
                {
                    return Err(ValidationError::ImplementationGap(
                        "alternative presence requires a control-flow proof".into(),
                    ));
                }
            }
            node = node
                .children()
                .get(component)
                .ok_or_else(|| StateError::UnknownPath(region.path.clone()))?;
        }
        let mut position = owner.position();
        position.path = region.path.clone();
        let selected = owner.tree().at(&region.path).unwrap();
        if selected.is_initializing() {
            return Err(ValidationError::InitializationInProgress(region.clone()));
        }
        Ok((position, selected))
    }

    #[cfg(test)]
    pub(super) fn destination(
        &self,
        state: &PathState,
        label: LabelId,
    ) -> Result<(), ValidationError> {
        if self.ids.label_origin(label).is_none() {
            return Err(StateError::InvalidLabel(label).into());
        }
        if state.lookup(label).is_some() {
            return Err(StateError::LabelAlreadyBound(label).into());
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn insert_owner(
        &mut self,
        state: &mut PathState,
        label: LabelId,
        tree: OwnershipTree,
    ) -> Result<OwnershipPosition, ValidationError> {
        let address = tree.address();
        let mut owner = self.ids.owner(state.current_scope(), label, tree)?;
        owner.activation = Some(state.current_activation());
        let position = owner.position();
        if state.stack(address).is_some() {
            state.materialize_stack(address)?;
        } else {
            state
                .current_mut()
                .set_stack(address, OwnerStack::new(address))?;
        }
        state
            .current_mut()
            .stack_mut(address)
            .unwrap()
            .push(owner)?;
        state.current_mut().bind(label, address)?;
        Ok(position)
    }

    #[cfg(test)]
    pub(super) fn owner_tree_mut<'s>(
        &self,
        state: &'s mut PathState,
        position: &OwnershipPosition,
    ) -> Result<&'s mut OwnershipTree, ValidationError> {
        let inherited = state
            .scopes
            .iter()
            .rev()
            .find_map(|frame| {
                frame
                    .ownership
                    .owners
                    .get(&position.address)?
                    .get(position.owner)
                    .filter(|o| o.scope() == position.scope)
                    .cloned()
            })
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
        state.materialize_stack(position.address)?;
        if state.current().owners[&position.address]
            .get(position.owner)
            .is_none()
        {
            state
                .current_mut()
                .stack_mut(position.address)
                .unwrap()
                .prepend(inherited)?;
        }
        let owner = state
            .current_mut()
            .stack_mut(position.address)
            .unwrap()
            .get_mut(position.owner)
            .filter(|o| o.scope() == position.scope)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
        Ok(owner.tree_mut())
    }

    pub(super) fn action(
        &self,
        kind: ActionKind,
        position: OwnershipPosition,
        related: Option<OwnershipPosition>,
        tree: &OwnershipTree,
    ) -> Result<Action, ValidationError> {
        let guards = position
            .path
            .iter()
            .enumerate()
            .filter_map(|(i, component)| {
                if let Component::Alternative(tag, _) = component {
                    let mut parent = position.clone();
                    parent.path.truncate(i);
                    Some((parent, *tag))
                } else {
                    None
                }
            })
            .collect();
        Ok(Action {
            kind,
            position,
            related,
            ty: self.type_of(tree)?,
            region: tree.address(),
            guards,
            constant: None,
            copied_from: None,
        })
    }

    #[cfg(test)]
    fn execute(
        &mut self,
        state: &mut PathState,
        operation: &Operation,
    ) -> Result<Transition, ValidationError> {
        let mut result = Transition::default();
        match operation {
            Operation::SelectElement {
                source,
                index,
                selection,
                shape,
            } => {
                return self.select_element(state, source, *index, *selection, shape);
            }
            Operation::BindAddressRange {
                source,
                address_range,
                bounds,
            } => {
                let (position, tree) = self.resolve(state, source, false)?;
                if !address_range.contains(*bounds) {
                    return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
                }
                let old = tree.bounds();
                if old.address_range.end.is_some()
                    && old.address_range.known() != Some(*address_range)
                {
                    return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
                }
                let value = PositionBounds {
                    storage: old.storage,
                    address_range: AddressExtent {
                        start: address_range.start,
                        end: Some(address_range.end),
                    },
                    bounds: AddressExtent {
                        start: bounds.start,
                        end: Some(bounds.end),
                    },
                    derived: old.derived,
                };
                if old.derived && !old.bounds.known().is_some_and(|r| r.contains(*bounds)) {
                    return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
                }
                self.owner_tree_mut(state, &position)?
                    .set_bounds(&position.path, value)?;
                result.value = Some(position);
            }
            Operation::UpdateBounds { source, bounds } => {
                let (position, tree) = self.resolve(state, source, true)?;
                let updated = tree
                    .bounds()
                    .update(*bounds)
                    .map_err(ValidationError::Bounds)?;
                for child in tree.children().values() {
                    if child.availability() != Availability::Available
                        && !child
                            .bounds()
                            .bounds
                            .known()
                            .is_some_and(|r| bounds.contains(r))
                    {
                        return Err(ValidationError::OverlappingRegions);
                    }
                }
                self.owner_tree_mut(state, &position)?
                    .set_bounds(&position.path, updated)?;
                result.actions.push(self.action(
                    ActionKind::Mutate,
                    position.clone(),
                    None,
                    state.position(&position).unwrap(),
                )?);
                result.value = Some(position);
            }
            Operation::SelectDynamicInterval { source, selection } => {
                self.ids
                    .record_selection_region(*selection, SelectionRegion::Bytes(None))?;
                let (_, tree) = self.resolve(state, source, false)?;
                let ty = self.type_of(tree)?;
                if !matches!(self.types.get(ty), Some(Type::Sequence(_))) {
                    return Err(ValidationError::InvalidType(ty));
                }
                let mut bounds = tree.bounds();
                bounds.derived = true;
                bounds.bounds.end = None;
                let mut selected = self.execute(
                    state,
                    &Operation::Select {
                        source: source.clone(),
                        selection: *selection,
                        shape: ValueShape::leaf(ty),
                    },
                )?;
                let position = selected.value.clone().unwrap();
                self.owner_tree_mut(state, &position)?
                    .set_bounds(&position.path, bounds)?;
                let tree = state.position(&position).unwrap();
                selected.actions.push(self.action(
                    ActionKind::CreateInterval,
                    position,
                    None,
                    tree,
                )?);
                return Ok(selected);
            }
            Operation::SelectInterval {
                source,
                interval,
                selection,
            } => {
                self.ids
                    .record_selection_region(*selection, SelectionRegion::Bytes(Some(*interval)))?;
                let (mut position, tree) = self.selection_parent(state, source)?;
                let ty = self.type_of(tree)?;
                if !matches!(self.types.get(ty), Some(Type::Sequence(_))) {
                    return Err(ValidationError::InvalidType(ty));
                }
                self.check_sibling_regions(tree, Component::Interval(*interval, *selection))?;
                let bounds = tree
                    .bounds()
                    .narrow(*interval)
                    .map_err(ValidationError::Bounds)?;
                if matches!(self.types.get(ty), Some(Type::Sequence(element))
                    if matches!(self.types.get(*element), Some(Type::Builtin(crate::ast::BuiltinTypeKind::U8))))
                    && tree
                        .initialized_elements()
                        .is_some_and(|len| interval.end > len)
                {
                    return Err(ValidationError::Bounds(BoundsError::OutOfBounds));
                }
                let address = tree.address();
                let mut selected = self.ids.component_tree(
                    address,
                    Component::Interval(*interval, *selection),
                    &ValueShape::leaf(ty),
                )?;
                selected.set_bounds(&[], bounds)?;
                self.owner_tree_mut(state, &position)?.insert(
                    &source.path,
                    Component::Interval(*interval, *selection),
                    selected.clone(),
                )?;
                position
                    .path
                    .push(Component::Interval(*interval, *selection));
                result.actions.push(self.action(
                    ActionKind::SaveSelection,
                    position.clone(),
                    None,
                    &selected,
                )?);
                result.actions.push(self.action(
                    ActionKind::CreateInterval,
                    position.clone(),
                    None,
                    &selected,
                )?);
                result.value = Some(position);
            }
            Operation::AccessOperand {
                source: Operand::Owned(source),
                write,
            } => {
                return self.execute(
                    state,
                    &Operation::Access {
                        source: source.clone(),
                        write: *write,
                    },
                );
            }
            Operation::AccessOperand {
                source: Operand::Constant(value),
                write,
            } => {
                self.check_constant(*value)?;
                if *write {
                    return Err(ValidationError::ConstantReadOnly(*value));
                }
            }
            Operation::Materialize {
                source,
                destination,
                shape,
            } => {
                self.check_constant(*source)?;
                let mut result = self.execute(
                    state,
                    &Operation::Create {
                        destination: *destination,
                        shape: shape.clone(),
                    },
                )?;
                for action in &mut result.actions {
                    if action.kind == ActionKind::Create {
                        action.kind = ActionKind::Materialize;
                        action.constant = Some(*source);
                    }
                }
                return Ok(result);
            }
            Operation::InitializeSequence { source } => {
                let status = self.position_state(state, source)?;
                if status != PositionState::Uninitialized {
                    return Err(ValidationError::DestinationState {
                        target: source.clone(),
                        state: status,
                    });
                }
                let owner = state
                    .lookup(source.label)
                    .and_then(|v| v.owners)
                    .and_then(|v| v.stack.active())
                    .ok_or_else(|| ValidationError::Inactive(source.clone()))?;
                let mut position = owner.position();
                position.path = source.path.clone();
                let tree = owner
                    .tree()
                    .at(&source.path)
                    .ok_or_else(|| StateError::UnknownPath(source.path.clone()))?;
                if !matches!(self.types.get(self.type_of(tree)?), Some(Type::Sequence(_))) {
                    return Err(ValidationError::ImplementationGap(
                        "sequence initialization requires sequence storage".into(),
                    ));
                }
                if self.effective_read(owner.tree(), &source.path)? {
                    return Err(ValidationError::ReadOnly(source.clone()));
                }
                self.owner_tree_mut(state, &position)?
                    .set_initialization(&position.path, Initialization::Initialized)?;
                self.owner_tree_mut(state, &position)?
                    .set_initialized_elements(&position.path, Some(0))?;
                let mut bounds = self
                    .owner_tree_mut(state, &position)?
                    .at(&position.path)
                    .unwrap()
                    .bounds();
                bounds.bounds.end = Some(bounds.bounds.start);
                self.owner_tree_mut(state, &position)?
                    .set_bounds(&position.path, bounds)?;
                result.actions.push(self.action(
                    ActionKind::InitializeSequence,
                    position.clone(),
                    None,
                    state.position(&position).unwrap(),
                )?);
                result.value = Some(position);
            }
            Operation::AppendSequence {
                sequence,
                item,
                selection,
            } => {
                return self.append_sequence(state, sequence, item, *selection);
            }
            Operation::BeginInitialization { source } => {
                if !source.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                let status = self.position_state(state, source)?;
                if status != PositionState::Uninitialized {
                    return Err(ValidationError::DestinationState {
                        target: source.clone(),
                        state: status,
                    });
                }
                let owner = state
                    .lookup(source.label)
                    .unwrap()
                    .owners
                    .unwrap()
                    .stack
                    .active()
                    .unwrap();
                let position = owner.position();
                let tree = owner.tree();
                if tree.is_initializing() {
                    return Err(ValidationError::InitializationInProgress(source.clone()));
                }
                if tree.is_read() {
                    return Err(ValidationError::ReadOnly(source.clone()));
                }
                if !matches!(tree.possession(), Possession::Definitive) {
                    return Err(ValidationError::ExistingObligation(position));
                }
                self.owner_tree_mut(state, &position)?
                    .set_initializing(&[], true)?;
                let tree = state.position(&position).unwrap();
                result.actions.push(self.action(
                    ActionKind::BeginInitialization,
                    position.clone(),
                    None,
                    tree,
                )?);
                let sequences: Vec<_> = state
                    .position(&position)
                    .unwrap()
                    .children()
                    .iter()
                    .filter_map(|(&c, t)| {
                        matches!(
                            self.types.get(self.type_of(t).ok()?),
                            Some(Type::Sequence(_))
                        )
                        .then_some(c)
                    })
                    .collect();
                for c in sequences {
                    result.actions.extend(
                        self.execute(
                            state,
                            &Operation::InitializeSequence {
                                source: source.component(c),
                            },
                        )?
                        .actions,
                    );
                }
                result.value = Some(position);
            }
            Operation::CompleteInitialization { source } => {
                let status = self.position_state(state, source)?;
                if !matches!(
                    status,
                    PositionState::Initialized
                        | PositionState::Uninitialized
                        | PositionState::PartiallyInitialized
                ) {
                    return Err(ValidationError::DestinationState {
                        target: source.clone(),
                        state: status,
                    });
                }
                let view = state.lookup(source.label).unwrap();
                let owner = view.owners.unwrap().stack.active().unwrap();
                let mut position = owner.position();
                position.path = source.path.clone();
                let tree = owner
                    .tree()
                    .at(&source.path)
                    .ok_or_else(|| StateError::UnknownPath(source.path.clone()))?
                    .clone();
                self.complete_initialization(state, &position, &tree, source.label)?;
                self.owner_tree_mut(state, &position)?
                    .set_initializing(&position.path, false)?;
                let (_, tree) = self.resolve(state, source, false)?;
                result.actions.push(self.action(
                    ActionKind::CompleteInitialization,
                    position.clone(),
                    None,
                    tree,
                )?);
                result.value = Some(position);
            }
            Operation::Reserve { destination, shape } => {
                self.destination(state, *destination)?;
                for ty in shape_types(shape) {
                    self.types.get(ty).ok_or(ValidationError::InvalidType(ty))?;
                }
                let mut tree = self.ids.tree(shape);
                tree.reserve();
                let snapshot = tree.clone();
                let position = self.insert_owner(state, *destination, tree)?;
                result.actions.push(self.action(
                    ActionKind::Reserve,
                    position.clone(),
                    None,
                    &snapshot,
                )?);
                result.value = Some(position);
            }
            Operation::Assign {
                target,
                source,
                effect,
            } => return self.assign(state, target, source, *effect),
            Operation::CheckTemporarySource { source } => {
                self.check_temporary_source(state, source)?
            }
            Operation::Create { destination, shape } => {
                self.destination(state, *destination)?;
                for ty in shape_types(shape) {
                    self.types.get(ty).ok_or(ValidationError::InvalidType(ty))?;
                }
                let tree = self.ids.tree(shape);
                let action_tree = tree.clone();
                let position = self.insert_owner(state, *destination, tree)?;
                result.actions.push(self.action(
                    ActionKind::Create,
                    position.clone(),
                    None,
                    &action_tree,
                )?);
                result.value = Some(position);
            }
            Operation::Access { source, write } => {
                let (position, tree) = self.resolve(state, source, *write)?;
                result.actions.push(self.action(
                    if *write {
                        ActionKind::Mutate
                    } else {
                        ActionKind::Read
                    },
                    position.clone(),
                    None,
                    tree,
                )?);
                result.value = Some(position);
            }
            Operation::Write { target, source } => {
                let (target_position, target_tree) = self.resolve(state, target, true)?;
                let (source_position, source_tree) = self.resolve(state, source, false)?;
                let expected = self.type_of(target_tree)?;
                let actual = self.type_of(source_tree)?;
                if expected != actual {
                    return Err(ValidationError::TypeMismatch { expected, actual });
                }
                if !self.is_scalar(expected) {
                    return Err(ValidationError::NotScalar(expected));
                }
                if target_tree.address() == source_tree.address() {
                    return Err(ValidationError::SelfAssignment);
                }
                result.actions.push(self.action(
                    ActionKind::Read,
                    source_position,
                    None,
                    source_tree,
                )?);
                let mut write = self.action(
                    ActionKind::Mutate,
                    target_position.clone(),
                    None,
                    target_tree,
                )?;
                write.copied_from = Some(source_tree.address());
                result.actions.push(write);
                result.value = Some(target_position);
            }
            Operation::RestrictAlternatives { source, allowed } => {
                let (position, tree) = self.resolve(state, source, false)?;
                let mut possible = self.variant_tags(tree)?;
                possible.retain(|tag| allowed.contains(tag));
                if possible.is_empty() {
                    return Err(ValidationError::ImpossibleAlternative);
                }
                let action = self.action(ActionKind::Read, position.clone(), None, tree)?;
                self.owner_tree_mut(state, &position)?
                    .set_alternatives(&source.path, possible)?;
                result.actions.push(action);
                result.value = Some(position);
            }
            Operation::Copy {
                source,
                destination,
            } => {
                self.destination(state, *destination)?;
                let (source_position, tree) = self.resolve(state, source, false)?;
                let ty = self.type_of(tree)?;
                let read = self.action(ActionKind::Read, source_position.clone(), None, tree)?;
                if !self.is_scalar(ty) {
                    return Err(ValidationError::NotScalar(ty));
                }
                let tree = self.ids.tree(&ValueShape::leaf(ty));
                let action_tree = tree.clone();
                let position = self.insert_owner(state, *destination, tree)?;
                let mut copy = self.action(
                    ActionKind::Copy,
                    position.clone(),
                    Some(source_position),
                    &action_tree,
                )?;
                copy.copied_from = Some(read.region);
                result.actions.push(copy);
                result.actions.insert(0, read);
                result.value = Some(position);
            }
            Operation::Relocate { source, activation } => {
                if !source.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                let frame = state
                    .scopes
                    .iter()
                    .position(|f| f.activation == *activation)
                    .ok_or(ValidationError::UnresolvedExit)?;
                let (old, tree) = self.resolve(state, source, false)?;
                let tree = tree.clone();
                let mut owner =
                    self.ids
                        .owner(state.scopes[frame].scope, source.label, tree.clone())?;
                owner.activation = Some(*activation);
                let position = owner.position();
                self.retarget_tree(state, &old, &position, &tree)?;
                let stack = state.materialize_stack(old.address)?;
                stack.remove(old.owner);
                stack.push(owner)?;
                for f in state.scopes.iter_mut() {
                    f.ownership.remove_label(source.label);
                }
                state.scopes[frame]
                    .ownership
                    .bind(source.label, old.address)?;
                result.actions.push(self.action(
                    ActionKind::Move,
                    position.clone(),
                    Some(old),
                    &tree,
                )?);
                result.value = Some(position);
            }
            Operation::Unpack {
                source,
                destinations,
            } => {
                if !source.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                let (position, tree) = self.resolve(state, source, false)?;
                let tree = tree.clone();
                if tree.is_opaque() {
                    return Err(ValidationError::ImplementationGap(
                        "unpacking recursive storage requires a represented structural layer"
                            .into(),
                    ));
                }
                if !matches!(
                    self.types.get(self.type_of(&tree)?),
                    Some(
                        Type::Tuple(_)
                            | Type::Enum { .. }
                            | Type::Callable(_)
                            | Type::Future(_)
                            | Type::Partial { .. }
                    )
                ) {
                    return Err(ValidationError::ImplementationGap(
                        "unpack requires a structural aggregate or acquisition group".into(),
                    ));
                }
                for (&component, &label) in destinations {
                    self.destination(state, label)?;
                    self.resolve(state, &source.component(component), false)?;
                }
                if matches!(tree.possession(), Possession::Temporary(_)) {
                    for (&component, &destination) in destinations {
                        let transition = self.execute(
                            state,
                            &Operation::Transfer {
                                source: source.component(component),
                                destination,
                                contract: ParameterContract {
                                    send: false,
                                    retain: false,
                                    read: false,
                                },
                            },
                        )?;
                        if result.value.is_none() {
                            result.value = transition.value;
                        }
                        result.actions.extend(transition.actions);
                    }
                } else {
                    result.actions.push(self.action(
                        ActionKind::Clean,
                        position.clone(),
                        None,
                        &tree,
                    )?);
                    self.run_cleanup(state, &position, &mut result.actions)?;
                    let current = state
                        .position(&position)
                        .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
                        .clone();
                    for (&component, &destination) in destinations {
                        let mut child = current.children()[&component].clone();
                        child.set_read(&[], self.effective_read(&tree, &[])? || child.is_read())?;
                        let mut old = position.clone();
                        old.path.push(component);
                        let new = self.insert_owner(state, destination, child.clone())?;
                        self.retarget_tree(state, &old, &new, &child)?;
                        self.owner_tree_mut(state, &position)?
                            .remove_component(&[], component)?;
                        result.actions.push(self.action(
                            ActionKind::Move,
                            new.clone(),
                            Some(old),
                            &child,
                        )?);
                        if result.value.is_none() {
                            result.value = Some(new);
                        }
                    }
                    // The shared finalizer handles every remaining possession;
                    // the wrapper clean already ran and must not run twice.
                    let remaining = state.position(&position).unwrap().clone();
                    for &component in remaining.children().keys().rev() {
                        if let Component::Alternative(tag, _) = component {
                            if remaining.alternatives().is_some_and(|s| !s.contains(&tag)) {
                                continue;
                            }
                        }
                        let mut child = position.clone();
                        child.path.push(component);
                        self.finalize(state, &child, &mut result.actions)?;
                    }
                    result.actions.push(self.action(
                        ActionKind::Destroy,
                        position.clone(),
                        None,
                        &remaining,
                    )?);
                    state
                        .materialize_stack(position.address)?
                        .remove(position.owner);
                }
            }
            Operation::AcquireView {
                source,
                destination,
                shape,
                read,
            } => {
                self.destination(state, *destination)?;
                let Some(Type::Partial { base, .. }) = self.types.get(shape.ty) else {
                    return Err(ValidationError::ImplementationGap(
                        "acquisition view requires a partial semantic type".into(),
                    ));
                };
                let view = state
                    .lookup(source.label)
                    .ok_or(ValidationError::UnknownLabel(source.label))?;
                let owner = view
                    .owners
                    .and_then(|v| v.stack.active())
                    .filter(|o| o.label() == source.label)
                    .ok_or_else(|| ValidationError::Inactive(source.clone()))?;
                let tree = owner
                    .tree()
                    .at(&source.path)
                    .ok_or_else(|| StateError::UnknownPath(source.path.clone()))?;
                let actual = self.type_of(tree)?;
                let actual_base = match self.types.get(actual) {
                    Some(Type::Partial { base, .. }) => *base,
                    _ => actual,
                };
                if *base != actual_base {
                    return Err(ValidationError::TypeMismatch {
                        expected: *base,
                        actual: actual_base,
                    });
                }
                let mut components = BTreeMap::new();
                for (&component, child) in &shape.children {
                    let label = self
                        .ids
                        .fresh_label(self.ids.label_origin(*destination).unwrap());
                    let selected = source.component(component);
                    let operation =
                        if matches!(self.types.get(child.ty), Some(Type::Partial { .. })) {
                            Operation::AcquireView {
                                source: selected,
                                destination: label,
                                shape: child.clone(),
                                read: *read,
                            }
                        } else {
                            Operation::Transfer {
                                source: selected,
                                destination: label,
                                contract: ParameterContract {
                                    send: false,
                                    retain: false,
                                    read: *read,
                                },
                            }
                        };
                    result
                        .actions
                        .extend(self.execute(state, &operation)?.actions);
                    components.insert(component, Region::whole(label));
                }
                let composed = self.execute(
                    state,
                    &Operation::Compose {
                        destination: *destination,
                        ty: shape.ty,
                        components,
                    },
                )?;
                result.value = composed.value;
                result.actions.extend(composed.actions);
            }
            Operation::Transfer {
                source,
                destination,
                contract,
            } => {
                self.destination(state, *destination)?;
                let (source_position, tree) = self.resolve(state, source, false)?;
                if contract.retain
                    && (!source.path.is_empty()
                        || matches!(
                            self.types.get(self.type_of(tree)?),
                            Some(Type::Partial { .. })
                        ))
                {
                    return Err(ValidationError::PartialRetain(source.clone()));
                }
                if contract.retain && matches!(tree.possession(), Possession::Temporary(_)) {
                    return Err(ValidationError::ExistingObligation(source_position));
                }
                let mut tree = tree.clone();
                let owner = state
                    .stack(source_position.address)
                    .unwrap()
                    .stack
                    .get(source_position.owner)
                    .unwrap();
                let inherited_read = self.effective_read(owner.tree(), &source.path)?;
                tree.set_read(&[], inherited_read || contract.read)?;
                tree.set_possession(
                    &[],
                    if contract.retain {
                        Possession::Definitive
                    } else {
                        Possession::Temporary(RestitutionTarget {
                            position: source_position.clone(),
                        })
                    },
                )?;
                let action_tree = tree.clone();
                let position = self.insert_owner(state, *destination, tree.clone())?;
                self.owner_tree_mut(state, &source_position)?
                    .mark_unavailable(
                        &source.path,
                        if contract.retain {
                            None
                        } else {
                            Some(position.clone())
                        },
                    )?;
                if contract.retain {
                    self.owner_tree_mut(state, &source_position)?
                        .set_initialization(&source.path, Initialization::Ended)?;
                }
                self.retarget_children(state, &source_position, &position, &tree)?;
                result.actions.push(self.action(
                    if contract.retain {
                        ActionKind::Retain
                    } else {
                        ActionKind::Acquire
                    },
                    position.clone(),
                    Some(source_position),
                    &action_tree,
                )?);
                result.value = Some(position);
            }
            Operation::Move {
                source,
                destination,
            } => {
                if !source.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                self.destination(state, *destination)?;
                let (old, tree) = self.resolve(state, source, false)?;
                let tree = tree.clone();
                let position = self.insert_owner(state, *destination, tree.clone())?;
                self.retarget_tree(state, &old, &position, &tree)?;
                state.materialize_stack(old.address)?.remove(old.owner);
                result.actions.push(self.action(
                    ActionKind::Move,
                    position.clone(),
                    Some(old),
                    &tree,
                )?);
                result.value = Some(position);
            }
            Operation::Replace { target, source } => {
                if target.path.is_empty() || !source.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                let (target_position, old) = self.resolve(state, target, false)?;
                let (source_position, replacement) = self.resolve(state, source, false)?;
                let replacement = replacement.clone();
                let expected = self.type_of(old)?;
                let actual = self.type_of(&replacement)?;
                if expected != actual {
                    return Err(ValidationError::TypeMismatch { expected, actual });
                }
                let mut parent = target.clone();
                parent.path.pop();
                let view = state.lookup(parent.label).unwrap().owners.unwrap();
                if self.effective_read(view.stack.active().unwrap().tree(), &parent.path)? {
                    return Err(ValidationError::ReadOnly(target.clone()));
                }
                if old.address() == replacement.address() {
                    return Err(ValidationError::SelfAssignment);
                }
                result.actions.push(self.action(
                    ActionKind::Rebind,
                    target_position.clone(),
                    None,
                    old,
                )?);
                self.finalize(state, &target_position, &mut result.actions)?;
                self.retarget_tree(state, &source_position, &target_position, &replacement)?;
                self.owner_tree_mut(state, &target_position)?
                    .replace(&target.path, replacement.clone())?;
                state
                    .materialize_stack(source_position.address)?
                    .remove(source_position.owner);
                result.actions.push(self.action(
                    ActionKind::Move,
                    target_position.clone(),
                    Some(source_position),
                    &replacement,
                )?);
                result.value = Some(target_position);
            }
            Operation::Expand { source, shape } => {
                // Looking up an existing schema is not an access to the whole
                // aggregate: available siblings of a partial value stay usable.
                let view = state
                    .lookup(source.label)
                    .ok_or(ValidationError::UnknownLabel(source.label))?;
                let owner = view
                    .owners
                    .and_then(|v| v.stack.active())
                    .filter(|o| o.label() == source.label)
                    .ok_or_else(|| ValidationError::Inactive(source.clone()))?;
                let mut position = owner.position();
                position.path = source.path.clone();
                let tree = owner
                    .tree()
                    .at(&source.path)
                    .ok_or_else(|| StateError::UnknownPath(source.path.clone()))?;
                if matches!(self.types.get(self.type_of(tree)?),Some(Type::Partial{base,..}) if *base==shape.ty)
                {
                    result.value = Some(position);
                    return Ok(result);
                }
                if self.type_of(tree)? != shape.ty {
                    return Err(ValidationError::TypeMismatch {
                        expected: self.type_of(tree)?,
                        actual: shape.ty,
                    });
                }
                let address = tree.address();
                let missing: Vec<_> = shape
                    .children
                    .iter()
                    .filter(|(component, _)| !tree.children().contains_key(component))
                    .map(|(component, child)| (*component, child.clone()))
                    .collect();
                if !missing.is_empty() {
                    self.resolve(state, source, false)?;
                }
                for (component, child) in missing {
                    let tree = self.ids.component_tree(address, component, &child)?;
                    self.owner_tree_mut(state, &position)?
                        .insert(&source.path, component, tree)?;
                }
                if !shape.opaque {
                    self.owner_tree_mut(state, &position)?
                        .set_opaque(&source.path, false)?;
                }
                result.value = Some(position);
            }
            Operation::PruneSelections => {
                for owner in super::boundary::effective_owners(state) {
                    let mut paths = vec![];
                    collect_unused_selections(owner.tree(), &mut vec![], &mut paths);
                    for (path, component) in paths {
                        self.owner_tree_mut(state, &owner.position())?
                            .remove_component(&path, component)?;
                    }
                }
            }
            Operation::Compose {
                destination,
                ty,
                components,
            } => {
                self.destination(state, *destination)?;
                self.types
                    .get(*ty)
                    .ok_or(ValidationError::InvalidType(*ty))?;
                let mut sources = vec![];
                for (&component, region) in components {
                    if !region.path.is_empty() {
                        return Err(ValidationError::RootRequired);
                    }
                    let (position, tree) = self.resolve(state, region, false)?;
                    if sources.iter().any(
                        |(_, p, _): &(Component, OwnershipPosition, OwnershipTree)| {
                            p.address == position.address
                        },
                    ) {
                        return Err(ValidationError::OverlappingRegions);
                    }
                    sources.push((component, position, tree.clone()));
                }
                let tree = self.ids.compose(
                    *ty,
                    sources.iter().map(|(c, _, t)| (*c, t.clone())).collect(),
                )?;
                let action_tree = tree.clone();
                let position = self.insert_owner(state, *destination, tree)?;
                for (component, source, tree) in sources {
                    let mut field = position.clone();
                    field.path.push(component);
                    self.retarget_tree(state, &source, &field, &tree)?;
                    state
                        .materialize_stack(source.address)?
                        .remove(source.owner);
                    result.actions.push(self.action(
                        ActionKind::Move,
                        field,
                        Some(source),
                        &tree,
                    )?);
                }
                result.actions.push(self.action(
                    ActionKind::Create,
                    position.clone(),
                    None,
                    &action_tree,
                )?);
                result.value = Some(position);
            }
            Operation::Select {
                source,
                selection,
                shape,
            } => {
                self.ids.selection_origin(*selection).ok_or_else(|| {
                    ValidationError::ImplementationGap("unknown saved selection".into())
                })?;
                let (position, tree) = self.selection_parent(state, source)?;
                self.check_sibling_regions(tree, Component::Selected(*selection))?;
                let tree = self.ids.component_tree(
                    tree.address(),
                    Component::Selected(*selection),
                    shape,
                )?;
                self.owner_tree_mut(state, &position)?.insert(
                    &source.path,
                    Component::Selected(*selection),
                    tree.clone(),
                )?;
                let mut selected = position;
                selected.path.push(Component::Selected(*selection));
                result.actions.push(self.action(
                    ActionKind::SaveSelection,
                    selected.clone(),
                    None,
                    &tree,
                )?);
                result.value = Some(selected);
            }
            Operation::Restore { source } => {
                let (position, _) = self.resolve(state, source, false)?;
                self.restore(state, &position, &mut result.actions)?;
            }
            Operation::Destroy { source } | Operation::Finalize { source } => {
                if !source.path.is_empty() {
                    return Err(ValidationError::RootRequired);
                }
                let uninitialized = matches!(
                    self.position_state(state, source)?,
                    PositionState::Uninitialized | PositionState::PartiallyInitialized
                );
                let initializing = state
                    .lookup(source.label)
                    .and_then(|v| v.owners)
                    .and_then(|v| v.stack.active())
                    .filter(|o| o.label() == source.label)
                    .and_then(|o| o.tree().at(&source.path))
                    .is_some_and(OwnershipTree::is_initializing);
                let (position, tree) = if uninitialized || initializing {
                    let owner = state
                        .lookup(source.label)
                        .unwrap()
                        .owners
                        .unwrap()
                        .stack
                        .active()
                        .unwrap();
                    (owner.position(), owner.tree())
                } else {
                    self.resolve(state, source, false)?
                };
                if matches!(operation, Operation::Destroy { .. })
                    && matches!(tree.possession(), Possession::Temporary(_))
                {
                    return Err(ValidationError::ExistingObligation(position));
                }
                self.finalize(state, &position, &mut result.actions)?;
            }
            Operation::EnterScope(scope) => state.enter_scope(self.symbols, *scope)?,
            Operation::EnterEffectScope(scope) => state.enter_effect_scope(self.symbols, *scope)?,
        }
        Ok(result)
    }

    #[cfg(test)]
    fn retarget_children(
        &mut self,
        state: &mut PathState,
        from: &OwnershipPosition,
        to: &OwnershipPosition,
        tree: &OwnershipTree,
    ) -> Result<(), ValidationError> {
        for (&component, child) in tree.children() {
            let mut old = from.clone();
            old.path.push(component);
            let mut new = to.clone();
            new.path.push(component);
            self.retarget_tree(state, &old, &new, child)?;
        }
        Ok(())
    }

    // Rewrite incoming links to contained positions when a boundary rebases a
    // partial owner. Transferred snapshots may already designate a surviving
    // owner; only exact recorded links to the ending position change.
    #[cfg(test)]
    pub(super) fn retarget_live_children(
        &mut self,
        state: &mut PathState,
        from: &OwnershipPosition,
        to: &OwnershipPosition,
        tree: &OwnershipTree,
    ) -> Result<(), ValidationError> {
        fn visit(
            engine: &mut Engine<'_>,
            state: &mut PathState,
            from: &OwnershipPosition,
            to: &OwnershipPosition,
            tree: &OwnershipTree,
            suspended: bool,
        ) -> Result<(), ValidationError> {
            let suspended = suspended || tree.availability() == Availability::Transferred;
            for (&component, child) in tree.children() {
                let mut old = from.clone();
                old.path.push(component);
                let mut new = to.clone();
                new.path.push(component);
                if let Possession::Temporary(target) = child.possession() {
                    let root = engine.owner_tree_mut(state, &target.position)?;
                    if root
                        .at(&target.position.path)
                        .and_then(OwnershipTree::transfer)
                        == Some(&old)
                    {
                        root.mark_unavailable(&target.position.path, Some(new.clone()))?;
                    } else if !suspended && child.availability() != Availability::Transferred {
                        return Err(ValidationError::InvalidLink(target.position.clone()));
                    }
                }
                visit(engine, state, &old, &new, child, suspended)?;
            }
            Ok(())
        }
        visit(self, state, from, to, tree, false)
    }

    #[cfg(test)]
    pub(super) fn retarget_tree(
        &mut self,
        state: &mut PathState,
        from: &OwnershipPosition,
        to: &OwnershipPosition,
        tree: &OwnershipTree,
    ) -> Result<(), ValidationError> {
        if let Possession::Temporary(target) = tree.possession() {
            let root = self.owner_tree_mut(state, &target.position)?;
            let guard = &target.position.path;
            let node = root
                .at(guard)
                .ok_or_else(|| ValidationError::DanglingTarget(target.position.clone()))?;
            if node.transfer() != Some(from) {
                return Err(ValidationError::InvalidLink(target.position.clone()));
            }
            root.mark_unavailable(guard, Some(to.clone()))?;
        }
        self.retarget_children(state, from, to, tree)
    }

    #[cfg(test)]
    pub(super) fn restore(
        &mut self,
        state: &mut PathState,
        holder: &OwnershipPosition,
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        self.restore_selected(state, holder, actions, true)
    }
    #[cfg(test)]
    pub(super) fn restore_for_assignment(
        &mut self,
        state: &mut PathState,
        holder: &OwnershipPosition,
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        self.restore_selected(state, holder, actions, false)
    }
    #[cfg(test)]
    fn restore_selected(
        &mut self,
        state: &mut PathState,
        holder: &OwnershipPosition,
        actions: &mut Vec<Action>,
        prune: bool,
    ) -> Result<(), ValidationError> {
        let tree = state
            .position(holder)
            .ok_or_else(|| ValidationError::DanglingTarget(holder.clone()))?
            .clone();
        if tree.availability() != Availability::Available {
            return Err(ValidationError::InvalidLink(holder.clone()));
        }
        let Possession::Temporary(target) = tree.possession() else {
            return Err(ValidationError::NoRestitution(holder.clone()));
        };
        let target = target.position.clone();
        let predecessor = state
            .position(&target)
            .ok_or_else(|| ValidationError::DanglingTarget(target.clone()))?
            .clone();
        let expected = self.type_of(&predecessor)?;
        let actual = self.type_of(&tree)?;
        if expected != actual {
            return Err(ValidationError::TypeMismatch { expected, actual });
        }
        if state.position(&target).and_then(OwnershipTree::transfer) != Some(holder) {
            return Err(ValidationError::InvalidLink(target));
        }
        self.retarget_children(state, holder, &target, &tree)?;
        self.retarget_restitution_targets(state, holder, Some(&target))?;
        // Destination rebasing can also update a contained obligation whose
        // target is another component of this same ending owner.
        let mut replacement = state
            .position(holder)
            .ok_or_else(|| ValidationError::DanglingTarget(holder.clone()))?
            .clone();
        if prune && tree.is_read() {
            Self::prune_read_projections(&mut replacement, &predecessor)?;
        }
        replacement.set_possession(&[], predecessor.possession().clone())?;
        replacement.set_read(&[], predecessor.is_read())?;
        self.owner_tree_mut(state, &target)?
            .replace(&target.path, replacement)?;
        self.refresh_selection_guards_inner(state, &target, prune)?;
        if holder.path.is_empty() {
            state
                .materialize_stack(holder.address)?
                .remove(holder.owner);
        } else {
            self.owner_tree_mut(state, holder)?
                .mark_unavailable(&holder.path, None)?;
            self.owner_tree_mut(state, holder)?
                .set_initialization(&holder.path, Initialization::Ended)?;
        }
        actions.push(self.action(ActionKind::Restore, holder.clone(), Some(target), &tree)?);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn refresh_selection_guards(
        &self,
        state: &mut PathState,
        target: &OwnershipPosition,
    ) -> Result<(), ValidationError> {
        self.refresh_selection_guards_inner(state, target, true)
    }
    #[cfg(test)]
    fn refresh_selection_guards_inner(
        &self,
        state: &mut PathState,
        target: &OwnershipPosition,
        prune_views: bool,
    ) -> Result<(), ValidationError> {
        let root = self.owner_tree_mut(state, target)?;
        for index in (0..target.path.len()).rev() {
            if !matches!(
                target.path[index],
                Component::Selected(_) | Component::Element(_) | Component::Interval(..)
            ) {
                continue;
            }
            let path = &target.path[..index];
            root.at(path)
                .ok_or_else(|| ValidationError::DanglingTarget(target.clone()))?;
            {
                let prune: Vec<_> = root
                    .at(path)
                    .unwrap()
                    .children()
                    .iter()
                    .filter(|(c, n)| {
                        prune_views
                            && matches!(c, Component::Selected(_) | Component::Interval(..))
                            && n.is_free_view()
                    })
                    .map(|(c, _)| *c)
                    .collect();
                for component in prune {
                    root.remove_component(path, component)?;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn finalize(
        &mut self,
        state: &mut PathState,
        position: &OwnershipPosition,
        actions: &mut Vec<Action>,
    ) -> Result<(), ValidationError> {
        let tree = state
            .position(position)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
            .clone();
        if tree.initialization() == Initialization::Uninitialized || tree.is_initializing() {
            for (&component, child) in tree.children().iter().rev() {
                if child.initialization() == Initialization::Initialized
                    || child.position_state() == PositionState::PartiallyInitialized
                {
                    let mut selected = position.clone();
                    selected.path.push(component);
                    self.finalize(state, &selected, actions)?;
                }
            }
            actions.push(self.action(ActionKind::Release, position.clone(), None, &tree)?);
            if position.path.is_empty() {
                state
                    .materialize_stack(position.address)?
                    .remove(position.owner);
            } else {
                self.owner_tree_mut(state, position)?
                    .set_initialization(&position.path, Initialization::Ended)?;
            }
            return Ok(());
        }
        if tree.availability() != Availability::Available {
            return Err(ValidationError::InvalidLink(position.clone()));
        }
        if matches!(tree.possession(), Possession::Temporary(_)) {
            return self.restore(state, position, actions);
        }
        // Tracked appends are concrete ordinary children. An unrepresented
        // incoming prefix needs a separately bounded finalization range; never
        // apply a whole-sequence callback after finalizing those children.
        if tree
            .sequence_contents()
            .is_some_and(|c| c.incoming_elements() != Some(0))
        {
            return Err(ValidationError::ImplementationGap(
                "inserted sequence items require a saved incoming-prefix finalization range".into(),
            ));
        }
        if tree.is_opaque() {
            return self.finalize_recursive(state, position, &tree, actions);
        }
        actions.push(self.action(ActionKind::Clean, position.clone(), None, &tree)?);
        self.run_cleanup(state, position, actions)?;
        let mut tree = state
            .position(position)
            .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?
            .clone();
        if tree.availability() != Availability::Available {
            return Err(ValidationError::InvalidLink(position.clone()));
        }
        if matches!(
            self.types.get(self.type_of(&tree)?),
            Some(Type::Enum { .. })
        ) {
            let alternatives = self.variant_tags(&tree)?;
            if alternatives.len() > 1 {
                if let Some(choice) = self.cleanup.as_mut() {
                    let selected = choice.choose(alternatives.len())?;
                    let tag = *alternatives.iter().nth(selected).unwrap();
                    // Compose the existing restriction primitive with boundary
                    // exploration. Child callbacks acquire only an active payload.
                    let owner = super::boundary::effective_owners(state)
                        .into_iter()
                        .find(|o| o.id() == position.owner)
                        .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
                    let source = Region {
                        label: owner.label(),
                        path: position.path.clone(),
                    };
                    actions.extend(
                        self.apply(
                            state,
                            &Operation::RestrictAlternatives {
                                source,
                                allowed: [tag].into(),
                            },
                        )?
                        .actions,
                    );
                    tree = state.position(position).unwrap().clone();
                }
            }
        }
        let sequence = matches!(
            self.types.get(self.type_of(&tree)?),
            Some(Type::Sequence(_))
        );
        if sequence {
            let views: Vec<_> = tree
                .children()
                .iter()
                .filter(|(component, child)| {
                    matches!(component, Component::Selected(_) | Component::Interval(..))
                        && child.is_free_view()
                })
                .map(|(&component, _)| component)
                .collect();
            for view in views {
                self.owner_tree_mut(state, position)?
                    .remove_component(&position.path, view)?;
            }
            tree = state.position(position).unwrap().clone();
            if tree.children().keys().any(|component| {
                matches!(component, Component::Selected(_) | Component::Interval(..))
            }) {
                return Err(ValidationError::ImplementationGap(
                    "projected sequence items require a saved prefix finalization partition".into(),
                ));
            }
        }
        let children: Vec<_> = if let Some(contents) = tree.sequence_contents() {
            let mut children: Vec<_> = contents
                .inserted()
                .iter()
                .map(|entry| entry.component)
                .collect();
            children.extend(tree.children().keys().filter(|c| {
                !contents
                    .inserted()
                    .iter()
                    .any(|entry| entry.component == **c)
            }));
            children
        } else {
            tree.children().keys().copied().collect()
        };
        for component in children.into_iter().rev() {
            if let Component::Alternative(tag, _) = component {
                if tree
                    .alternatives()
                    .is_some_and(|allowed| !allowed.contains(&tag))
                {
                    continue;
                }
            }
            let mut child = position.clone();
            child.path.push(component);
            self.finalize(state, &child, actions)?;
        }
        if let Some(Type::Sequence(element)) = self.types.get(self.type_of(&tree)?)
            && tree.sequence_contents().is_none()
        {
            let finalizer = self
                .cleanup
                .as_ref()
                .and_then(|c| c.effects.finalizer(*element));
            if finalizer.is_none()
                && !matches!(
                    self.types.get(*element),
                    Some(Type::Builtin(_) | Type::NativeAddress | Type::Unit)
                )
            {
                return Err(super::lowering::gap(
                    "sequence elements require a saved finalization contract",
                ));
            }
            if tree.initialized_elements() != Some(0) && finalizer.is_some_and(|f| f.mutates) {
                let owner = super::boundary::effective_owners(state)
                    .into_iter()
                    .find(|o| o.id() == position.owner)
                    .ok_or_else(|| ValidationError::DanglingTarget(position.clone()))?;
                if self.effective_read(owner.tree(), &position.path)? {
                    return Err(ValidationError::ReadOnly(Region {
                        label: owner.label(),
                        path: position.path.clone(),
                    }));
                }
            }
            actions.push(self.action(
                ActionKind::FinalizeElements,
                position.clone(),
                None,
                &tree,
            )?);
        }
        actions.push(self.action(ActionKind::Destroy, position.clone(), None, &tree)?);
        if position.path.is_empty() {
            state
                .materialize_stack(position.address)?
                .remove(position.owner);
        } else {
            self.owner_tree_mut(state, position)?
                .mark_unavailable(&position.path, None)?;
            self.owner_tree_mut(state, position)?
                .set_initialization(&position.path, Initialization::Ended)?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub(super) fn variant_tags(
        &self,
        tree: &OwnershipTree,
    ) -> Result<BTreeSet<SymbolId>, ValidationError> {
        if let Some(tags) = tree.alternatives() {
            return Ok(tags.clone());
        }
        self.declared_variant_tags(self.type_of(tree)?)
    }

    pub(super) fn declared_variant_tags(
        &self,
        ty: TypeId,
    ) -> Result<BTreeSet<SymbolId>, ValidationError> {
        let Some(Type::Enum { symbol, .. }) = self.types.get(ty) else {
            return Err(ValidationError::ImplementationGap(
                "alternative constraint requires a semantic sum type".into(),
            ));
        };
        let namespace = self
            .symbols
            .symbol(*symbol)
            .and_then(|s| s.member_scope)
            .ok_or_else(|| {
                ValidationError::ImplementationGap("missing alternative namespace".into())
            })?;
        Ok(self
            .symbols
            .scope(namespace)
            .unwrap()
            .symbols()
            .iter()
            .copied()
            .filter(|s| self.symbols.symbol(*s).unwrap().kind == SymbolKind::Variant)
            .collect())
    }
}

pub(super) fn shape_types(shape: &ValueShape) -> Vec<TypeId> {
    let mut result = vec![shape.ty];
    for child in shape.children.values() {
        result.extend(shape_types(child));
    }
    result
}

#[cfg(test)]
fn collect_unused_selections(
    tree: &OwnershipTree,
    path: &mut Vec<Component>,
    out: &mut Vec<(Vec<Component>, Component)>,
) {
    for (&component, child) in tree.children() {
        if matches!(component, Component::Selected(_) | Component::Interval(..))
            && child.availability() == Availability::Available
            && child
                .nodes()
                .all(|node| matches!(node.possession(), Possession::Definitive))
        {
            out.push((path.clone(), component));
        } else {
            path.push(component);
            collect_unused_selections(child, path, out);
            path.pop();
        }
    }
}
