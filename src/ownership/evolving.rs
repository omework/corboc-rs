//! One evolving scope-local object. These are state operations, not another
//! implementation of type, exclusivity, integrity or finalization invariants.
mod access;
mod assignment;
mod binding;
mod boundary;
mod callable;
mod cancellation;
mod composition;
mod continuation;
mod creation;
mod declared_returns;
mod ending_instruction;
mod evaluated;
mod exit_index;
use exit_index::{FrameIndex, LinkIndex, LinkRole};
mod field_ownership;
mod finalization;
mod initialization;
mod instruction_cursor;
mod instructions;
mod live_returns;
mod loop_state;
pub(in crate::ownership) use loop_state::{LoopOwnershipState, LoopStateError};
mod local_evolution;
mod movement;
mod memberships;
mod mutations;
mod operands;
mod operation;
mod origins;
mod position_queries;
mod projections;
mod publication;
#[cfg(test)]
mod publication_oracle;
mod regions;
mod restoration;
mod scalar;
mod scoped;
mod sequences;
mod settlement;
mod signature_effects;
mod partial_returns;
mod structure;
#[cfg(test)]
mod transitions_tests;
mod unpack;
mod values;
use super::*;
use crate::{ast::ScopeId, symbol::SymbolTable};
pub use assignment::{AssignmentEvent, EvolvingAssignment};
pub use callable::{EvolvingBodyEntry, EvolvingCallEntry, EvolvingCallReturn};
pub use cancellation::{CancellationEvent, EvolvingCancellation};
pub use creation::{EvolvingAction, EvolvingTransition};
pub use declared_returns::{DeclaredReturnChoice, DeclaredReturnChoices};
pub use ending_instruction::{EndingInstructionEvent, EvolvingEndingInstruction};
pub use evaluated::EvaluatedReceiver;
pub use finalization::{EvolvingFinalization, FinalizationEvent};
pub use instruction_cursor::{EvolvingInstruction, InstructionEvent, InstructionRequest};
pub use operation::{EvolvingOperation, OperationEvent};
pub use publication::{
    BindingState, BoundaryEquation, BoundaryRelation, EvolvingResourceProof, EvolvingResourcePublisher,
    GuardedResourcePoint, ResourceCondition, SavedPredecessor, SavedResourceValue, SavedScope,
    SavedSlotPhase, SavedSlotValue,
};
pub use sequences::{EvolvingInsertion, InsertionEvent};
pub use settlement::{EvolvingSettlement, SettlementEvent};
use std::collections::{HashMap, HashSet};
pub use structure::{StructuralField, StructuralValue};
pub use unpack::{EvolvingUnpack, UnpackEvent};
pub use values::{ValuePredicateOrigin, ValuePredicateSource, ValueTest};

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StackRegion {
    pub address: AddressId,
    pub path: Vec<Component>,
}
impl StackRegion {
    pub fn whole(address: AddressId) -> Self {
        Self {
            address,
            path: vec![],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EncounteredBinding {
    Position {
        position: OwnershipPosition,
        region: StackRegion,
    },
    Ended,
    Consumed,
    Absent,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotValue {
    Owned(LabelId),
    Constant(ConstantValue),
    Vacant,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvolvingPositionFacts {
    pub initialization: ConditionalFact<Initialization>,
    pub initializing: GuardId,
    pub read: GuardId,
    pub bounds: ConditionalFact<PositionBounds>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstructionCursor {
    pub block: BlockId,
    pub instruction: usize,
}
/// Committed dirty keys for proof publication. These contain no previous
/// values, stack roots or environment from which to restore an instruction.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ResourceChange {
    OwnerOrigin(OwnerId),
    Binding(LabelId),
    Slot(SlotId),
    Projection(crate::ast::NodeId),
    Receiver(crate::ast::NodeId),
    Stack(StackRegion),
    Position(OwnershipPosition),
    Structural(OwnershipPosition, StructuralField),
    BooleanValue(AddressId),
    ConstantValue(ConstantValue),
    EnumValue(AddressId),
    EnumTag(AddressId, crate::symbol::SymbolId),
    ValuePredicate(GuardId),
    Activation(ActivationId),
    CurrentScope,
}
#[derive(Clone, Debug)]
struct Continuation {
    cursor: InstructionCursor,
    guard: GuardId,
}
#[derive(Clone, Debug)]
struct ScopeLedger {
    index: FrameIndex,
    scope: ScopeId,
    activation: ActivationId,
    call_boundary: bool,
    continuation: Option<Continuation>,
    settled: GuardId,
    resuming: GuardId,
    exports: HashMap<LabelId, GuardId>,
    slot_exports: HashMap<SlotId, GuardId>,
    bindings: HashMap<LabelId, ConditionalFact<EncounteredBinding>>,
    slots: HashMap<SlotId, ConditionalFact<SlotValue>>,
    projections: HashMap<crate::ast::NodeId, ConditionalFact<Option<Component>>>,
    receivers: HashMap<crate::ast::NodeId, EvaluatedReceiver>,
    stacks: HashMap<StackRegion, StackId>,
    positions: HashMap<OwnershipPosition, EvolvingPositionFacts>,
    structure: structure::StructuralFacts,
    // Node aliases are local to the active invocation, just like value slots.
    mutation_sites: HashMap<crate::ast::NodeId, mutations::MutationSite>,
}

/// A primitive transaction retains only the fields it edits. These records are
/// temporary rollback data; they are discarded at commit, never proof snapshots.
#[derive(Debug)]
enum Edit {
    BooleanValue(AddressId, Option<ConditionalFact<Option<GuardId>>>),
    ConstantBoolean(ConstantValue, Option<GuardId>),
    EnumCovered(AddressId, Option<GuardId>),
    EnumTag((AddressId, crate::symbol::SymbolId), Option<GuardId>),
    ValuePredicateBirth(usize),
    OwnerOrigin(OwnerId, Option<ActivationId>),
    Binding(usize, LabelId, Option<ConditionalFact<EncounteredBinding>>),
    Slot(usize, SlotId, Option<ConditionalFact<SlotValue>>),
    Projection(
        usize,
        crate::ast::NodeId,
        Option<ConditionalFact<Option<Component>>>,
    ),
    Receiver(usize, crate::ast::NodeId, Option<EvaluatedReceiver>),
    Stack(usize, StackRegion, Option<StackId>),
    Position(usize, OwnershipPosition, Option<EvolvingPositionFacts>),
    Structural(
        usize,
        structure::StructuralKey,
        Option<ConditionalFact<StructuralValue>>,
    ),
    Reachable(GuardId),
    Cursor(InstructionCursor),
}
/// Settlement records control-flow completion, separate from ownership checks.
/// The common finalizer must have settled every position on returning guards.
/// A nonreturning callback has no exit; its still-live storage is not destroyed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopeSettlement {
    Pending {
        remaining: GuardId,
    },
    Complete {
        resume: GuardId,
        terminated: GuardId,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvolvingError {
    Guard(GuardError),
    Stack(StackError),
    State(StateError),
    UnknownLabel(LabelId),
    InvalidSlot(SlotId),
    LocalStillLive(LabelId),
    RootExit,
    ForeignScope,
    ScopeChangeDuringPrimitive,
    UnsettledScopePaths,
    InvalidStructuralField,
    UncommittedPrimitive,
}
impl From<GuardError> for EvolvingError {
    fn from(e: GuardError) -> Self {
        Self::Guard(e)
    }
}
impl From<StackError> for EvolvingError {
    fn from(e: StackError) -> Self {
        Self::Stack(e)
    }
}
impl From<StateError> for EvolvingError {
    fn from(e: StateError) -> Self {
        Self::State(e)
    }
}

/// Deliberately not Clone. Parents are retained only as suspended scope frames;
/// ordinary updates replace affected fields/root handles in this object.
#[derive(Debug)]
pub struct EvolvingScopeState {
    /// Monotonic fast path. Once enabled the guarded fields themselves
    /// decide whether any limit actually applies, including after rollback.
    has_limits: bool,
    pub guards: GuardArena,
    pub stacks: ConditionalStacks<OwnershipPosition>,
    reachable: GuardId,
    cursor: InstructionCursor,
    frames: Vec<ScopeLedger>,
    next_activation: usize,
    edits: Vec<Edit>,
    transaction_depth: usize,
    // Immutable creation provenance, separate from current liveness/possession.
    owner_origins: HashMap<OwnerId, ActivationId>,
    by_activation: HashMap<ActivationId, HashSet<OwnerId>>,
    links: LinkIndex,
    boolean_values: HashMap<AddressId, ConditionalFact<Option<GuardId>>>,
    constant_booleans: HashMap<ConstantValue, GuardId>,
    value_predicates: Vec<ValuePredicateOrigin>,
    enum_covered: HashMap<AddressId, GuardId>,
    enum_tags: HashMap<(AddressId, crate::symbol::SymbolId), GuardId>,
    changed: std::collections::BTreeSet<ResourceChange>,
    record_resources: bool,
    mutation_scopes: HashMap<crate::ast::NodeId, ScopeId>,
}
// The only full working-context copy here is the explicitly authorized
// suspension/cancellation branch. Never use this for ordinary instructions.
struct SuspendedContext {
    links: LinkIndex,
    frames: Vec<ScopeLedger>,
    reachable: GuardId,
    cursor: InstructionCursor,
    booleans: HashMap<AddressId, ConditionalFact<Option<GuardId>>>,
    enum_covered: HashMap<AddressId, GuardId>,
    enum_tags: HashMap<(AddressId, crate::symbol::SymbolId), GuardId>,
    changed: std::collections::BTreeSet<ResourceChange>,
}
impl EvolvingScopeState {
    pub fn new(symbols: &SymbolTable) -> Self {
        let guards = GuardArena::new();
        let stacks = ConditionalStacks::new(&guards);
        let reachable = guards.truth();
        let none = guards.falsehood();
        Self {
            guards,
            stacks,
            reachable,
            has_limits: false,
            cursor: InstructionCursor {
                block: BlockId(0),
                instruction: 0,
            },
            frames: vec![ScopeLedger {
                index: FrameIndex::default(),
                scope: symbols.root_scope(),
                activation: ActivationId::from_index(0),
                call_boundary: true,
                continuation: None,
                settled: none,
                resuming: none,
                exports: HashMap::new(),
                slot_exports: HashMap::new(),
                bindings: HashMap::new(),
                slots: HashMap::new(),
                projections: HashMap::new(),
                receivers: HashMap::new(),
                stacks: HashMap::new(),
                positions: HashMap::new(),
                structure: HashMap::new(),
                mutation_sites: HashMap::new(),
            }],
            next_activation: 1,
            edits: vec![],
            transaction_depth: 0,
            owner_origins: HashMap::new(),
            by_activation: HashMap::new(),
            links: LinkIndex::default(),
            boolean_values: HashMap::new(),
            constant_booleans: HashMap::new(),
            value_predicates: vec![],
            enum_covered: HashMap::new(),
            enum_tags: HashMap::new(),
            changed: [
                ResourceChange::CurrentScope,
                ResourceChange::Activation(ActivationId::from_index(0)),
            ]
            .into(),
            mutation_scopes: HashMap::new(),
            record_resources: true,
        }
    }
    /// State-only ownership validation. The invariant engine and transactional
    /// rollback are unchanged; there is no dirty-resource/proof subscriber.
    pub fn for_mutations(symbols: &SymbolTable) -> Self {
        let mut state = Self::new(symbols);
        state.record_resources = false;
        state.changed.clear();
        state
    }
    pub(in crate::ownership) fn stop_resource_recording(&mut self) {
        self.record_resources = false;
        self.changed.clear();
    }
    /// Analyze cancellation at a real suspension, then resume the unchanged
    /// running context. Arena/provenance IDs remain append-only so all saved
    /// cancellation witnesses keep distinct, valid identities. No instruction
    /// snapshot is retained in the resulting proof.
    pub(super) fn suspension_context<T>(
        &mut self,
        analyze: impl FnOnce(&mut Self) -> Result<T, ValidationError>,
    ) -> Result<T, ValidationError> {
        if self.transaction_depth != 0 {
            return Err(ValidationError::ImplementationGap(
                "suspension context inside a primitive transaction".into(),
            ));
        }
        let saved = SuspendedContext {
            links: self.links.clone(),
            frames: self.frames.clone(),
            reachable: self.reachable,
            cursor: self.cursor.clone(),
            booleans: self.boolean_values.clone(),
            enum_covered: self.enum_covered.clone(),
            enum_tags: self.enum_tags.clone(),
            changed: self.changed.clone(),
        };
        let result = (|| {
            // A suspension is reached only under its current guard. Other pending
            // arms belong to the running scheduler, not this cancellation proof.
            for frame in &mut self.frames {
                if let Some(continuation) = &mut frame.continuation {
                    continuation.guard = self
                        .guards
                        .and(continuation.guard, self.reachable)
                        .map_err(access::guard_error)?;
                }
                frame.settled = self
                    .guards
                    .and(frame.settled, self.reachable)
                    .map_err(access::guard_error)?;
                frame.resuming = self
                    .guards
                    .and(frame.resuming, self.reachable)
                    .map_err(access::guard_error)?;
            }
            if self.record_resources {
                self.changed.insert(ResourceChange::CurrentScope);
                self.changed.extend(
                    self.frames
                        .iter()
                        .map(|frame| ResourceChange::Activation(frame.activation)),
                );
            }
            analyze(self)
        })();
        // A cancellation publisher may have drained its dirty set repeatedly.
        // Collect the context switch's resource keys before dropping either
        // context; saved proof rows never contain these current maps.
        let mut restored = std::collections::BTreeSet::new();
        if self.record_resources {
            for frame in self.frames.iter().chain(&saved.frames) {
                restored.insert(ResourceChange::Activation(frame.activation));
                restored.extend(frame.bindings.keys().copied().map(ResourceChange::Binding));
                restored.extend(frame.slots.keys().copied().map(ResourceChange::Slot));
                restored.extend(
                    frame
                        .projections
                        .keys()
                        .copied()
                        .map(ResourceChange::Projection),
                );
                restored.extend(
                    frame
                        .receivers
                        .keys()
                        .copied()
                        .map(ResourceChange::Receiver),
                );
                restored.extend(frame.stacks.keys().cloned().map(ResourceChange::Stack));
                restored.extend(
                    frame
                        .positions
                        .keys()
                        .cloned()
                        .map(ResourceChange::Position),
                );
                for (position, fields) in &frame.structure {
                    restored.extend(
                        fields
                            .keys()
                            .cloned()
                            .map(|field| ResourceChange::Structural(position.clone(), field)),
                    );
                }
            }
            restored.extend(
                self.boolean_values
                    .keys()
                    .chain(saved.booleans.keys())
                    .copied()
                    .map(ResourceChange::BooleanValue),
            );
            restored.extend(
                self.enum_covered
                    .keys()
                    .chain(saved.enum_covered.keys())
                    .copied()
                    .map(ResourceChange::EnumValue),
            );
            restored.extend(
                self.enum_tags
                    .keys()
                    .chain(saved.enum_tags.keys())
                    .map(|&(address, tag)| ResourceChange::EnumTag(address, tag)),
            );
        }
        self.frames = saved.frames;
        self.links = saved.links;
        self.reachable = saved.reachable;
        self.cursor = saved.cursor;
        self.boolean_values = saved.booleans;
        self.enum_covered = saved.enum_covered;
        self.enum_tags = saved.enum_tags;
        // Both cancelled and restored operands must be published under their
        // own contexts. Dirty keys contain no old environments or stack roots.
        if self.record_resources {
            self.changed.extend(saved.changed);
            self.changed.extend(restored);
            self.changed.insert(ResourceChange::CurrentScope);
            for frame in &self.frames {
                self.changed
                    .insert(ResourceChange::Activation(frame.activation));
            }
        }
        result
    }
    pub fn reachable(&self) -> GuardId {
        self.reachable
    }
    pub fn set_reachable(&mut self, guard: GuardId) -> Result<(), EvolvingError> {
        self.guards.is_true(guard)?;
        if self.transaction_depth > 0 {
            self.edits.push(Edit::Reachable(self.reachable));
        }
        self.reachable = guard;
        Ok(())
    }
    pub fn cursor(&self) -> &InstructionCursor {
        &self.cursor
    }
    pub fn set_cursor(&mut self, cursor: InstructionCursor) {
        if self.transaction_depth > 0 {
            self.edits.push(Edit::Cursor(self.cursor.clone()));
        }
        self.cursor = cursor;
    }
    /// Compose common primitive edits atomically without cloning a scope, map,
    /// frame vector or complete fact graph. Arena nodes are immutable and may
    /// remain interned after rollback; no rolled-back field points to them.
    pub fn transaction<T, E>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let start = self.edits.len();
        self.transaction_depth += 1;
        let result = operation(self);
        self.transaction_depth -= 1;
        if result.is_err() {
            while self.edits.len() > start {
                match self.edits.pop().unwrap() {
                    Edit::BooleanValue(address, old) => {
                        replace_entry(&mut self.boolean_values, address, old);
                    }
                    Edit::ConstantBoolean(value, old) => {
                        replace_entry(&mut self.constant_booleans, value, old);
                    }
                    Edit::EnumCovered(address, old) => {
                        replace_entry(&mut self.enum_covered, address, old);
                    }
                    Edit::EnumTag(key, old) => {
                        replace_entry(&mut self.enum_tags, key, old);
                    }
                    Edit::ValuePredicateBirth(length) => self.value_predicates.truncate(length),
                    Edit::OwnerOrigin(owner, old) => {
                        let activation = self.owner_origins[&owner];
                        let owners = self.by_activation.get_mut(&activation).unwrap();
                        owners.remove(&owner);
                        if owners.is_empty() {
                            self.by_activation.remove(&activation);
                        }
                        if let Some(previous) = old {
                            self.by_activation
                                .entry(previous)
                                .or_default()
                                .insert(owner);
                        }
                        replace_entry(&mut self.owner_origins, owner, old);
                    }
                    Edit::Binding(frame, label, old) => {
                        self.frames[frame].write_binding(label, old);
                    }
                    Edit::Slot(frame, slot, old) => {
                        replace_entry(&mut self.frames[frame].slots, slot, old);
                    }
                    Edit::Projection(frame, node, old) => {
                        replace_entry(&mut self.frames[frame].projections, node, old);
                    }
                    Edit::Receiver(frame, node, old) => {
                        replace_entry(&mut self.frames[frame].receivers, node, old);
                    }
                    Edit::Stack(frame, region, old) => {
                        let replaced = self.stack(&region);
                        replace_entry(&mut self.frames[frame].stacks, region.clone(), old);
                        self.index_stack(&region, replaced);
                    }
                    Edit::Position(frame, position, old) => {
                        replace_entry(&mut self.frames[frame].positions, position, old);
                    }
                    Edit::Structural(frame, key, old) => {
                        self.frames[frame]
                            .index
                            .track_child(&key.0, &key.1, old.as_ref());
                        let region = key.1 == StructuralField::Region;
                        let fields = self.frames[frame].structure.get_mut(&key.0).unwrap();
                        replace_entry(fields, key.1, old);
                        if fields.is_empty() {
                            self.frames[frame].structure.remove(&key.0);
                        }
                        if region {
                            self.links.invalidate(key.0.owner);
                        }
                    }
                    Edit::Reachable(old) => self.reachable = old,
                    Edit::Cursor(old) => self.cursor = old,
                }
            }
        }
        if self.transaction_depth == 0 {
            for edit in std::mem::take(&mut self.edits) {
                self.mark_committed_edit(&edit);
            }
        }
        result
    }
    pub fn parent_activation(&self) -> Option<ActivationId> {
        self.frames
            .len()
            .checked_sub(2)
            .map(|index| self.frames[index].activation)
    }
    pub fn call_activation(&self) -> ActivationId {
        self.frames
            .iter()
            .rev()
            .find(|frame| frame.call_boundary)
            .unwrap()
            .activation
    }
    pub fn in_call_scope(&self) -> bool {
        self.frames.len() > 1 && self.frames.last().unwrap().call_boundary
    }
    pub fn scope(&self) -> ScopeId {
        self.frames.last().unwrap().scope
    }
    /// Drain committed keys once at a proof boundary. A subscriber must publish
    /// resolved lifetime/effect operands, never these current stack roots.
    pub fn take_changed_resources(
        &mut self,
    ) -> Result<std::collections::BTreeSet<ResourceChange>, EvolvingError> {
        if self.transaction_depth != 0 {
            return Err(EvolvingError::UncommittedPrimitive);
        }
        Ok(std::mem::take(&mut self.changed))
    }
    fn note_edit(&mut self, edit: Edit) {
        if self.transaction_depth > 0 {
            self.edits.push(edit);
        } else {
            self.mark_committed_edit(&edit);
        }
    }
    fn mark_committed_edit(&mut self, edit: &Edit) {
        if !self.record_resources {
            return;
        }
        let key = match edit {
            Edit::OwnerOrigin(owner, _) => ResourceChange::OwnerOrigin(*owner),
            Edit::Binding(_, label, _) => ResourceChange::Binding(*label),
            Edit::Slot(_, slot, _) => ResourceChange::Slot(*slot),
            Edit::Projection(_, node, _) => ResourceChange::Projection(*node),
            Edit::Receiver(_, node, _) => ResourceChange::Receiver(*node),
            Edit::Stack(_, region, _) => ResourceChange::Stack(region.clone()),
            Edit::Position(_, position, _) => ResourceChange::Position(position.clone()),
            Edit::Structural(_, (position, field), _) => {
                ResourceChange::Structural(position.clone(), field.clone())
            }
            Edit::BooleanValue(address, _) => ResourceChange::BooleanValue(*address),
            Edit::ConstantBoolean(value, _) => ResourceChange::ConstantValue(*value),
            Edit::EnumCovered(address, _) => ResourceChange::EnumValue(*address),
            Edit::EnumTag((address, tag), _) => ResourceChange::EnumTag(*address, *tag),
            Edit::ValuePredicateBirth(index) => {
                ResourceChange::ValuePredicate(self.value_predicates[*index].condition)
            }
            Edit::Reachable(_) | Edit::Cursor(_) => return,
        };
        self.changed.insert(key);
    }
    pub fn activation(&self) -> ActivationId {
        self.frames.last().unwrap().activation
    }
    pub fn owner_activation(&self, owner: OwnerId) -> Option<ActivationId> {
        self.owner_origins.get(&owner).copied()
    }
    /// Creator activation validity is independent of whether the owner is the
    /// selected top. A partially settled scope is alive only on its open guard.
    pub fn owner_live_when(&mut self, owner: OwnerId) -> Result<GuardId, EvolvingError> {
        let Some(activation) = self.owner_activation(owner) else {
            return Ok(self.guards.falsehood());
        };
        self.activation_live_when(activation)
    }
    pub(super) fn scope_for_activation(&self, activation: ActivationId) -> Option<ScopeId> {
        self.frames
            .iter()
            .find(|frame| frame.activation == activation)
            .map(|frame| frame.scope)
    }
    pub(super) fn activation_live_when(
        &mut self,
        activation: ActivationId,
    ) -> Result<GuardId, EvolvingError> {
        let Some(frame) = self
            .frames
            .iter()
            .find(|frame| frame.activation == activation)
        else {
            return Ok(self.guards.falsehood());
        };
        let entry = frame
            .continuation
            .as_ref()
            .map(|c| c.guard)
            .unwrap_or(self.guards.truth());
        let open = self.guards.not(frame.settled)?;
        Ok(self.guards.and(entry, open)?)
    }
    pub(super) fn register_owner_origin(
        &mut self,
        owner: OwnerId,
        activation: ActivationId,
    ) -> Result<(), EvolvingError> {
        if let Some(old) = self.owner_activation(owner) {
            return if old == activation {
                Ok(())
            } else {
                Err(EvolvingError::ForeignScope)
            };
        }
        self.by_activation
            .entry(activation)
            .or_default()
            .insert(owner);
        let old = self.owner_origins.insert(owner, activation);
        self.note_edit(Edit::OwnerOrigin(owner, old));
        Ok(())
    }
    pub fn suspended_parents(&self) -> usize {
        self.frames.len() - 1
    }
    pub fn encountered_here(&self) -> usize {
        self.frames.last().unwrap().bindings.len()
    }
    #[cfg(test)]
    pub(super) fn encountered_labels(&self) -> Vec<LabelId> {
        self.frames
            .iter()
            .flat_map(|frame| frame.bindings.keys().copied())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub fn binding(&self, label: LabelId) -> Option<&ConditionalFact<EncounteredBinding>> {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| frame.bindings.get(&label))
    }
    pub fn stack(&self, region: &StackRegion) -> Option<StackId> {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| frame.stacks.get(region).copied())
    }
    #[cfg(test)]
    pub(super) fn stack_regions(&self) -> Vec<StackRegion> {
        self.frames
            .iter()
            .flat_map(|frame| frame.stacks.keys().cloned())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub fn position(&self, position: &OwnershipPosition) -> Option<&EvolvingPositionFacts> {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| frame.positions.get(position))
    }
    pub fn slot(&self, slot: SlotId) -> Option<&ConditionalFact<SlotValue>> {
        for frame in self.frames.iter().rev() {
            if let Some(value) = frame.slots.get(&slot) {
                return Some(value);
            }
            if frame.call_boundary {
                break;
            }
        }
        None
    }
    pub fn declare(
        &mut self,
        label: LabelId,
        binding: ConditionalFact<EncounteredBinding>,
    ) -> Result<(), EvolvingError> {
        let old = self
            .binding(label)
            .cloned()
            .unwrap_or_else(|| ConditionalFact::known(EncounteredBinding::Absent));
        let declared = old.predicate(&mut self.guards, |binding| {
            *binding != EncounteredBinding::Absent
        })?;
        let overlap = self.guards.and(self.reachable, declared)?;
        if !self.guards.is_false(overlap)? {
            return Err(StateError::LabelAlreadyBound(label).into());
        }
        let value = ConditionalFact::select(&self.guards, self.reachable, &binding, &old)?;
        self.put_binding(label, value);
        Ok(())
    }
    pub fn update_binding(
        &mut self,
        label: LabelId,
        binding: ConditionalFact<EncounteredBinding>,
    ) -> Result<(), EvolvingError> {
        let old = self
            .binding(label)
            .ok_or(EvolvingError::UnknownLabel(label))?;
        let value = ConditionalFact::select(&self.guards, self.reachable, &binding, old)?;
        self.put_binding(label, value);
        Ok(())
    }
    /// Rehome is already validated by the movement primitive. Make its
    /// receiving binding part of the destination activation's ledger as well
    /// as the current overlay, so a newly named inherited-slot replacement is
    /// not mistaken for an unexported child local at settlement.
    fn rehome_binding(
        &mut self,
        label: LabelId,
        binding: ConditionalFact<EncounteredBinding>,
        activation: ActivationId,
    ) -> Result<(), EvolvingError> {
        let target = self
            .frames
            .iter()
            .position(|frame| frame.activation == activation)
            .ok_or(EvolvingError::ForeignScope)?;
        self.update_binding(label, binding.clone())?;
        if target + 1 != self.frames.len() {
            let old = self.frames[target]
                .bindings
                .get(&label)
                .cloned()
                .unwrap_or_else(|| ConditionalFact::known(EncounteredBinding::Absent));
            let value = ConditionalFact::select(&self.guards, self.reachable, &binding, &old)?;
            let previous = self.frames[target].write_binding(label, Some(value));
            self.note_edit(Edit::Binding(target, label, previous));
        }
        Ok(())
    }
    fn put_binding(&mut self, label: LabelId, value: ConditionalFact<EncounteredBinding>) {
        let index = self.frames.len() - 1;
        let old = self.frames[index].write_binding(label, Some(value));
        self.note_edit(Edit::Binding(index, label, old));
    }
    pub fn bind_slot(&mut self, slot: SlotId, label: Option<LabelId>) -> Result<(), EvolvingError> {
        self.bind_slot_value(
            slot,
            label.map(SlotValue::Owned).unwrap_or(SlotValue::Vacant),
        )
    }
    fn bind_slot_value(&mut self, slot: SlotId, value: SlotValue) -> Result<(), EvolvingError> {
        if let SlotValue::Owned(label) = &value {
            if self.binding(*label).is_none() {
                return Err(EvolvingError::UnknownLabel(*label));
            }
        }
        let fallback = ConditionalFact::known(SlotValue::Vacant);
        let old = self.slot(slot).unwrap_or(&fallback);
        let value = ConditionalFact::select(
            &self.guards,
            self.reachable,
            &ConditionalFact::known(value),
            old,
        )?;
        let index = self.frames.len() - 1;
        let old = self.frames[index].slots.insert(slot, value);
        self.note_edit(Edit::Slot(index, slot, old));
        Ok(())
    }
    pub fn update_stack(
        &mut self,
        region: StackRegion,
        value: StackId,
    ) -> Result<(), EvolvingError> {
        let previous = self.stack(&region).unwrap_or(self.stacks.empty());
        let value = self
            .stacks
            .select(&self.guards, self.reachable, value, previous)?;
        let index = self.frames.len() - 1;
        let old = self.frames[index].stacks.insert(region.clone(), value);
        self.index_stack(&region, Some(previous));
        self.note_edit(Edit::Stack(index, region, old));
        Ok(())
    }
    pub fn update_position(
        &mut self,
        position: OwnershipPosition,
        value: EvolvingPositionFacts,
    ) -> Result<(), EvolvingError> {
        // Missing is not eligible uninitialized storage. It is absent outside
        // the operation's reachable guard, represented by Ended there.
        let absent = EvolvingPositionFacts {
            initialization: ConditionalFact::known(Initialization::Ended),
            initializing: self.guards.falsehood(),
            read: self.guards.falsehood(),
            bounds: value.bounds.clone(),
        };
        let old = self.position(&position).unwrap_or(&absent).clone();
        let initialization = ConditionalFact::select(
            &self.guards,
            self.reachable,
            &value.initialization,
            &old.initialization,
        )?;
        let bounds =
            ConditionalFact::select(&self.guards, self.reachable, &value.bounds, &old.bounds)?;
        let initializing =
            self.guards
                .select(self.reachable, value.initializing, old.initializing)?;
        let read = self.guards.select(self.reachable, value.read, old.read)?;
        let index = self.frames.len() - 1;
        let old = self.frames[index].positions.insert(
            position.clone(),
            EvolvingPositionFacts {
                initialization,
                initializing,
                read,
                bounds,
            },
        );
        self.note_edit(Edit::Position(index, position, old));
        Ok(())
    }
    pub fn active_when(&mut self, label: LabelId) -> Result<GuardId, EvolvingError> {
        let binding = self
            .binding(label)
            .ok_or(EvolvingError::UnknownLabel(label))?;
        let roots = binding.map(|binding| match binding {
            EncounteredBinding::Position { position, region } => {
                self.stack(region).map(|stack| (position.clone(), stack))
            }
            _ => None,
        });
        let stacks = &mut self.stacks;
        let guards = &mut self.guards;
        let active = roots.bind::<bool, EvolvingError>(guards, |value, guards| match value {
            Some((owner, root)) => Ok(stacks
                .top(guards, *root)?
                .map(|top| matches!(top,ConditionalTop::Owner(value)if value==owner))),
            None => Ok(ConditionalFact::known(false)),
        })?;
        Ok(active.predicate(guards, |value| *value)?)
    }
    pub fn enter_scope(
        &mut self,
        symbols: &SymbolTable,
        scope: ScopeId,
        resume: InstructionCursor,
    ) -> Result<(), EvolvingError> {
        self.enter(symbols, scope, resume, false)
    }
    pub fn enter_call_scope(
        &mut self,
        symbols: &SymbolTable,
        scope: ScopeId,
        resume: InstructionCursor,
    ) -> Result<(), EvolvingError> {
        self.enter(symbols, scope, resume, true)
    }
    fn enter(
        &mut self,
        symbols: &SymbolTable,
        scope: ScopeId,
        resume: InstructionCursor,
        call_boundary: bool,
    ) -> Result<(), EvolvingError> {
        if self.transaction_depth > 0 {
            return Err(EvolvingError::ScopeChangeDuringPrimitive);
        }
        let semantic = symbols
            .scope(scope)
            .ok_or(StateError::InvalidScope(scope))?;
        if !call_boundary && semantic.parent != Some(self.scope()) {
            return Err(StateError::NotChildScope {
                scope,
                parent: self.scope(),
            }
            .into());
        }
        let activation = ActivationId::from_index(self.next_activation);
        self.next_activation = self
            .next_activation
            .checked_add(1)
            .expect("scope activation overflow");
        self.frames.push(ScopeLedger {
            index: FrameIndex::default(),
            scope,
            activation,
            call_boundary,
            continuation: Some(Continuation {
                cursor: resume,
                guard: self.reachable,
            }),
            settled: self.guards.falsehood(),
            resuming: self.guards.falsehood(),
            exports: HashMap::new(),
            slot_exports: HashMap::new(),
            bindings: HashMap::new(),
            slots: HashMap::new(),
            projections: HashMap::new(),
            receivers: HashMap::new(),
            stacks: HashMap::new(),
            positions: HashMap::new(),
            structure: HashMap::new(),
            mutation_sites: HashMap::new(),
        });
        if self.record_resources {
            self.changed.insert(ResourceChange::CurrentScope);
            self.changed.insert(ResourceChange::Activation(activation));
        }
        self.cursor = InstructionCursor {
            block: BlockId(0),
            instruction: 0,
        };
        Ok(())
    }
    /// Strict whole-ledger completion retained for callers that have a single
    /// continuation. Partial exits use settle_child and leave the ledger live.
    pub fn finish_child(
        &mut self,
        exports: &HashSet<LabelId>,
        resume_guard: GuardId,
    ) -> Result<(), EvolvingError> {
        let entry = self
            .frames
            .last()
            .and_then(|f| f.continuation.as_ref())
            .ok_or(EvolvingError::RootExit)?
            .guard;
        if !self.guards.implies(entry, resume_guard)? {
            return Err(EvolvingError::UnsettledScopePaths);
        }
        let none = self.guards.falsehood();
        match self.settle_child(exports, resume_guard, none)? {
            ScopeSettlement::Complete { .. } => Ok(()),
            ScopeSettlement::Pending { .. } => unreachable!("whole entry guard was settled"),
        }
    }
    /// A returning/breaking/nonreturning arm settles only its own guard. Keep
    /// the same mutable child ledger until every entry arm has been settled;
    /// the other arms continue with their current facts, never a saved snapshot.
    pub fn settle_child(
        &mut self,
        exports: &HashSet<LabelId>,
        resume: GuardId,
        terminated: GuardId,
    ) -> Result<ScopeSettlement, EvolvingError> {
        self.settle_child_outputs(exports, &HashSet::new(), resume, terminated)
    }
    pub fn settle_child_outputs(
        &mut self,
        exports: &HashSet<LabelId>,
        slots: &HashSet<SlotId>,
        resume: GuardId,
        terminated: GuardId,
    ) -> Result<ScopeSettlement, EvolvingError> {
        if self.transaction_depth > 0 {
            return Err(EvolvingError::ScopeChangeDuringPrimitive);
        }
        if self.frames.len() == 1 {
            return Err(EvolvingError::RootExit);
        }
        let done = self.guards.or(resume, terminated)?;
        let overlap = self.guards.and(resume, terminated)?;
        if !self.guards.is_false(overlap)? {
            return Err(EvolvingError::ForeignScope);
        }
        let index = self.frames.len() - 1;
        let child = &self.frames[index];
        let entry = child.continuation.as_ref().unwrap().guard;
        if !self.guards.implies(done, entry)? || !self.guards.implies(done, self.reachable)? {
            return Err(EvolvingError::ForeignScope);
        }
        let already = self.guards.and(child.settled, done)?;
        if !self.guards.is_false(already)? {
            return Err(EvolvingError::ForeignScope);
        }
        if child.call_boundary && !slots.is_empty() {
            return Err(EvolvingError::ForeignScope);
        }
        for &slot in slots {
            let value = self
                .slot(slot)
                .cloned()
                .ok_or(EvolvingError::InvalidSlot(slot))?;
            let present = value.predicate(&mut self.guards, |value| *value != SlotValue::Vacant)?;
            if !self.guards.implies(resume, present)? {
                return Err(EvolvingError::InvalidSlot(slot));
            }
        }
        for (&label, binding) in &child.bindings {
            let inherited = self.frames[..index]
                .iter()
                .any(|frame| frame.bindings.contains_key(&label));
            if inherited || exports.contains(&label) {
                continue;
            }
            let live = binding.predicate(&mut self.guards, |binding| {
                matches!(binding, EncounteredBinding::Position { .. })
            })?;
            let due = self.guards.and(resume, live)?;
            if !self.guards.is_false(due)? {
                return Err(EvolvingError::LocalStillLive(label));
            }
        }
        if self.record_resources {
            self.changed
                .insert(ResourceChange::Activation(self.frames[index].activation));
        }
        let child = &mut self.frames[index];
        child.settled = self.guards.or(child.settled, done)?;
        child.resuming = self.guards.or(child.resuming, resume)?;
        for &label in exports {
            let previous = child
                .exports
                .get(&label)
                .copied()
                .unwrap_or(self.guards.falsehood());
            child.exports.insert(label, self.guards.or(previous, done)?);
        }
        for &slot in slots {
            let previous = child
                .slot_exports
                .get(&slot)
                .copied()
                .unwrap_or(self.guards.falsehood());
            child
                .slot_exports
                .insert(slot, self.guards.or(previous, resume)?);
        }
        let outstanding = self.guards.not(child.settled)?;
        let remaining = self.guards.and(entry, outstanding)?;
        if !self.guards.is_false(remaining)? {
            // Every unprocessed path remains in this same ledger. The flow
            // scheduler chooses its next guard/cursor without cloning facts.
            self.reachable = remaining;
            return Ok(ScopeSettlement::Pending { remaining });
        }
        let resume_guard = child.resuming;
        let no_resume = self.guards.not(resume_guard)?;
        let terminated_guard = self.guards.and(entry, no_resume)?;
        let child = &self.frames[index];
        let exports: HashSet<_> = child.exports.keys().copied().collect();
        // Current records belonging only to an ended child are not a history
        // of the parent. Keep inherited identities and explicitly carried
        // owners; their required past witnesses live in proof resources.
        let mut surviving_owners = self.frames[..index]
            .iter()
            .flat_map(|frame| frame.index.labels.keys().copied())
            .collect::<HashSet<_>>();
        for (&owner, labels) in &child.index.labels {
            if labels.iter().any(|label| {
                exports.contains(label)
                    || self.frames[..index]
                        .iter()
                        .any(|frame| frame.bindings.contains_key(label))
            }) {
                surviving_owners.insert(owner);
            }
        }
        #[cfg(test)]
        {
            let mut scanned = HashSet::new();
            let always = self.guards.truth();
            for (depth, frame) in self.frames.iter().enumerate() {
                for (label, binding) in &frame.bindings {
                    if depth == index
                        && !exports.contains(label)
                        && !self.frames[..index]
                            .iter()
                            .any(|f| f.bindings.contains_key(label))
                    {
                        continue;
                    }
                    for (_, arm) in binding.guarded_values(&mut self.guards, always)? {
                        if let EncounteredBinding::Position { position, .. } = arm {
                            scanned.insert(position.owner);
                        }
                    }
                }
            }
            assert_eq!(scanned, surviving_owners);
        }
        let child = self.frames.pop().unwrap();
        if self.record_resources {
            self.changed.insert(ResourceChange::CurrentScope);
            self.changed
                .extend(child.bindings.keys().copied().map(ResourceChange::Binding));
            self.changed
                .extend(child.slots.keys().copied().map(ResourceChange::Slot));
            self.changed.extend(
                child
                    .projections
                    .keys()
                    .copied()
                    .map(ResourceChange::Projection),
            );
            self.changed.extend(
                child
                    .receivers
                    .keys()
                    .copied()
                    .map(ResourceChange::Receiver),
            );
            self.changed
                .extend(child.stacks.keys().cloned().map(ResourceChange::Stack));
            self.changed.extend(
                child
                    .positions
                    .keys()
                    .cloned()
                    .map(ResourceChange::Position),
            );
            for (position, fields) in &child.structure {
                self.changed.extend(
                    fields
                        .keys()
                        .cloned()
                        .map(|field| ResourceChange::Structural(position.clone(), field)),
                );
            }
        }
        let continuation = child.continuation.unwrap();
        for (label, binding) in child.bindings {
            let inherited = self
                .frames
                .iter()
                .any(|frame| frame.bindings.contains_key(&label));
            if inherited || exports.contains(&label) {
                self.frames
                    .last_mut()
                    .unwrap()
                    .write_binding(label, Some(binding));
            }
        }
        if !child.call_boundary {
            // Evaluated operands have lexical extent. Only edits to an
            // inherited pending operand resume in its parent; newly evaluated
            // selections are already consumed or represented by carried owners.
            for (node, value) in child.projections {
                if self
                    .frames
                    .iter()
                    .any(|frame| frame.projections.contains_key(&node))
                {
                    self.frames
                        .last_mut()
                        .unwrap()
                        .projections
                        .insert(node, value);
                }
            }
            for (node, value) in child.receivers {
                if self
                    .frames
                    .iter()
                    .any(|frame| frame.receivers.contains_key(&node))
                {
                    self.frames
                        .last_mut()
                        .unwrap()
                        .receivers
                        .insert(node, value);
                }
            }
            for (slot, value) in child.slots {
                let inherited = self.slot(slot).is_some();
                if inherited {
                    self.frames.last_mut().unwrap().slots.insert(slot, value);
                } else {
                    let explicit = child
                        .slot_exports
                        .get(&slot)
                        .copied()
                        .unwrap_or(self.guards.falsehood());
                    let filtered = value.bind::<SlotValue, EvolvingError>(
                        &mut self.guards,
                        |value, guards| {
                            let by_label = match value {
                                SlotValue::Owned(label) => child
                                    .exports
                                    .get(label)
                                    .copied()
                                    .unwrap_or(guards.falsehood()),
                                _ => guards.falsehood(),
                            };
                            let permitted = guards.or(explicit, by_label)?;
                            Ok(ConditionalFact::select(
                                guards,
                                permitted,
                                &ConditionalFact::known(value.clone()),
                                &ConditionalFact::known(SlotValue::Vacant),
                            )?)
                        },
                    )?;
                    let present = filtered
                        .predicate(&mut self.guards, |value| *value != SlotValue::Vacant)?;
                    if !self.guards.is_false(present)? {
                        self.frames.last_mut().unwrap().slots.insert(slot, filtered);
                    }
                }
            }
        }
        for (region, root) in child.stacks {
            if root != self.stacks.empty() || self.stack(&region).is_some() {
                self.frames.last_mut().unwrap().stacks.insert(region, root);
            }
        }
        for (position, facts) in child.positions {
            if surviving_owners.contains(&position.owner) || self.position(&position).is_some() {
                self.frames
                    .last_mut()
                    .unwrap()
                    .positions
                    .insert(position, facts);
            }
        }
        for (position, fields) in child.structure {
            if fields.contains_key(&StructuralField::Region) {
                self.links.invalidate(position.owner);
            }
            if surviving_owners.contains(&position.owner) || self.position(&position).is_some() {
                let parent = self.frames.last_mut().unwrap();
                for (field, value) in &fields {
                    parent.index.track_child(&position, field, Some(value));
                }
                parent.structure.entry(position).or_default().extend(fields);
            }
        }
        // Callee slots stay in their own namespace. The caller explicitly
        // installs its result slot after resumption. Lexical rebindings above
        // preserve inherited slots and expressly carried local results.
        self.cursor = continuation.cursor;
        self.reachable = resume_guard;
        Ok(ScopeSettlement::Complete {
            resume: resume_guard,
            terminated: terminated_guard,
        })
    }
}

fn replace_entry<K: Eq + std::hash::Hash, V>(map: &mut HashMap<K, V>, key: K, old: Option<V>) {
    match old {
        Some(value) => {
            map.insert(key, value);
        }
        None => {
            map.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ast::{BuiltinTypeKind, NodeId},
        types::{Type, TypeTable},
    };
    fn owner(
        ids: &mut OwnershipIdentities,
        scope: ScopeId,
        ty: crate::types::TypeId,
    ) -> (LabelId, OwnershipPosition) {
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(0)));
        let tree = ids.tree(&ValueShape::leaf(ty));
        let owner = ids.owner(scope, label, tree).unwrap();
        (label, owner.position())
    }
    #[test]
    fn child_settled_consumption_survives_parent_resumption_and_empty_never_falls_back() {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        let (label, position) = owner(&mut ids, state.scope(), ty);
        let region = StackRegion::whole(position.address);
        let root = state
            .stacks
            .push(&mut state.guards, state.stacks.empty(), position.clone())
            .unwrap();
        state
            .declare(
                label,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: position.clone(),
                    region: region.clone(),
                }),
            )
            .unwrap();
        state.update_stack(region.clone(), root).unwrap();
        assert_eq!(state.active_when(label).unwrap(), state.guards.truth());
        let resume = InstructionCursor {
            block: BlockId(2),
            instruction: 7,
        };
        state.enter_scope(&symbols, child, resume.clone()).unwrap();
        assert_eq!(state.suspended_parents(), 1);
        state
            .update_stack(region.clone(), state.stacks.empty())
            .unwrap();
        state
            .update_binding(label, ConditionalFact::known(EncounteredBinding::Consumed))
            .unwrap();
        assert_eq!(state.active_when(label).unwrap(), state.guards.falsehood());
        let always = state.guards.truth();
        state.finish_child(&HashSet::new(), always).unwrap();
        assert_eq!(state.cursor(), &resume);
        assert_eq!(state.suspended_parents(), 0);
        assert_eq!(state.stack(&region), Some(state.stacks.empty()));
        assert_eq!(
            state.binding(label).unwrap().as_known(),
            Some(&EncounteredBinding::Consumed)
        );
        assert_eq!(state.encountered_here(), 1);
        assert!(
            state
                .declare(label, ConditionalFact::known(EncounteredBinding::Absent))
                .is_err()
        );
    }
    #[test]
    fn local_live_possession_requires_settlement_and_ended_record_is_not_erased_early() {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        state
            .enter_scope(
                &symbols,
                child,
                InstructionCursor {
                    block: BlockId(0),
                    instruction: 2,
                },
            )
            .unwrap();
        let (label, position) = owner(&mut ids, child, ty);
        let region = StackRegion::whole(position.address);
        state
            .declare(
                label,
                ConditionalFact::known(EncounteredBinding::Position { position, region }),
            )
            .unwrap();
        let always = state.guards.truth();
        assert_eq!(
            state.finish_child(&HashSet::new(), always),
            Err(EvolvingError::LocalStillLive(label))
        );
        assert_eq!(state.suspended_parents(), 1);
        state
            .update_binding(label, ConditionalFact::known(EncounteredBinding::Ended))
            .unwrap();
        assert_eq!(state.encountered_here(), 1);
        state.finish_child(&HashSet::new(), always).unwrap();
        assert_eq!(state.suspended_parents(), 0);
        assert_eq!(state.encountered_here(), 0);
    }
    #[test]
    fn conditional_binding_query_follows_the_selected_top_without_cross_product() {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        let g = state.guards.new_predicate();
        let not_g = state.guards.not(g).unwrap();
        let mut choices = vec![];
        for when in [g, not_g] {
            let (source, position) = owner(&mut ids, state.scope(), ty);
            let region = StackRegion::whole(position.address);
            let base = state
                .stacks
                .push(&mut state.guards, state.stacks.empty(), position.clone())
                .unwrap();
            state
                .declare(
                    source,
                    ConditionalFact::known(EncounteredBinding::Position {
                        position: position.clone(),
                        region: region.clone(),
                    }),
                )
                .unwrap();
            let (_, receiver) = owner(&mut ids, state.scope(), ty);
            let stack = state
                .stacks
                .push_when(
                    &mut state.guards,
                    base,
                    OwnershipPosition {
                        address: position.address,
                        ..receiver.clone()
                    },
                    when,
                )
                .unwrap();
            state.update_stack(region.clone(), stack).unwrap();
            choices.push(EncounteredBinding::Position {
                position: OwnershipPosition {
                    address: position.address,
                    ..receiver
                },
                region,
            });
        }
        let label = ids.fresh_label(LabelOrigin::Temporary(NodeId::new(1)));
        let binding = ConditionalFact::select(
            &state.guards,
            g,
            &ConditionalFact::known(choices.remove(0)),
            &ConditionalFact::known(choices.remove(0)),
        )
        .unwrap();
        state.declare(label, binding).unwrap();
        assert_eq!(state.active_when(label).unwrap(), state.guards.truth());
        assert!(state.stacks.node_count() < 10);
    }
    #[test]
    fn lexical_rebinding_survives_exit_but_callee_slots_do_not_replace_caller_slots() {
        let mut symbols = SymbolTable::new();
        let lexical = symbols.create_scope(symbols.root_scope()).unwrap();
        let callee = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        let (original, p) = owner(&mut ids, state.scope(), ty);
        state
            .declare(
                original,
                ConditionalFact::known(EncounteredBinding::Position {
                    region: StackRegion::whole(p.address),
                    position: p,
                }),
            )
            .unwrap();
        state.bind_slot(SlotId(0), Some(original)).unwrap();
        let resume = InstructionCursor {
            block: BlockId(2),
            instruction: 9,
        };
        state
            .enter_scope(&symbols, lexical, resume.clone())
            .unwrap();
        let (replacement, p) = owner(&mut ids, lexical, ty);
        state
            .declare(
                replacement,
                ConditionalFact::known(EncounteredBinding::Position {
                    region: StackRegion::whole(p.address),
                    position: p,
                }),
            )
            .unwrap();
        state.bind_slot(SlotId(0), Some(replacement)).unwrap();
        let always = state.guards.truth();
        state.finish_child(&[replacement].into(), always).unwrap();
        assert_eq!(
            state.slot(SlotId(0)).unwrap().as_known(),
            Some(&SlotValue::Owned(replacement))
        );
        state
            .enter_call_scope(&symbols, callee, resume.clone())
            .unwrap();
        assert!(state.slot(SlotId(0)).is_none());
        let (parameter, _) = owner(&mut ids, callee, ty);
        state
            .declare(parameter, ConditionalFact::known(EncounteredBinding::Ended))
            .unwrap();
        state.bind_slot(SlotId(0), Some(parameter)).unwrap();
        state
            .update_binding(
                original,
                ConditionalFact::known(EncounteredBinding::Consumed),
            )
            .unwrap();
        state.finish_child(&HashSet::new(), always).unwrap();
        assert_eq!(
            state.slot(SlotId(0)).unwrap().as_known(),
            Some(&SlotValue::Owned(replacement))
        );
        assert_eq!(
            state.binding(original).unwrap().as_known(),
            Some(&EncounteredBinding::Consumed)
        );
        assert!(state.binding(parameter).is_none());
        assert_eq!(state.cursor(), &resume);
    }
    #[test]
    fn rollback_journals_only_touched_fields_and_nested_success_does_not_escape_outer_failure() {
        let symbols = SymbolTable::new();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        let mut labels = vec![];
        for _ in 0..128 {
            let (label, _) = owner(&mut ids, state.scope(), ty);
            state
                .declare(label, ConditionalFact::known(EncounteredBinding::Ended))
                .unwrap();
            labels.push(label);
        }
        let original_cursor = state.cursor().clone();
        let g = state.guards.new_predicate();
        let result: Result<(), EvolvingError> = state.transaction(|state| {
            state.update_binding(
                labels[0],
                ConditionalFact::known(EncounteredBinding::Consumed),
            )?;
            assert_eq!(state.edits.len(), 1);
            state.transaction(|state| {
                state.bind_slot(SlotId(1), Some(labels[0]))?;
                Ok::<_, EvolvingError>(())
            })?;
            state.set_reachable(g)?;
            state.set_cursor(InstructionCursor {
                block: BlockId(3),
                instruction: 7,
            });
            assert_eq!(state.edits.len(), 4);
            Err(EvolvingError::ForeignScope)
        });
        assert_eq!(result, Err(EvolvingError::ForeignScope));
        assert_eq!(state.encountered_here(), 128);
        for label in labels {
            assert_eq!(
                state.binding(label).unwrap().as_known(),
                Some(&EncounteredBinding::Ended)
            );
        }
        assert!(state.slot(SlotId(1)).is_none());
        assert_eq!(state.cursor(), &original_cursor);
        assert_eq!(state.reachable(), state.guards.truth());
        assert!(state.edits.is_empty());
        assert_eq!(state.transaction_depth, 0);
    }
    #[test]
    fn inner_failure_restores_outer_edits_and_scope_changes_are_not_primitive_edits() {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut state = EvolvingScopeState::new(&symbols);
        let g = state.guards.new_predicate();
        state
            .transaction(|state| {
                state.set_reachable(g)?;
                let failure = state.transaction(|state| {
                    state.set_reachable(state.guards.truth())?;
                    state.enter_scope(&symbols, child, state.cursor().clone())
                });
                assert_eq!(failure, Err(EvolvingError::ScopeChangeDuringPrimitive));
                assert_eq!(state.reachable(), g);
                Ok::<_, EvolvingError>(())
            })
            .unwrap();
        assert_eq!(state.reachable(), g);
        assert!(state.edits.is_empty());
        state
            .enter_scope(&symbols, child, state.cursor().clone())
            .unwrap();
        let always = state.guards.truth();
        assert_eq!(
            state.finish_child(&HashSet::new(), always),
            Err(EvolvingError::ForeignScope)
        );
        assert_eq!(state.suspended_parents(), 1);
        state.finish_child(&HashSet::new(), g).unwrap();
        assert_eq!(state.suspended_parents(), 0);
    }
    #[test]
    fn ended_child_records_are_released_but_an_inherited_empty_stack_stays_explicit() {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        let (source, position) = owner(&mut ids, state.scope(), ty);
        let inherited_region = StackRegion::whole(position.address);
        state
            .declare(
                source,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: position.clone(),
                    region: inherited_region.clone(),
                }),
            )
            .unwrap();
        state
            .update_stack(inherited_region.clone(), state.stacks.empty())
            .unwrap();
        state
            .enter_scope(&symbols, child, state.cursor().clone())
            .unwrap();
        let (local, local_position) = owner(&mut ids, child, ty);
        let local_region = StackRegion::whole(local_position.address);
        state
            .declare(local, ConditionalFact::known(EncounteredBinding::Ended))
            .unwrap();
        state
            .update_position(
                local_position.clone(),
                EvolvingPositionFacts {
                    initialization: ConditionalFact::known(Initialization::Ended),
                    initializing: state.guards.falsehood(),
                    read: state.guards.falsehood(),
                    bounds: ConditionalFact::known(PositionBounds::unknown(local_position.address)),
                },
            )
            .unwrap();
        state
            .update_stack(local_region.clone(), state.stacks.empty())
            .unwrap();
        state
            .update_position(
                position.clone(),
                EvolvingPositionFacts {
                    initialization: ConditionalFact::known(Initialization::Ended),
                    initializing: state.guards.falsehood(),
                    read: state.guards.falsehood(),
                    bounds: ConditionalFact::known(PositionBounds::unknown(position.address)),
                },
            )
            .unwrap();
        state
            .update_stack(inherited_region.clone(), state.stacks.empty())
            .unwrap();
        let always = state.guards.truth();
        state.finish_child(&HashSet::new(), always).unwrap();
        assert!(state.binding(local).is_none());
        assert!(state.position(&local_position).is_none());
        assert!(state.stack(&local_region).is_none());
        assert_eq!(
            state.position(&position).unwrap().initialization.as_known(),
            Some(&Initialization::Ended)
        );
        assert_eq!(state.stack(&inherited_region), Some(state.stacks.empty()));
    }
    #[test]
    fn finishing_one_arm_cannot_erase_another_arms_open_scope() {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut state = EvolvingScopeState::new(&symbols);
        let resume = state.cursor().clone();
        state.enter_scope(&symbols, child, resume.clone()).unwrap();
        let g = state.guards.new_predicate();
        state.set_reachable(g).unwrap();
        assert_eq!(
            state.finish_child(&HashSet::new(), g),
            Err(EvolvingError::UnsettledScopePaths)
        );
        assert_eq!(state.suspended_parents(), 1);
        assert_eq!(state.scope(), child);
        let always = state.guards.truth();
        state.set_reachable(always).unwrap();
        state.finish_child(&HashSet::new(), always).unwrap();
        assert_eq!(state.suspended_parents(), 0);
        assert_eq!(state.cursor(), &resume);
    }
    #[test]
    fn guarded_exits_settle_one_ledger_without_restarting_other_arms() {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        let (source, position) = owner(&mut ids, state.scope(), ty);
        let region = StackRegion::whole(position.address);
        let root = state
            .stacks
            .push(&mut state.guards, state.stacks.empty(), position.clone())
            .unwrap();
        state
            .declare(
                source,
                ConditionalFact::known(EncounteredBinding::Position {
                    position: position.clone(),
                    region: region.clone(),
                }),
            )
            .unwrap();
        state.update_stack(region.clone(), root).unwrap();
        let resume_cursor = InstructionCursor {
            block: BlockId(7),
            instruction: 3,
        };
        state
            .enter_scope(&symbols, child, resume_cursor.clone())
            .unwrap();
        let g = state.guards.new_predicate();
        let not_g = state.guards.not(g).unwrap();
        let none = state.guards.falsehood();
        state.set_reachable(g).unwrap();
        state
            .update_binding(source, ConditionalFact::known(EncounteredBinding::Consumed))
            .unwrap();
        state
            .update_stack(region.clone(), state.stacks.empty())
            .unwrap();
        assert_eq!(
            state.settle_child(&HashSet::new(), none, g).unwrap(),
            ScopeSettlement::Pending { remaining: not_g }
        );
        assert_eq!(state.suspended_parents(), 1);
        assert_eq!(state.reachable(), not_g);
        assert_eq!(state.active_when(source).unwrap(), not_g);
        // The second arm observes its own unchanged top, while the first arm's
        // irreversible consumption remains encoded in the same root.
        assert_eq!(
            state.settle_child(&HashSet::new(), not_g, none).unwrap(),
            ScopeSettlement::Complete {
                resume: not_g,
                terminated: g
            }
        );
        assert_eq!(state.suspended_parents(), 0);
        assert_eq!(state.cursor(), &resume_cursor);
        assert_eq!(state.active_when(source).unwrap(), not_g);
        assert_eq!(
            state
                .binding(source)
                .unwrap()
                .clone()
                .guarded_values(&mut state.guards, g)
                .unwrap()[0]
                .1,
            &EncounteredBinding::Consumed
        );
    }
    #[test]
    fn conditional_export_keeps_its_guard_and_duplicate_settlement_cannot_pop_scope() {
        let mut symbols = SymbolTable::new();
        let child = symbols.create_scope(symbols.root_scope()).unwrap();
        let mut types = TypeTable::new();
        let ty = types.intern(Type::Builtin(BuiltinTypeKind::I64)).unwrap();
        let mut ids = OwnershipIdentities::new();
        let mut state = EvolvingScopeState::new(&symbols);
        state
            .enter_scope(&symbols, child, state.cursor().clone())
            .unwrap();
        let g = state.guards.new_predicate();
        let not_g = state.guards.not(g).unwrap();
        let none = state.guards.falsehood();
        state.set_reachable(g).unwrap();
        let (result, p) = owner(&mut ids, state.scope(), ty);
        state
            .declare(
                result,
                ConditionalFact::known(EncounteredBinding::Position {
                    region: StackRegion::whole(p.address),
                    position: p,
                }),
            )
            .unwrap();
        state.bind_slot(SlotId(11), Some(result)).unwrap();
        assert_eq!(
            state.settle_child(&[result].into(), g, none).unwrap(),
            ScopeSettlement::Pending { remaining: not_g }
        );
        state.set_reachable(g).unwrap();
        assert_eq!(
            state.settle_child(&[result].into(), g, none),
            Err(EvolvingError::ForeignScope)
        );
        assert_eq!(state.suspended_parents(), 1);
        state.set_reachable(not_g).unwrap();
        let complete = state.settle_child(&HashSet::new(), none, not_g).unwrap();
        assert_eq!(
            complete,
            ScopeSettlement::Complete {
                resume: g,
                terminated: not_g
            }
        );
        let slot = state.slot(SlotId(11)).unwrap().clone();
        assert_eq!(
            slot.predicate(&mut state.guards, |value| *value
                == SlotValue::Owned(result))
                .unwrap(),
            g
        );
        assert_eq!(
            slot.predicate(&mut state.guards, |value| *value == SlotValue::Vacant)
                .unwrap(),
            not_g
        );
        assert!(state.binding(result).is_some());
    }
}
