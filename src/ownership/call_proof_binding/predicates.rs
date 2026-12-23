//! Entry predicate substitution keeps Boolean values separate from ownership
//! dispositions. Saved conditions retain their caller domain and conjunctions.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputPredicateKind {
    Boolean,
    Definitive,
    Alternative(crate::symbol::SymbolId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActualInputPredicate {
    Boolean(GuardId),
    Constant(ConstantValue),
    Predecessor(SavedPredecessor),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputPredicateBinding {
    pub input: InputRegion,
    pub kind: InputPredicateKind,
    /// The formal equation is in the local callee proof's domain.
    pub formal: GuardId,
    /// Actual equations/relationships are in the calling proof's domain.
    pub actuals: Vec<SavedResourceValue<ActualInputPredicate>>,
}

pub(super) fn resolve(
    call: &CallProofBinding,
    caller: &GuardedBodyProof,
    callee: &GuardedBodyProof,
    regions: &[InputRegionBinding],
) -> Result<Vec<InputPredicateBinding>, ValidationError> {
    let resources = &caller.resources;
    let mut bindings = vec![];
    for (input, &formal, kind) in callee
        .entry
        .initial_booleans
        .iter()
        .map(|(input, formal)| (input, formal, InputPredicateKind::Boolean))
        .chain(
            callee
                .entry
                .input_modes
                .iter()
                .map(|(input, formal)| (input, formal, InputPredicateKind::Definitive)),
        )
        .chain(callee.entry.initial_alternatives.iter().map(|((input, tag), formal)|
            (input, formal, InputPredicateKind::Alternative(*tag))))
    {
        callee
            .resources
            .guards
            .is_false(formal)
            .map_err(|_| gap("foreign formal input predicate"))?;
        let region = regions
            .iter()
            .find(|region| region.input == *input)
            .ok_or_else(|| gap("input predicate has no formal region"))?;
        let mut actuals = vec![];
        for actual in &region.actuals {
            let mut covering = vec![];
            match &actual.value {
                BoundValue::Constant(value) => {
                    if kind != InputPredicateKind::Boolean {
                        return Err(gap("constant has no ownership disposition"));
                    }
                    actuals.push(SavedResourceValue {
                        condition: actual.condition.clone(),
                        value: ActualInputPredicate::Constant(*value),
                    });
                    continue;
                }
                BoundValue::Owned { position, storage } => {
                    let values = match kind {
                        InputPredicateKind::Alternative(tag) => {
                            let values = resources.tags.at(&resources.guards, &(*storage, tag),
                                call.entry.point, call.source.when)
                                .map_err(|_| gap("invalid saved input variant"))?;
                            let selected = resources.guards.query_values::<(), GuardError>(resources.guards.truth(), |arena, _| {
                                let mut selected = arena.falsehood();
                                for &(under, ()) in &values {
                                    let under = resources.guards.import_same_domain(arena, under)?;
                                    selected = arena.or(selected, under)?;
                                }
                                // The value of the tag is stored as a Boolean
                                // formula, while the actual's presence remains
                                // a separate condition on this binding.
                                Ok(vec![(selected, ())])
                            }).map_err(|_| gap("invalid input variant equation"))?;
                            vec![(resources.guards.truth(), ActualInputPredicate::Boolean(selected[0].0))]
                        },
                        InputPredicateKind::Boolean => resources
                            .booleans
                            .at(
                                &resources.guards,
                                storage,
                                call.entry.point,
                                call.source.when,
                            )
                            .map_err(|_| gap("invalid saved input Boolean"))?
                            .into_iter()
                            .map(|(when, &value)| (when, ActualInputPredicate::Boolean(value)))
                            .collect::<Vec<_>>(),
                        InputPredicateKind::Definitive => resources
                            .predecessor
                            .at(
                                &resources.guards,
                                position,
                                call.entry.point,
                                call.source.when,
                            )
                            .map_err(|_| gap("invalid saved input predecessor"))?
                            .into_iter()
                            .map(|(when, value)| {
                                (when, ActualInputPredicate::Predecessor(value.clone()))
                            })
                            .collect(),
                    };
                    for (under, value) in values {
                        if let Some(condition) = actual
                            .condition
                            .and(&resources.guards, under)
                            .map_err(|_| gap("invalid input predicate guard"))?
                        {
                            covering.push(under);
                            actuals.push(SavedResourceValue { condition, value });
                        }
                    }
                }
            }
            if !actual
                .condition
                .covered_by(&resources.guards, &covering)
                .map_err(|_| gap("invalid input predicate coverage"))?
            {
                return Err(gap(
                    "input predicate is not bound on every actual region path",
                ));
            }
        }
        bindings.push(InputPredicateBinding {
            input: input.clone(),
            kind,
            formal,
            actuals,
        });
    }
    Ok(bindings)
}
