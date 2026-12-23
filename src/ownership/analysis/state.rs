//! Main-first local validation through saved signatures and the common evolving
//! kernel. This stage API returns no instruction history or physical proof and
//! must not be used as OwnershipInfo by memory planning or native emission.
use super::*;

#[derive(Clone, Debug, Default)]
pub struct StateOwnershipValidation {
    pub bodies: usize,
    pub levels: usize,
    pub instructions: usize,
    pub finalizers: usize,
}

impl OwnershipAnalyzer {
    /// The mutation-stage endpoint. Reuses ordinary successful typing and shared
    /// preparation. It never falls back to resolve() or publishes its legacy
    /// proof resource. Unrepresented interfaces stop this endpoint explicitly.
    pub fn check_mutations(
        &self,
        program: &Program,
    ) -> Result<StateOwnershipValidation, Vec<OwnershipError>> {
        let _stage = crate::timing::Span::new("ownership.state");
        let report = |declaration, node, error| ownership_error(program, declaration, node, error);
        let mut prepared = prepare(program, &report)?;
        prepared.effects.generate_finalizers(&prepared.shapes);
        let roots = super::super::levels::LevelDraft::roots(program, &prepared.keys);
        let mut levels = CallableLevels::new(prepared.keys.iter().cloned(), roots)
            .map_err(|error| vec![report(None, None, CallableLevels::error(error))])?;
        let mut result = StateOwnershipValidation::default();
        loop {
            let _level =
                crate::timing::Span::new(&format!("ownership.state.level.{}", levels.level()));
            let frontier = levels.frontier().to_vec();
            if !frontier.is_empty() {
                result.levels += 1;
            }
            for key in frontier {
                let _body = crate::timing::Span::new(&format!(
                    "ownership.state.body.{}",
                    key.declaration.index()
                ));
                let code = prepared.effects.entries[&key].clone();
                prepare_body_schemas(program, &mut prepared.types, &mut prepared.shapes, &code)
                    .map_err(|error| {
                        vec![report(Some(key.declaration), Some(key.declaration), error)]
                    })?;
                let mut ids = OwnershipIdentities::new();
                let mut engine =
                    Engine::ownership_only(&mut ids, program.symbols(), &prepared.types);
                let entry = engine
                    .body_entry_mutations(&code, &prepared.shapes)
                    .map_err(|error| {
                        vec![report(Some(key.declaration), Some(key.declaration), error)]
                    })?;
                let mut runner = EvolvingFlowRunner::new(
                    &prepared.effects,
                    |_: &Engine<'_>,
                     _: &mut EvolvingScopeState,
                     _: &EvolvingFlowPoint,
                     _: StoragePointId,
                     _: EvolvingFlowEvent| Ok(()),
                );
                let checked = runner
                    .run_mutations(&mut engine, &code, entry, &prepared.shapes)
                    .map_err(|error| {
                        vec![report(
                            Some(key.declaration),
                            error.node.or(Some(key.declaration)),
                            error.error,
                        )]
                    })?;
                for callee in &checked.callees {
                    levels.collect_state_callee(&key, callee).map_err(|error| {
                        vec![report(
                            Some(key.declaration),
                            Some(key.declaration),
                            CallableLevels::error(error),
                        )]
                    })?;
                }
                levels.complete_state_body(&checked).map_err(|error| {
                    vec![report(
                        Some(key.declaration),
                        Some(key.declaration),
                        CallableLevels::error(error),
                    )]
                })?;
                result.bodies += 1;
                result.instructions += checked.visited;
            }
            if !levels
                .advance()
                .map_err(|error| vec![report(None, None, CallableLevels::error(error))])?
                && !levels
                    .seed_remaining()
                    .map_err(|error| vec![report(None, None, CallableLevels::error(error))])?
            {
                break;
            }
        }
        if !levels.all_bodies_checked() {
            return Err(vec![report(
                None,
                None,
                lowering::gap("ownership state frontier has unchecked bodies"),
            )]);
        }
        // Generated finalizers use the same local dispatcher. No physical proof
        // or caller environment is retained after their checks complete.
        let unit = prepared.types.intern(Type::Unit).map_err(|_| {
            vec![report(
                None,
                None,
                lowering::gap("missing finalizer unit type"),
            )]
        })?;
        let mut shapes = prepared
            .shapes
            .iter()
            .map(|(_, shape)| shape.clone())
            .collect::<Vec<_>>();
        shapes.sort_by_key(|shape| shape.ty);
        for shape in shapes {
            let code = finalizer_program(program, unit, shape);
            let mut ids = OwnershipIdentities::new();
            let mut engine = Engine::ownership_only(&mut ids, program.symbols(), &prepared.types);
            let entry = engine
                .body_entry_mutations(&code, &ShapeTable::default())
                .map_err(|error| vec![report(None, None, error)])?;
            let mut runner = EvolvingFlowRunner::new(
                &prepared.effects,
                |_: &Engine<'_>,
                 _: &mut EvolvingScopeState,
                 _: &EvolvingFlowPoint,
                 _: StoragePointId,
                 _: EvolvingFlowEvent| Ok(()),
            );
            let checked = runner
                .run_mutations(&mut engine, &code, entry, &prepared.shapes)
                .map_err(|error| vec![report(None, error.node, error.error)])?;
            if checked
                .callees
                .iter()
                .any(|key| levels.body_level(key).is_none())
            {
                return Err(vec![report(
                    None,
                    None,
                    lowering::gap("finalizer references an unchecked callable interface"),
                )]);
            }
            result.finalizers += 1;
        }
        Ok(result)
    }
}

pub(super) fn finalizer_program(
    program: &Program,
    unit: crate::types::TypeId,
    shape: ValueShape,
) -> CallableEffects {
    let node = program.root_node();
    CallableEffects {
        key: BodyKey {
            declaration: node,
            arguments: vec![],
        },
        parameter_scope: program.root_scope(),
        parameters: vec![],
        return_type: unit,
        graph: FlowGraph {
            entry: BlockId(0),
            blocks: vec![FlowBlock {
                instructions: vec![
                    LocatedInstruction {
                        node,
                        instruction: FlowInstruction::Bind {
                            slot: SlotId(0),
                            origin: LabelOrigin::Temporary(node),
                            value: ValueInit::Fresh(shape),
                        },
                    },
                    LocatedInstruction {
                        node,
                        instruction: FlowInstruction::Finalize(Place::whole(SlotId(0))),
                    },
                ],
                terminator: Terminator::Exit {
                    unwind: 1,
                    value: None,
                },
            }],
        },
        origins: HashMap::new(),
        captures: vec![],
        is_async: false,
        return_contract: None,
    }
}

#[cfg(test)]
mod tests;
