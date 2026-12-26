//! Reusable ownership effect programs compiled once from typed ASTs. Applying an
//! effect program uses saved primitives/IDs and never reads the callee AST.
use super::*;
use crate::{
    ast::{NodeId, ScopeId},
    body_typer::BodyKey,
    symbol::SymbolId,
    types::{ParameterContract, TypeId},
};
use std::{collections::HashMap, sync::Arc};

/// Keep only formal parameters visible at this declaration. The input mapping
/// may also contain bindings belonging to the caller's concrete context.
pub(super) fn callable_key(
    program: &crate::Program,
    declaration: NodeId,
    arguments: impl IntoIterator<Item = (SymbolId, TypeId)>,
) -> BodyKey {
    let visible = callable_parameters(program, declaration);
    let mut arguments: Vec<_> = arguments
        .into_iter()
        .filter(|(s, _)| visible.contains(s))
        .collect();
    arguments.sort_by_key(|x| x.0);
    arguments.dedup();
    BodyKey {
        declaration,
        arguments,
    }
}
pub(super) fn callable_parameters(
    program: &crate::Program,
    declaration: NodeId,
) -> std::collections::HashSet<SymbolId> {
    let mut visible = std::collections::HashSet::new();
    let mut node = Some(declaration);
    while let Some(n) = node {
        if let Some(signature) = program.signature_of(n) {
            for &t in &signature.generic_parameters {
                if let Some(s) = program.types().get(t).and_then(|t| t.symbol()) {
                    visible.insert(s);
                }
            }
        }
        if program.node(n).is_some_and(|n| {
            n.as_any().is::<crate::ast::StructDefinition>()
                || n.as_any().is::<crate::ast::EnumDefinition>()
        }) {
            if let Some(symbol) = program
                .declared_symbols(n)
                .and_then(|v| v.first())
                .and_then(|&s| program.symbols().symbol(s))
            {
                visible.extend(symbol.generic_parameters.iter().copied());
            }
        }
        node = program.parent(n);
    }
    visible
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectParameter {
    pub slot: SlotId,
    pub origin: LabelOrigin,
    pub ty: TypeId,
    pub contract: ParameterContract,
    pub descriptor: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallableEffects {
    pub key: BodyKey,
    pub parameter_scope: ScopeId,
    pub parameters: Vec<EffectParameter>,
    pub return_type: TypeId,
    pub return_contract: Option<crate::types::ReturnContract>,
    pub graph: FlowGraph,
    pub origins: HashMap<BlockId, NodeId>,
    pub captures: Vec<SymbolId>,
    pub is_async: bool,
}

impl CallableEffects {
    pub(super) fn selects_from(&self, parameter: usize) -> bool {
        self.return_contract
            .iter()
            .flat_map(|c| c.alternatives.iter().flatten())
            .any(|s| s.parameter == parameter && s.unique.is_some())
    }
}

/// One syntax occurrence can be lowered in several blocks. Never silently
/// substitute the last place for the others, or mix specializations.
pub(crate) type BodyPlaces = HashMap<NodeId, Vec<Place>>;

#[derive(Clone, Debug, Default)]
pub struct EffectTable {
    /// Concrete typed bindings for constructor inputs and whole-receiver access.
    pub(super) address_inputs: HashMap<BodyKey, Vec<(Component, usize)>>,
    pub(super) address_results: HashMap<BodyKey, Component>,
    pub(super) places: HashMap<BodyKey, Arc<BodyPlaces>>,
    /// Only the prepared argument receipt can carry an incomplete selection parent.
    pub(super) selection_arguments: std::collections::HashSet<(BodyKey, SlotId)>,
    /// Concrete acquisition keys proved from saved typed actuals at this exact call.
    pub(super) selection_keys: HashMap<(BodyKey, crate::ast::NodeId, usize), u64>,
    pub(super) entries: HashMap<BodyKey, Arc<CallableEffects>>,
    pub(super) by_declaration: HashMap<NodeId, Vec<BodyKey>>,
    /// Dedicated source constructors promise a freshly initialized root.
    /// Contained input resources still keep their own existing obligations.
    pub(super) constructed_returns: std::collections::HashSet<BodyKey>,
    pub(super) cleanups: HashMap<TypeId, BodyKey>,
    pub(super) contracts: HashMap<BodyKey, EffectContract>,
    pub(super) finalizers: HashMap<TypeId, FinalizationContract>,
    /// Complete RHS batches selected once from saved concrete typing, indexed
    /// by their actual instruction coordinate. Never inferred by the live state.
    pub(super) rhs_mutations: HashMap<BodyKey, BodyRhsMutations>,
    /// Finite constructor recipes preserve exact retained address fields,
    /// variant payloads and default sequence initialization.
    /// The caller applies the prepared primitives without entering user code.
    pub(super) intrinsic_constructions: HashMap<BodyKey, Arc<SimpleStateFunction>>,
    /// Internal callable interfaces established during upper preparation.
    /// Absence is never interpreted as an independent public return contract.
    pub(super) inferred_returns: HashMap<BodyKey, crate::types::ReturnContract>,
    /// Existing primitive preconditions on a call result used as an acquired
    /// assignment destination or explicit temporary source. Later local return
    /// proofs must discharge each occurrence before publication.
    pub(super) position_results: std::collections::HashSet<(BodyKey, BlockId, usize)>,
}
impl EffectTable {
    /// Saved typed RHS update for one source instruction; this getter performs
    /// no type query, AST traversal or callee analysis.
    pub fn rhs_mutation(
        &self,
        body: &BodyKey,
        block: BlockId,
        instruction: usize,
    ) -> Option<&PreparedRhsMutation> {
        self.rhs_mutations.get(body)?.get(&(block, instruction))
    }
    pub fn get(&self, key: &BodyKey) -> Option<&CallableEffects> {
        self.entries.get(key).map(Arc::as_ref)
    }
    pub(crate) fn specializations(&self, declaration: NodeId) -> impl Iterator<Item = &BodyKey> {
        self.by_declaration.get(&declaration).into_iter().flatten()
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &CallableEffects> {
        self.entries.values().map(Arc::as_ref)
    }
    pub fn cleanup(&self, ty: TypeId) -> Option<&BodyKey> {
        self.cleanups.get(&ty)
    }
    pub fn contract(&self, key: &BodyKey) -> Option<&EffectContract> {
        self.contracts.get(key)
    }
    pub fn finalizer(&self, ty: TypeId) -> Option<&FinalizationContract> {
        self.finalizers.get(&ty)
    }
}

#[derive(Clone, Debug)]
pub struct BodyOwnership {
    pub effects: Arc<CallableEffects>,
    pub proof: Arc<GuardedBodyProof>,
}

/// Immutable, self-contained publication resource owned by Program.
#[derive(Debug)]
pub struct OwnershipInfo {
    pub(crate) type_generation: Arc<()>,
    pub(super) identities: Arc<OwnershipIdentities>,
    pub(super) shapes: ShapeTable,
    pub(super) effects: EffectTable,
    pub(super) bodies: HashMap<BodyKey, BodyOwnership>,
    pub(super) complete: bool,
    /// Exact invocation links for the declaration-first producer. None denotes
    /// the historical equation producer, never permission to mix both paths.
    pub(super) declared_calls: Option<Vec<ResolvedCallProofBinding>>,
}
impl EffectContract {
    /// Publication binds the simulation to the very local proof and frozen
    /// assumptions it checked. A certificate from a different round is stale.
    fn recursion_closed_for(&self, body: &BodyOwnership) -> bool {
        if !self.recursive {
            return true;
        }
        let (Some(fixed), Some(model)) = (&self.fixed_point, &self.equation_model) else {
            return false;
        };
        fixed.is_closed()
            && model.generation == fixed.generation
            && self.body_validations >= fixed.generation
            && Arc::ptr_eq(&model.proof, &body.proof)
            && Arc::ptr_eq(&model.program, &body.effects)
            && model.hypotheses.get(&body.proof.key)
                .is_some_and(|prior| prior.generation + 1 == model.generation)
            && body.proof.models.iter().all(|applied| {
                model.hypotheses.get(&applied.proof.key)
                    .is_some_and(|prior| Arc::ptr_eq(prior, applied))
            })
    }
}

impl OwnershipInfo {
    /// Exact invocation dependencies between the independently checked bodies.
    /// Local observation coordinates stay local; traversal follows these saved
    /// links instead of expecting expanded callee instructions in a caller.
    pub fn call_bindings(&self) -> impl Iterator<Item = &ResolvedCallProofBinding> {
        self.declared_calls.iter().flatten()
    }
    pub fn is_complete(&self) -> bool {
        if let Some(bindings) = &self.declared_calls {
            return self.complete
                && self.bodies.len() == self.effects.entries.len()
                && self.effects.finalizers.values().all(|finalizer| finalizer.proved)
                && self.bodies.values().all(|body| {
                    body.proof.contract_frontier
                        && self.effects.contract(&body.effects.key).is_some_and(|contract| {
                            contract.proved && contract.body_validations > 0
                                && contract.recursion_closed_for(body)
                                && contract.guarded_model.as_ref().is_some_and(|saved| Arc::ptr_eq(saved, &body.proof))
                                && body.effects.return_contract.as_ref().is_none_or(|declared| {
                                    contract.return_proof.as_ref().is_some_and(|certificate| {
                                        certificate.contract == *declared && Arc::ptr_eq(certificate.proof(), &body.proof)
                                    })
                                })
                        })
                        && body.proof.calls.iter().enumerate().all(|(invocation, call)| {
                            call.declared_signature && call.end.is_some()
                                && self.bodies.contains_key(&call.key)
                                && bindings.iter().filter(|binding| {
                                    binding.call.caller == body.effects.key && binding.call.invocation == invocation
                                        && binding.call.callee == call.key && binding.call.source == call.source
                                        && binding.call.caller_namespace == body.proof.identity_namespace
                                        && binding.callee_namespace == self.bodies[&call.key].proof.identity_namespace
                                }).count() == 1
                        })
                })
                && bindings.len() == self.bodies.values().map(|body| body.proof.calls.len()).sum::<usize>();
        }
        self.complete
            && self.effects.contracts.values().all(|contract| {
                contract.proved
                    && contract.state_function.as_ref().is_none_or(|function| {
                        contract.candidate.as_ref().is_some_and(|candidate| {
                            std::ptr::eq(candidate.as_ref(), function.function())
                        }) && contract
                            .guarded_model
                            .as_ref()
                            .is_some_and(|proof| Arc::ptr_eq(proof, function.proof()))
                    })
                    && (!contract.recursive
                        || contract.fixed_point.as_ref().is_some_and(|p| p.is_closed()))
            })
            && self.bodies.values().all(|body| {
                let declared = body
                    .effects
                    .return_contract
                    .as_ref()
                    .is_none_or(|declared| {
                        self.effects
                            .contract(&body.effects.key)
                            .and_then(|contract| contract.return_proof.as_ref())
                            .is_some_and(|certificate| {
                                certificate.contract == *declared
                                    && Arc::ptr_eq(certificate.proof(), &body.proof)
                            })
                    });
                declared
                    && body.proof.calls.iter().all(|call| {
                        call.state_function_assumption
                            .as_ref()
                            .is_none_or(|assumption| {
                                self.assumed_call_contract(call).is_some_and(|proved| {
                                    std::ptr::eq(proved.function(), assumption.as_ref())
                                })
                            })
                    })
            })
    }
    /// Resolve a deferred call receipt using already saved successful resources.
    /// This does not check/rebuild a callee or mutate the caller's proof.
    pub fn assumed_call_contract(
        &self,
        call: &GuardedCallResource,
    ) -> Option<&ValidatedStateFunction> {
        let candidate = call.state_function_assumption.as_ref()?;
        let contract = self.effects.contract(&call.key)?;
        let proved = contract.state_function.as_deref()?;
        (contract.proved
            && std::ptr::eq(proved.function(), candidate.as_ref())
            && self
                .bodies
                .get(&call.key)
                .is_some_and(|body| Arc::ptr_eq(&body.proof, proved.proof())))
        .then_some(proved)
    }
    pub fn identities(&self) -> &OwnershipIdentities {
        &self.identities
    }
    pub fn shapes(&self) -> &ShapeTable {
        &self.shapes
    }
    pub fn effects(&self) -> &EffectTable {
        &self.effects
    }
    pub fn body(&self, key: &BodyKey) -> Option<&BodyOwnership> {
        self.bodies.get(key)
    }
    pub fn bodies(&self) -> impl ExactSizeIterator<Item = &BodyOwnership> {
        self.bodies.values()
    }
}

#[cfg(test)]
pub(super) struct Invocation {
    pub outcomes: Vec<(FlowState, Vec<Action>)>,
    pub steps: Vec<FlowStep>,
    pub prefixes: Vec<EffectPrefix>,
    pub suspensions: Vec<SuspensionProof>,
}

#[cfg(test)]
impl FlowRunner<'_> {
    pub(super) fn invoke(
        &mut self,
        caller: &FlowState,
        node: NodeId,
        key: &BodyKey,
        arguments: &[Place],
        descriptor: Option<&Place>,
        output: SlotId,
        cleanup: &[SlotId],
    ) -> Result<Invocation, ValidationError> {
        if let Some(contract) = self.effects.and_then(|table| table.contracts.get(key)) {
            let mut invocation = Invocation {
                outcomes: vec![],
                steps: vec![],
                prefixes: vec![],
                suspensions: vec![],
            };
            for trace in contract
                .returns
                .values()
                .map(|outcome| &outcome.requirements)
                .chain(contract.prefixes.values())
            {
                let part = self.invoke_trace(
                    caller,
                    node,
                    key,
                    arguments,
                    descriptor,
                    output,
                    cleanup,
                    Some(trace),
                )?;
                invocation.outcomes.extend(part.outcomes);
                invocation.steps.extend(part.steps);
                invocation.suspensions.extend(part.suspensions);
                invocation.prefixes.extend(part.prefixes);
            }
            return Ok(invocation);
        }
        if self.call_stack.contains(key) {
            return Err(super::lowering::gap(
                "recursive invocation is missing its compiled effect contract",
            ));
        }
        self.invoke_trace(
            caller, node, key, arguments, descriptor, output, cleanup, None,
        )
    }

    pub(super) fn invoke_trace(
        &mut self,
        caller: &FlowState,
        node: NodeId,
        key: &BodyKey,
        arguments: &[Place],
        descriptor: Option<&Place>,
        output: SlotId,
        cleanup: &[SlotId],
        trace: Option<&EffectTrace>,
    ) -> Result<Invocation, ValidationError> {
        if caller.bindings.contains_key(&output) || caller.constants.contains_key(&output) {
            return Err(ValidationError::ImplementationGap(
                "call result slot is already live".into(),
            ));
        }
        let code = self
            .effects
            .and_then(|table| table.entries.get(key))
            .cloned()
            .ok_or_else(|| {
                ValidationError::ImplementationGap(format!(
                    "missing compiled ownership effects for {key:?}"
                ))
            })?;
        let ending = Self::ending_owners(caller, cleanup);
        let mut state = caller.clone();
        let mut entry_actions = self
            .engine
            .apply(
                &mut state.path,
                &Operation::EnterEffectScope(code.parameter_scope),
            )?
            .actions;
        let mut bindings = std::collections::BTreeMap::new();
        let mut constants = std::collections::BTreeMap::new();
        let mut argument = 0;
        for parameter in &code.parameters {
            let place = if parameter.descriptor {
                descriptor.ok_or_else(|| {
                    ValidationError::ImplementationGap("missing callable capture descriptor".into())
                })?
            } else {
                let place = arguments.get(argument).ok_or_else(|| {
                    ValidationError::ImplementationGap("missing actual argument position".into())
                })?;
                argument += 1;
                place
            };
            if let Operand::Constant(value) = caller.operand(place)? {
                if value.ty != parameter.ty {
                    return Err(ValidationError::TypeMismatch {
                        expected: parameter.ty,
                        actual: value.ty,
                    });
                }
                self.engine
                    .check_constant_acquisition(value, parameter.contract)?;
                constants.insert(parameter.slot, (value, state.path.scopes().len()));
                continue;
            }
            let region = caller.region(place)?;
            let (_, tree) = self.engine.resolve(&state.path, &region, false)?;
            let actual = self.engine.type_of(tree)?;
            if actual != parameter.ty {
                return Err(ValidationError::TypeMismatch {
                    expected: parameter.ty,
                    actual,
                });
            }
            let destination = self.engine.ids.fresh_label(parameter.origin);
            entry_actions.extend(
                self.engine
                    .apply(
                        &mut state.path,
                        &Operation::Move {
                            source: region,
                            destination,
                        },
                    )?
                    .actions,
            );
            bindings.insert(parameter.slot, destination);
        }
        if argument != arguments.len() {
            return Err(ValidationError::ImplementationGap(
                "extra actual ownership arguments".into(),
            ));
        }
        state.bindings = bindings.into();
        state.constants = constants.into();
        state.selections.clear();
        state.open_captures.clear();
        state.evidence.actions.clear();
        state.evidence.trace = EffectTrace::default();
        let mut stack = self.call_stack.clone();
        stack.push(key.clone());
        let mut runner = FlowRunner::new(Engine::new(
            self.engine.ids,
            self.engine.symbols,
            self.engine.types,
        ));
        runner.stream = self.stream.clone();
        runner.effects = self.effects;
        runner.call_stack = stack;
        runner.max_states = self.max_states;
        runner.suspension_base = self
            .suspension_base
            .or_else(|| code.is_async.then_some(caller.path.scopes().len()));
        let mut proof = if let Some(trace) = trace {
            runner.replay(trace, state)?
        } else {
            runner
                .run(&code.graph, state)
                .map_err(|error| error.error)?
        };
        for step in &mut proof.steps {
            step.calls.insert(0, node);
            if step.context.is_none() {
                step.context = Some(key.clone());
            }
        }
        let mut outcomes = vec![];
        let call = FlowInstruction::Invoke {
            callee: key.clone(),
            arguments: arguments.to_vec(),
            descriptor: descriptor.cloned(),
            output,
            cleanup: cleanup.to_vec(),
        };
        let prefixes = proof
            .prefixes
            .into_iter()
            .map(|prefix| {
                let mut trace = caller.evidence.trace.clone();
                trace.steps.push(TraceStep::Call {
                    node,
                    instruction: call.clone(),
                    body: Arc::new(prefix.trace),
                });
                EffectPrefix {
                    effects: prefix.effects,
                    trace,
                }
            })
            .collect();
        for exit in proof.exits {
            if exit.state.path.scopes().len() != caller.path.scopes().len()
                || exit.state.path.current_activation() != caller.path.current_activation()
            {
                return Err(ValidationError::ImplementationGap(
                    "effect program ended the wrong activation".into(),
                ));
            }
            let mut next = caller.clone();
            next.path = exit.state.path.clone();
            next.effects.reads = exit.state.effects.reads.clone();
            next.effects.writes = exit.state.effects.writes.clone();
            next.booleans = exit.state.booleans.clone();
            next.boolean_snapshots = exit.state.boolean_snapshots.clone();
            next.constant_fields = exit.state.constant_fields.clone();
            next.record_trace(TraceStep::Call {
                node,
                instruction: call.clone(),
                body: Arc::new(exit.evidence.trace.clone()),
            });
            let label = self.engine.ids.fresh_label(LabelOrigin::Temporary(node));
            let mut actions = entry_actions.clone();
            actions.extend(exit.evidence.actions.iter().cloned());
            if let Some(value) = exit.value {
                if let Some((constant, _)) = exit.state.constants.get(&value) {
                    if constant.ty != code.return_type {
                        return Err(ValidationError::TypeMismatch {
                            expected: code.return_type,
                            actual: constant.ty,
                        });
                    }
                    actions.extend(
                        self.engine
                            .finish_positions(&mut next.path, &ending, &[])?
                            .actions,
                    );
                    for slot in cleanup {
                        next.bindings.remove(slot);
                        next.constants.remove(slot);
                    }
                    next.bind_constant(output, *constant);
                    outcomes.push((next, actions));
                    continue;
                }
                let source = exit.state.bindings.get(&value).copied().ok_or_else(|| {
                    ValidationError::ImplementationGap("missing returned ownership position".into())
                })?;
                let region = Region::whole(source);
                let (_, tree) = self.engine.resolve(&next.path, &region, false)?;
                let actual = self.engine.type_of(tree)?;
                if actual != code.return_type {
                    return Err(ValidationError::TypeMismatch {
                        expected: code.return_type,
                        actual,
                    });
                }
                actions.extend(
                    self.engine
                        .apply(
                            &mut next.path,
                            &Operation::Move {
                                source: region,
                                destination: label,
                            },
                        )?
                        .actions,
                );
            } else {
                if !matches!(
                    self.engine.types.get(code.return_type),
                    Some(crate::types::Type::Unit)
                ) {
                    return Err(ValidationError::ImplementationGap(
                        "reachable exit does not satisfy the explicit return contract".into(),
                    ));
                }
                actions.extend(
                    self.engine
                        .apply(
                            &mut next.path,
                            &Operation::Create {
                                destination: label,
                                shape: ValueShape::leaf(code.return_type),
                            },
                        )?
                        .actions,
                );
            }
            actions.extend(
                self.engine
                    .finish_positions(&mut next.path, &ending, &[Region::whole(label)])?
                    .actions,
            );
            for slot in cleanup {
                next.bindings.remove(slot);
                next.constants.remove(slot);
            }
            next.bindings.insert(output, label);
            outcomes.push((next, actions));
        }
        Ok(Invocation {
            outcomes,
            steps: proof.lifetimes.steps,
            prefixes,
            suspensions: proof.lifetimes.suspensions,
        })
    }
}
