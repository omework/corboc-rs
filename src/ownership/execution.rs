//! Execution coordinates and committed binding mutations. These are an
//! independent output of the live flow dispatcher. There is no action log,
//! contract model, validation certificate or physical placement here.
use super::*;
use crate::{body_typer::BodyKey, types::TypeId};
use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

#[derive(Debug)]
pub(crate) struct ExecutionFlow {
    pub type_generation: Arc<()>,
    pub bodies: HashMap<BodyKey, BodyFlow>,
    pub code: FlowCode,
    pub identities: Arc<OwnershipIdentities>,
    pub shapes: ShapeTable,
}

#[derive(Debug)]
pub(crate) struct FlowCode {
    entries: HashMap<BodyKey, Arc<CallableEffects>>,
    rhs: HashMap<BodyKey, BodyRhsMutations>,
    pub places: HashMap<BodyKey, Arc<effects::BodyPlaces>>,
}
impl FlowCode {
    pub fn from_typed(effects: &EffectTable) -> Self {
        Self {
            entries: effects.entries.clone(),
            rhs: effects.rhs_mutations.clone(),
            places: effects.places.clone(),
        }
    }
    pub fn get(&self, key: &BodyKey) -> Option<&CallableEffects> {
        self.entries.get(key).map(Arc::as_ref)
    }
    pub fn iter(&self) -> impl Iterator<Item = &CallableEffects> {
        self.entries.values().map(Arc::as_ref)
    }
    pub fn rhs_mutation(
        &self,
        key: &BodyKey,
        block: BlockId,
        index: usize,
    ) -> Option<&PreparedRhsMutation> {
        self.rhs.get(key)?.get(&(block, index))
    }
}

/// Storage effects of a primitive, independent of validation action numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CreationKind {
    Reserve,
    Create,
    Materialize,
    Copy,
    BeginInitialization,
}
impl CreationKind {
    fn from_edit(kind: ActionKind) -> Option<Self> {
        Some(match kind {
            ActionKind::Reserve => Self::Reserve,
            ActionKind::Create | ActionKind::CreateInterval | ActionKind::InitializeSequence => {
                Self::Create
            }
            ActionKind::Copy => Self::Copy,
            ActionKind::Materialize => Self::Materialize,
            ActionKind::BeginInitialization => Self::BeginInitialization,
            _ => return None,
        })
    }
}

