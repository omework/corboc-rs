//! Saved per-invocation links between isolated body proofs. Recording/resolution
//! reads successful proof resources only; it never enters a callee or creates a
//! substitute construction/return. General guard/physical substitution remains
//! a distinct discharge step, not implied by the existence of this link.
use super::*;
use crate::body_typer::BodyKey;
mod inputs;
pub use inputs::{BoundValue, InputRegionBinding};
mod predicates;
pub use predicates::{ActualInputPredicate, InputPredicateBinding, InputPredicateKind};
mod outputs;
mod requirements;
pub use outputs::{OutputOrigin, OutputProjectionBinding, OutputRegionBinding};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProofEventRef {
    pub event: usize,
    pub point: StoragePointId,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormalToActualBinding {
    pub parameter: usize,
    pub slot: SlotId,
    pub values: Vec<SavedResourceValue<SavedSlotValue>>,
}
#[derive(Clone, Debug)]
pub struct CallProofBinding {
    pub caller: BodyKey,
    pub caller_namespace: IdentityNamespace,
    pub callee: BodyKey,
    pub invocation: usize,
    pub source: EvolvingFlowPoint,
    pub activation: ActivationId,
    pub entry: ProofEventRef,
    pub inputs: Vec<FormalToActualBinding>,
    pub results: Vec<ProofEventRef>,
}
#[derive(Clone, Debug)]
pub struct ResolvedCallProofBinding {
    pub call: CallProofBinding,
    pub callee_namespace: IdentityNamespace,
    pub formal_roots: Vec<AddressId>,
    /// Structural formal regions retain their exact actual guarded position or
    /// constant. A root-only list cannot transport field-specific obligations.
    pub input_regions: Vec<InputRegionBinding>,
    /// Saved entry values and predecessor tails bind the callee's parametric
    /// predicates. They must not be replaced by fresh unrelated choices.
    pub input_predicates: Vec<InputPredicateBinding>,
    /// Retain every local return witness, including choices not selected by a
    /// particular caller's known values. No representative result is chosen.
    pub callee_results: Vec<ProofEventRef>,
    /// Every returned stored region keeps its actual local origin and guarded
    /// caller counterparts. Distinct births do not become one result identity.
    pub output_regions: Vec<OutputRegionBinding>,
}
fn gap(message: &str) -> ValidationError {
    ValidationError::ImplementationGap(format!("invalid call proof binding: {message}"))
}
impl CallProofBinding {
    pub(super) fn record(
        caller: &GuardedBodyProof,
        invocation: usize,
        callee: &CallableEffects,
    ) -> Result<Self, ValidationError> {
        let call = caller
            .calls
            .get(invocation)
            .ok_or_else(|| gap("missing invocation"))?;
        if call.key != callee.key {
            return Err(gap("foreign callee declaration"));
        }
        let entry = caller
            .events
            .get(call.entry)
            .ok_or_else(|| gap("missing entry event"))?;
        if !matches!(&entry.witness, GuardedWitness::CallEnter { key, activation, .. }
            if key == &call.key && activation == &call.activation)
        {
            return Err(gap("entry does not name this invocation"));
        }
        if caller
            .resources
            .points
            .get(entry.point.ordinal())
            .filter(|point| point.id == entry.point)
            .is_none_or(|point| point.source != call.source)
        {
            return Err(gap("entry coordinate differs from its invocation"));
        }
        let context = caller
            .resources
            .point_condition(entry.point, call.source.when)
            .map_err(|_| gap("foreign entry point or guard"))?;
        let mut inputs = vec![];
        for (index, parameter) in callee.parameters.iter().enumerate() {
            let raw = caller
                .resources
                .slots
                .at(
                    &caller.resources.guards,
                    &(call.activation, parameter.slot),
                    entry.point,
                    call.source.when,
                )
                .map_err(|_| gap("invalid saved formal slot"))?;
            if !context
                .covered_by(
                    &caller.resources.guards,
                    &raw.iter().map(|(guard, _)| *guard).collect::<Vec<_>>(),
                )
                .map_err(|_| gap("foreign formal guards"))?
            {
                return Err(gap("formal input is not present on every entry path"));
            }
            let values = caller
                .resources
                .place_at(
                    call.activation,
                    &Place::whole(parameter.slot),
                    entry.point,
                    call.source.when,
                )
                .map_err(|_| gap("invalid formal operand"))?;
            inputs.push(FormalToActualBinding {
                parameter: index,
                slot: parameter.slot,
                values,
            });
        }
        let mut results = vec![];
        let mut invocation_path = call.source.calls.clone();
        invocation_path.push(call.source.node);
        for &index in &call.returns {
            let event = caller
                .events
                .get(index)
                .ok_or_else(|| gap("missing return event"))?;
            if !matches!(event.witness, GuardedWitness::Return { .. }) {
                return Err(gap("result is not a return witness"));
            }
            if caller
                .resources
                .points
                .get(event.point.ordinal())
                .filter(|point| point.id == event.point)
                .is_none_or(|point| {
                    point.source.body != call.key
                        || point.source.calls != invocation_path
                        || point.source.activation != call.activation
                })
            {
                return Err(gap("return coordinate belongs to another invocation"));
            }
            results.push(ProofEventRef {
                event: index,
                point: event.point,
            });
        }
        Ok(Self {
            caller: caller.key.clone(),
            caller_namespace: caller.identity_namespace,
            callee: callee.key.clone(),
            invocation,
            source: call.source.clone(),
            activation: call.activation,
            entry: ProofEventRef {
                event: call.entry,
                point: entry.point,
            },
            inputs,
            results,
        })
    }

    pub(super) fn resolve(
        &self,
        caller: &GuardedBodyProof,
        callee: &GuardedBodyProof,
        declaration: &CallableEffects,
        identities: &OwnershipIdentities,
    ) -> Result<ResolvedCallProofBinding, ValidationError> {
        let expected = Self::record(caller, self.invocation, declaration)?;
        if self.caller != expected.caller
            || self.caller_namespace != expected.caller_namespace
            || self.callee != expected.callee
            || self.source != expected.source
            || self.activation != expected.activation
            || self.entry != expected.entry
            || self.inputs != expected.inputs
            || self.results != expected.results
        {
            return Err(gap("receipt differs from its original saved invocation"));
        }
        if callee.key != self.callee || callee.entry.roots.len() != self.inputs.len() {
            return Err(gap("foreign or incomplete local body proof"));
        }
        for &root in &callee.entry.roots {
            if root.namespace() != callee.identity_namespace || identities.address(root).is_none() {
                return Err(gap("missing callee identity table"));
            }
        }
        for input in &self.inputs {
            for value in &input.values {
                if let SavedSlotValue::Owned(position) = &value.value {
                    if position.address.namespace() != caller.identity_namespace
                        || identities.address(position.address).is_none()
                    {
                        return Err(gap("missing caller identity table"));
                    }
                }
            }
        }
        let callee_results = callee
            .root_returns
            .iter()
            .map(|&index| {
                let event = callee
                    .events
                    .get(index)
                    .ok_or_else(|| gap("missing local return"))?;
                if !matches!(event.witness, GuardedWitness::Return { .. }) {
                    return Err(gap("local result is not a return witness"));
                }
                Ok(ProofEventRef {
                    event: index,
                    point: event.point,
                })
            })
            .collect::<Result<Vec<_>, ValidationError>>()?;
        let input_regions = inputs::resolve(self, caller, callee, declaration, identities)?;
        let input_predicates = predicates::resolve(self, caller, callee, &input_regions)?;
        let output_regions = outputs::resolve(self, caller, callee, &input_regions, identities)?;
        Ok(ResolvedCallProofBinding {
            call: self.clone(),
            callee_namespace: callee.identity_namespace,
            formal_roots: callee.entry.roots.clone(),
            input_regions,
            input_predicates,
            callee_results,
            output_regions,
        })
    }
}
