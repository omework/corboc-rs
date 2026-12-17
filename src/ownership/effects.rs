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
    pub graph: FlowGraph,
    pub origins: HashMap<BlockId, NodeId>,
    pub captures: Vec<SymbolId>,
    pub is_async: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectTable {
    pub(super) entries: HashMap<BodyKey, Arc<CallableEffects>>,
    pub(super) cleanups: HashMap<TypeId, BodyKey>,
    pub(super) contracts: HashMap<BodyKey, EffectContract>,
    pub(super) finalizers: HashMap<TypeId, FinalizationContract>,
}
impl EffectTable {
    pub fn get(&self, key: &BodyKey) -> Option<&CallableEffects> {
        self.entries.get(key).map(Arc::as_ref)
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyOwnership {
    pub effects: Arc<CallableEffects>,
    pub proof: FlowResult,
}

/// Immutable, self-contained publication resource owned by Program.
#[derive(Debug)]
pub struct OwnershipInfo {
    pub(crate) type_generation: Arc<()>,
    pub(super) identities: OwnershipIdentities,
    pub(super) shapes: ShapeTable,
    pub(super) effects: EffectTable,
    pub(super) bodies: HashMap<BodyKey, BodyOwnership>,
    pub(super) complete: bool,
}
impl OwnershipInfo {
    pub fn is_complete(&self) -> bool {
        self.complete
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

pub(super) struct Invocation {
    pub outcomes: Vec<(FlowState, Vec<Action>)>,
    pub steps: Vec<FlowStep>,
    pub prefixes: Vec<FlowState>,
    pub suspensions: Vec<SuspensionProof>,
}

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
            for trace in contract.returns.values().chain(contract.prefixes.values()) {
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
        state.bindings = bindings;
        state.constants = constants;
        state.selections.clear();
        state.history.clear();
        state.trace = EffectTrace::default();
        let mut stack = self.call_stack.clone();
        stack.push(key.clone());
        let mut runner = FlowRunner::new(Engine::new(
            self.engine.ids,
            self.engine.symbols,
            self.engine.types,
        ));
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
                let mut next = caller.clone();
                next.reads = prefix.reads;
                next.writes = prefix.writes;
                next.trace.steps.push(TraceStep::Call {
                    node,
                    instruction: call.clone(),
                    body: Arc::new(prefix.trace),
                });
                next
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
            next.path = exit.state.path;
            next.reads = exit.state.reads;
            next.writes = exit.state.writes;
            next.booleans = exit.state.booleans;
            next.constant_fields = exit.state.constant_fields;
            next.trace.steps.push(TraceStep::Call {
                node,
                instruction: call.clone(),
                body: Arc::new(exit.state.trace.clone()),
            });
            let label = self.engine.ids.fresh_label(LabelOrigin::Temporary(node));
            let mut actions = entry_actions.clone();
            actions.extend(exit.state.history);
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
            steps: proof.steps,
            prefixes,
            suspensions: proof.suspensions,
        })
    }
}