/// A guarded creation binds an evaluated position to its actual address.
/// Keep the original point even if several edits share one instruction.
#[derive(Clone, Debug)]
pub(crate) struct Creation {
    pub point: StoragePointId,
    pub kind: CreationKind,
    pub ty: TypeId,
    pub position: OwnershipPosition,
    pub region: AddressId,
}
#[derive(Clone, Debug)]
pub(crate) struct Visit {
    pub source: EvolvingFlowPoint,
    pub before: StoragePointId,
    pub endings: Vec<(GuardId, StoragePointId)>,
    pub edges: Vec<(GuardId, BlockId, StoragePointId)>,
    pub creations: Vec<Creation>,
    pub call: Option<ActivationId>,
    pub back_edge: Option<usize>,
    pub append: Option<Box<Append>>,
}
impl std::ops::Deref for Visit {
    type Target = EvolvingFlowPoint;
    fn deref(&self) -> &Self::Target {
        &self.source
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Append {
    pub components: BTreeSet<Component>,
    pub copies: BTreeSet<(AddressId, AddressId)>,
}
#[derive(Clone, Debug)]
pub(crate) struct ReturnBinding {
    pub point: StoragePointId,
    pub when: GuardId,
    pub positions: Vec<(GuardId, OwnershipPosition)>,
}
#[derive(Clone, Debug)]
pub(crate) struct Suspension {
    pub source: EvolvingFlowPoint,
    pub point: StoragePointId,
    pub endings: Vec<StoragePointId>,
}
/// The points joined by an actual back edge. Its semantic validity was
/// established before publication. Reuse must still check physical liveness.
#[derive(Clone, Debug)]
pub(crate) struct LoopEdge {
    pub source: EvolvingFlowPoint,
    pub entry: StoragePointId,
    pub reentry: StoragePointId,
    pub incoming: Vec<StoragePointId>,
}

#[derive(Debug)]
pub(crate) struct BodyFlow {
    pub effects: Arc<CallableEffects>,
    pub bindings: Arc<BindingState<'static>>,
    pub inputs: Vec<AddressId>,
    pub descriptors: Arc<Vec<DescriptorLifetime>>,
    pub updates: Updates,
}
#[derive(Debug, Default)]
pub(crate) struct Updates {
    pub visits: Vec<Visit>,
    pub returns: Vec<ReturnBinding>,
    pub suspensions: Vec<Suspension>,
    pub loops: Vec<LoopEdge>,
}
#[derive(Default)]
pub(crate) struct Dispatch {
    pub updates: Updates,
    open: HashMap<StepKey, usize>,
    pending: Vec<usize>,
    depth: usize,
}

impl Dispatch {
    pub fn record(
        &mut self,
        state: &mut EvolvingScopeState,
        source: &EvolvingFlowPoint,
        point: StoragePointId,
        event: &EvolvingFlowEvent,
        op: Option<&FlowInstruction>,
    ) -> Result<(), ValidationError> {
        use EvolvingFlowEvent as E;
        let key = StepKey::from(source);
        let visits = &mut self.updates.visits;
        if matches!(event, E::Before) || !self.open.contains_key(&key) {
            self.open.insert(key.clone(), visits.len());
            visits.push(Visit {
                source: source.clone(),
                before: point,
                endings: vec![],
                edges: vec![],
                creations: vec![],
                call: None,
                back_edge: None,
                append: matches!(op, Some(FlowInstruction::AppendSequence { .. }))
                    .then(Box::default),
            });
        }
        let visit = &mut visits[self.open[&key]];
        let invalid =
            |e| ValidationError::ImplementationGap(format!("invalid binding guard: {e:?}"));
        match event {
            E::CycleClosed { .. } => {
                // A closure stops traversal at the actual back edge. Its
                // physical boundary was recorded as the frontier converged.
                visit.back_edge =
                    Some(self.updates.loops.len().checked_sub(1).ok_or_else(|| {
                        ValidationError::ImplementationGap("missing back edge".into())
                    })?);
            }
            E::InstructionEnd { continuing } => {
                visit.endings.push((*continuing, point));
                self.open.remove(&key);
            }
            E::Edge { target, when } => {
                visit.endings.push((*when, point));
                visit.edges.push((*when, *target, point));
            }
            E::CallEnter { activation, .. } => {
                self.depth += 1;
                visit.call = Some(*activation);
            }
            E::CallEnd { .. } => self.depth -= 1,
            E::Return(output) => {
                let when = output.point.when;
                visit.endings.push((when, point));
                if self.depth == 0 && !state.guards.is_false(when).map_err(invalid)? {
                    let positions = output
                        .positions
                        .guarded_values(&mut state.guards, when)
                        .map_err(invalid)?
                        .into_iter()
                        .filter_map(|(g, v)| v.clone().map(|p| (g, p)))
                        .collect();
                    self.updates.returns.push(ReturnBinding {
                        point,
                        when,
                        positions,
                    });
                }
            }
            E::Suspending => {
                self.pending.push(self.updates.suspensions.len());
                self.updates.suspensions.push(Suspension {
                    source: source.clone(),
                    point,
                    endings: vec![],
                });
            }
            E::Resumed => {
                self.pending.pop();
            }
            E::Scope(_) | E::Terminated { .. } => {
                if let Some(&id) = self.pending.last() {
                    let s = &mut self.updates.suspensions[id];
                    if source.mode == EvolvingFlowMode::Cancellation(s.source.node)
                        && source.body == s.source.body
                        && source.calls == s.source.calls
                    {
                        s.endings.push(point);
                    }
                }
            }
            E::Action(edit) => {
                let creation = CreationKind::from_edit(edit.kind);
                if creation.is_none() && visit.append.is_none() {
                    return Ok(());
                }
                let guards = &mut state.guards;
                let positions = edit
                    .position
                    .guarded_values(guards, edit.when)
                    .map_err(invalid)?;
                let regions = edit
                    .region
                    .guarded_values(guards, edit.when)
                    .map_err(invalid)?;
                if let Some(append) = visit.append.as_mut() {
                    append.components.extend(
                        positions
                            .iter()
                            .filter_map(|(_, p)| p.as_ref()?.path.last().copied()),
                    );
                    if edit.kind == ActionKind::Copy {
                        for (source, from) in edit
                            .copied_from
                            .guarded_values(guards, edit.when)
                            .map_err(invalid)?
                        {
                            if let Some(from) = from {
                                for (target, to) in &regions {
                                    let both = guards.and(source, *target).map_err(invalid)?;
                                    if guards.is_false(both).map_err(invalid)? {
                                        continue;
                                    }
                                    if let Some(to) = to {
                                        append.copies.insert((*from, *to));
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(kind) = creation {
                    for (g, position) in positions {
                        let Some(position) = position else { continue };
                        for &(other, region) in &regions {
                            let Some(region) = region else { continue };
                            let both = guards.and(g, other).map_err(invalid)?;
                            if !guards.is_false(both).map_err(invalid)? {
                                visit.creations.push(Creation {
                                    point,
                                    kind,
                                    ty: edit.ty,
                                    position: position.clone(),
                                    region: *region,
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct StepKey {
    body: crate::body_typer::BodyKey,
    block: BlockId,
    instruction: Option<usize>,
    calls: Vec<crate::ast::NodeId>,
    mode: EvolvingFlowMode,
}
impl From<&EvolvingFlowPoint> for StepKey {
    fn from(point: &EvolvingFlowPoint) -> Self {
        Self {
            body: point.body.clone(),
            block: point.block,
            instruction: point.instruction,
            calls: point.calls.clone(),
            mode: point.mode.clone(),
        }
    }
}

/// The executable code descriptor must outlive opening its stored captures,
/// even if ordinary unpack/finalization has already ended its ownership slot.
#[derive(Clone, Debug)]
pub struct DescriptorLifetime {
    pub source: EvolvingFlowPoint,
    pub namespace: ActivationId,
    pub creator: ActivationId,
    pub opened: StoragePointId,
    pub storage: Vec<(GuardId, AddressId)>,
    pub releases: Vec<(GuardId, StoragePointId)>,
    pub live: Vec<(StoragePointId, GuardId)>,
}
