//! Prepare unique projections once per typed body. A key is useful only
//! when the body is confined to the declared element. Calls substitute
//! saved arguments, never the callee's implementation.
use super::*;
use crate::{
    ast::{self, Expression as E, Identified},
    constant_eval::{ConstantData, ConstantValue as Scalar, arithmetic},
    numeric_validator::NumericLiteralValue,
    symbol::SymbolId,
    types::{AcquisitionKey as Key, ReturnSource, TypeId},
};

fn literal(program: &Program, body: &BodyKey, node: NodeId) -> Option<u64> {
    let v = program
        .body_types()
        .get(body)
        .and_then(|b| b.numeric.get(node))
        .or_else(|| program.numeric_values().get(node))?;
    match v.literal {
        NumericLiteralValue::Integer(n) if !v.negative => Some(n),
        _ => None,
    }
}

fn matches_key(
    program: &Program,
    code: &CallableEffects,
    key: &Key,
    expr: &E,
    inputs: &mut HashSet<SymbolId>,
) -> bool {
    let Some(node) = expr.node_id() else {
        return false;
    };
    match (key, expr) {
        (Key::Integer(n), E::Literal(_)) => literal(program, &code.key, node) == Some(*n),
        (Key::Input(i), E::Name(_)) => {
            let LabelOrigin::Binding(symbol) = code.parameters[*i].origin else {
                return false;
            };
            inputs.insert(symbol);
            program.resolutions().get(node) == Some(symbol)
        }
        (Key::Constant(s), E::Name(_)) => program.resolutions().get(node) == Some(*s),
        (Key::Binary(op, l, r), E::Binary(b)) => {
            b.operator.kind == *op
                && matches_key(program, code, l, &b.left, inputs)
                && matches_key(program, code, r, &b.right, inputs)
        }
        _ => false,
    }
}

fn verify(
    program: &Program,
    types: &TypeTable,
    shapes: &ShapeTable,
    code: &CallableEffects,
    spec: &ReturnSource,
    key: &Key,
) -> Result<(), ValidationError> {
    use ValidationError::InvalidUniqueSelection as Invalid;
    let parameter = &code.parameters[spec.parameter];
    let LabelOrigin::Binding(symbol) = parameter.origin else {
        return Err(Invalid("missing input binding"));
    };
    if parameter.contract.retain || !spec.partial {
        return Err(Invalid("unique requires a temporary partial input"));
    }
    let mut root = shapes
        .get(parameter.ty)
        .ok_or(Invalid("missing input schema"))?;
    let mut path = vec![];
    for &field in &spec.fields {
        let component = Component::Field(field);
        root = root
            .children
            .get(&component)
            .ok_or(Invalid("missing sequence field"))?;
        path.push(Projection::Static(component));
    }
    let mut sequences = HashSet::new();
    let mut pending = vec![(root, path)];
    while let Some((shape, path)) = pending.pop() {
        if matches!(types.get(shape.ty),Some(Type::Sequence(item)) if *item == code.return_type) {
            sequences.insert(path);
            continue;
        }
        for (&field, child) in &shape.children {
            let mut nested = path.clone();
            nested.push(Projection::Static(field));
            pending.push((child, nested));
        }
    }
    if sequences.is_empty() {
        return Err(Invalid("unique requires an indexed element result"));
    }
    let mut verified = HashSet::new();
    let mut inputs = HashSet::from([symbol]);
    for located in code.graph.blocks.iter().flat_map(|b| &b.instructions) {
        if let FlowInstruction::SequenceIndex {
            source, selection, ..
        } = &located.instruction
            && source.slot == parameter.slot
        {
            let index = program
                .node(*selection)
                .and_then(|n| n.as_any().downcast_ref::<ast::IndexExpression>())
                .ok_or(Invalid("missing typed selection"))?;
            if !sequences.contains(&source.path)
                || !matches_key(program, code, key, &index.index, &mut inputs)
            {
                return Err(Invalid(
                    "selected index differs from the declared unique key",
                ));
            }
            verified.insert(*selection);
        }
    }
    if verified.is_empty() {
        return Err(Invalid("no matching indexed selection"));
    }

    // A second use outside a verified projection could mutate an input
    // before selection or observe a different, currently masked element.
    let decl = program
        .node(code.key.declaration)
        .ok_or(Invalid("missing callable declaration"))?
        .as_any();
    let root = decl
        .downcast_ref::<ast::FunctionDefinition>()
        .and_then(|f| f.body.node_id())
        .or_else(|| {
            decl.downcast_ref::<ast::MethodDefinition>()
                .and_then(|m| m.body.node_id())
        })
        .ok_or(Invalid("missing callable body"))?;
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if verified.contains(&node) {
            continue;
        }
        if program
            .resolutions()
            .get(node)
            .is_some_and(|s| inputs.contains(&s))
        {
            return Err(Invalid(
                "use of the sequence or key outside the verified projection",
            ));
        }
        pending.extend(program.children(node).unwrap_or_default());
    }
    Ok(())
}

