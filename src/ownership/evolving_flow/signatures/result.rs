//! Declared sources become resource memberships, never guessed payload fields.
//! Exact component locations are supplied by later successful local proofs.
use super::*;

pub(super) fn receipt(
    engine: &mut Engine<'_>, state: &mut EvolvingScopeState, source: &Place,
    ty: crate::types::TypeId, output: SlotId, origin: LabelOrigin,
) -> Result<Vec<EvolvingAction>, ValidationError> {
    let when = state.reachable();
    let values = engine.operand_evolving(state, source)?;
    let mut actions = vec![];
    for (under, value) in values.guarded_values(&mut state.guards, when).map_err(guard_error)? {
        state.set_reachable(under).map_err(state_error)?;
        let value = match value {
            Some(Operand::Constant(_)) if engine.is_scalar(ty) => ValueInit::Copy(source.clone()),
            _ if source.path.is_empty() => ValueInit::Move(source.clone()),
            _ => ValueInit::Acquire { source: source.clone(), contract: crate::types::ParameterContract { retain: false, read: false, send: false } },
        };
        actions.extend(engine.bind_value_evolving(state, output, origin, &value)?.actions);
    }
    state.set_reachable(when).map_err(state_error)?;
    Ok(actions)
}

pub(super) fn bind(
    engine: &mut Engine<'_>, state: &mut EvolvingScopeState, shape: &ValueShape,
    shapes: &ShapeTable, key: &BodyKey, constructed: bool,
    sources: &[(crate::types::TypeId, Place)], output: SlotId,
    next: &mut usize, origin: LabelOrigin,
) -> Result<Vec<EvolvingAction>, ValidationError> {
    let when = state.reachable();
    let whole = if constructed { vec![] } else {
        sources.iter().enumerate().filter(|(_, (ty, _))| *ty == shape.ty)
            .map(|(index, _)| index).collect::<Vec<_>>()
    };
    let containing = constructed || whole.is_empty() || contains_own_type(shape, shapes, engine.types)?;
    let mut remaining = when;
    let mut choices = vec![];
    for (offset, &primary) in whole.iter().enumerate() {
        let under = if !containing && offset + 1 == whole.len() { remaining } else {
            let selected = state.declared_root_predicate(key.clone(), primary);
            state.guards.and(remaining, selected).map_err(guard_error)?
        };
        let outside = state.guards.not(under).map_err(guard_error)?;
        remaining = state.guards.and(remaining, outside).map_err(guard_error)?;
        choices.push((under, Some(primary)));
    }
    if containing { choices.push((remaining, None)); }
    let mut actions = vec![];
    for (under, primary) in choices {
        if state.guards.is_false(under).map_err(guard_error)? { continue; }
        state.set_reachable(under).map_err(state_error)?;
        // A whole returned position retains its root debt. A fresh containing
        // root holds the resources as members. Both use the same guard domain;
        // this partitions one binding, never duplicates a whole scope state.
        if let Some(index) = primary {
            actions.extend(receipt(engine, state, &sources[index].1, shape.ty, output, origin)?);
        } else {
            actions.extend(engine.bind_value_evolving(state, output, origin, &ValueInit::Fresh(shape.clone()))?.actions);
        }
        for (index, (ty, source)) in sources.iter().enumerate() {
            if Some(index) == primary { continue; }
            let slot = SlotId(*next); *next += 1;
            actions.extend(receipt(engine, state, source, *ty, slot, origin)?);
            actions.extend(engine.hold_resource_evolving(state, &Place::whole(output), &Place::whole(slot))?.actions);
        }
    }
    state.set_reachable(when).map_err(state_error)?;
    Ok(actions)
}

/// Read the already prepared storage schema, including explicit sequence
/// storage. No source spelling, type-name exception or layout pass is used.
fn contains_own_type(
    shape: &ValueShape,
    shapes: &ShapeTable,
    types: &crate::types::TypeTable,
) -> Result<bool, ValidationError> {
    let mut pending = shape
        .children
        .values()
        .map(|child| child.ty)
        .collect::<Vec<_>>();
    if let Some(crate::types::Type::Sequence(element)) = types.get(shape.ty) {
        pending.push(*element);
    }
    let mut seen = std::collections::BTreeSet::new();
    while let Some(ty) = pending.pop() {
        if ty == shape.ty {
            return Ok(true);
        }
        if !seen.insert(ty) {
            continue;
        }
        if let Some(crate::types::Type::Sequence(element)) = types.get(ty) {
            pending.push(*element);
        }
        if let Some(child) = shapes.get(ty) {
            pending.extend(child.children.values().map(|child| child.ty));
        } else if !matches!(
            types.get(ty),
            Some(
                crate::types::Type::Builtin(_)
                    | crate::types::Type::Unit
                    | crate::types::Type::Address(_)
            )
        ) {
            return Err(gap(
                "missing saved nested storage schema for a return source",
            ));
        }
    }
    Ok(false)
}