fn checked(
    program: &Program,
    ty: TypeId,
    op: ast::BinaryOperatorKind,
    a: u64,
    b: u64,
) -> Option<u64> {
    let scalar = |n: u64| Scalar {
        ty,
        data: ConstantData::Integer(n.into()),
    };
    let value = arithmetic::binary(program.types(), ty, op, scalar(a), scalar(b)).ok()?;
    arithmetic::validate(program.types(), ty, &value).ok()?;
    let ConstantData::Integer(n) = value else {
        return None;
    };
    n.try_into().ok()
}

// Only facts available before constant evaluation may establish disjointness.
// Mutable names, layout queries and unproved arithmetic stay unknown.
fn known(program: &Program, body: &BodyKey, expr: &E) -> Option<u64> {
    let node = expr.node_id()?;
    match expr {
        E::Literal(_) => literal(program, body, node),
        E::Binary(b) => {
            let ty = program
                .body_types()
                .get(body)
                .and_then(|c| c.type_of(node))
                .or_else(|| program.type_of(node))?;
            checked(
                program,
                ty,
                b.operator.kind,
                known(program, body, &b.left)?,
                known(program, body, &b.right)?,
            )
        }
        E::Name(_) => constant(program, body, program.resolutions().get(node)?),
        _ => None,
    }
}

fn constant(program: &Program, body: &BodyKey, symbol: SymbolId) -> Option<u64> {
    let decl = program.symbols().symbol(symbol)?.declaration;
    let constant = program
        .node(decl)?
        .as_any()
        .downcast_ref::<ast::ConstantDefinition>()?;
    if constant.header.configurable.is_some() {
        return None;
    }
    literal(program, body, constant.value.node_id()?)
}

fn substitute(
    program: &Program,
    body: &BodyKey,
    node: NodeId,
    callee: &CallableEffects,
    index_type: TypeId,
    key: &Key,
) -> Option<u64> {
    let call = program.node(node)?.as_any();
    match key {
        Key::Input(i) => {
            if let Some(c) = call.downcast_ref::<ast::CallExpression>() {
                let offset = callee.parameters.len().checked_sub(c.arguments.len())?;
                known(
                    program,
                    body,
                    &c.arguments.get(i.checked_sub(offset)?)?.value,
                )
            } else if *i == 1 {
                known(
                    program,
                    body,
                    &call.downcast_ref::<ast::IndexExpression>()?.index,
                )
            } else {
                None
            }
        }
        Key::Integer(n) => Some(*n),
        Key::Constant(s) => constant(program, body, *s),
        Key::Binary(op, l, r) => checked(
            program,
            index_type,
            *op,
            substitute(program, body, node, callee, index_type, l)?,
            substitute(program, body, node, callee, index_type, r)?,
        ),
    }
}

pub(super) fn prepare(
    program: &Program,
    types: &TypeTable,
    shapes: &ShapeTable,
    effects: &mut EffectTable,
) -> Result<(), (NodeId, ValidationError)> {
    let mut keyed = HashMap::new();
    for (body, code) in &effects.entries {
        for source in code
            .return_contract
            .iter()
            .flat_map(|c| c.alternatives.iter().flatten())
        {
            if let Some(key) = &source.unique {
                verify(program, types, shapes, code, source, key)
                    .map_err(|e| (body.declaration, e))?;
                keyed
                    .entry(body)
                    .or_insert_with(Vec::new)
                    .push((source.parameter, key));
            }
        }
    }
    if keyed.is_empty() {
        return Ok(());
    }
    // A built-in SequenceIndex is typed as usize, including all its
    // checked integer subexpressions. Other integer parameters of the
    // function have no bearing on the width of this key.
    let index_type = program.types().iter().find_map(|(id, ty)| {
        matches!(ty, Type::Builtin(ast::BuiltinTypeKind::Usize)).then_some(id)
    });
    for (body, code) in &effects.entries {
        let mut prepared = HashMap::new();
        for located in code
            .graph
            .blocks
            .iter()
            .flat_map(|block| &block.instructions)
        {
            if let FlowInstruction::Bind {
                slot,
                origin: LabelOrigin::Temporary(node),
                value: ValueInit::Acquire { source, .. },
            } = &located.instruction
                && source.path.is_empty()
            {
                prepared.insert((*node, *slot), source.slot);
            }
            let FlowInstruction::Invoke {
                callee, arguments, ..
            } = &located.instruction
            else {
                continue;
            };
            let Some(keys) = keyed.get(callee) else {
                continue;
            };
            for &(parameter, key) in keys {
                let Some(argument) = arguments.get(parameter) else {
                    return Err((
                        located.node,
                        ValidationError::InvalidUniqueSelection("missing selection argument"),
                    ));
                };
                // Index syntax freezes the receiver before evaluating the
                // key. Include both receipts of that same invocation.
                let mut slot = argument.slot;
                effects.selection_arguments.insert((body.clone(), slot));
                while let Some(&earlier) = prepared.get(&(located.node, slot)) {
                    if !prepared.contains_key(&(located.node, earlier))
                        || !effects.selection_arguments.insert((body.clone(), earlier))
                    {
                        break;
                    }
                    slot = earlier;
                }
                if let Some(ty) = index_type
                    && let Some(index) = substitute(
                        program,
                        body,
                        located.node,
                        &effects.entries[callee],
                        ty,
                        key,
                    )
                {
                    effects
                        .selection_keys
                        .insert((body.clone(), located.node, parameter), index);
                }
            }
        }
    }
    Ok(())
}
