//! Validates concrete generic instantiations using saved prototype constraints.
use crate::{
    ast::{self, NodeId, Span},
    program::Program,
    symbol::SymbolId,
    types::{self, Substitution, TypeId},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt,
};
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BodyKey {
    pub declaration: NodeId,
    pub arguments: Vec<(SymbolId, TypeId)>,
}
impl BodyKey {
    fn new(declaration: NodeId, substitution: &Substitution) -> Self {
        let mut arguments: Vec<_> = substitution.iter().collect();
        arguments.sort_by_key(|&(s, _)| s);
        Self {
            declaration,
            arguments,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyTyping {
    pub key: BodyKey,
    pub requested_at: NodeId,
    pub return_type: Option<TypeId>,
    pub node_types: HashMap<NodeId, TypeId>,
    pub symbol_types: HashMap<SymbolId, TypeId>,
    pub expressions: types::ExpressionTypeTable,
    pub operators: types::OperatorTypeTable,
    pub members: types::MemberTable,
    pub callables: types::CallableTable,
    pub calls: types::CallTable,
    pub values: types::ValueTable,
    pub numeric: crate::numeric_validator::NumericTable,
}
impl BodyTyping {
    pub fn type_of(&self, node: NodeId) -> Option<TypeId> {
        self.node_types.get(&node).copied()
    }
    pub fn type_of_symbol(&self, symbol: SymbolId) -> Option<TypeId> {
        self.symbol_types.get(&symbol).copied()
    }
}
#[derive(Clone, Debug, Default)]
pub struct BodyTable {
    pub(crate) contexts: HashMap<BodyKey, BodyTyping>,
    // Store each concrete key once. Multiple bodies can type the same syntax.
    keys: Vec<BodyKey>,
    by_declaration: HashMap<NodeId, Vec<usize>>,
    by_node: HashMap<NodeId, Vec<usize>>,
    pub(crate) templates: HashSet<NodeId>,
    pub(crate) in_template: Vec<bool>,
    pub(crate) complete: bool,
}
// Derived lookup order follows this table's context iteration order.
// It does not participate in semantic equality between separate runs.
impl PartialEq for BodyTable {
    fn eq(&self, other: &Self) -> bool {
        self.contexts == other.contexts
            && self.templates == other.templates
            && self.complete == other.complete
    }
}
impl Eq for BodyTable {}

impl BodyTable {
    pub fn get(&self, key: &BodyKey) -> Option<&BodyTyping> {
        self.contexts.get(key)
    }
    pub fn contexts(&self) -> impl ExactSizeIterator<Item = &BodyTyping> {
        self.contexts.values()
    }
    fn index_contexts(&mut self, program: &Program) {
        // Preorder guarantees that the parent's classification is final.
        for node in program.node_ids() {
            let inherited = program
                .parent(node)
                .is_some_and(|id| self.in_template[id.index()]);
            let template = inherited
                || self.templates.contains(&node)
                || (program.declared_symbols(node).is_some_and(|ids| {
                    ids.iter().any(|&s| {
                        !program
                            .symbols()
                            .symbol(s)
                            .unwrap()
                            .generic_parameters
                            .is_empty()
                    })
                }) && program.node(node).is_some_and(|n| {
                    n.as_any().is::<ast::StructDefinition>()
                        || n.as_any().is::<ast::EnumDefinition>()
                }));
            self.in_template.push(template);
        }
        for body in self.contexts.values() {
            let index = self.keys.len();
            self.keys.push(body.key.clone());
            self.by_declaration
                .entry(body.key.declaration)
                .or_default()
                .push(index);
            for &node in body.node_types.keys() {
                self.by_node.entry(node).or_default().push(index);
            }
        }
    }

    pub(crate) fn for_node(&self, node: NodeId) -> impl Iterator<Item = &BodyTyping> {
        self.by_node
            .get(&node)
            .into_iter()
            .flatten()
            .map(|&i| &self.contexts[&self.keys[i]])
    }

    pub(crate) fn specialized(
        &self,
        declaration: NodeId,
        env: &Substitution,
    ) -> Option<&BodyTyping> {
        self.by_declaration
            .get(&declaration)?
            .iter()
            .map(|&i| &self.contexts[&self.keys[i]])
            .find(|body| {
                body.key
                    .arguments
                    .iter()
                    .all(|&(s, t)| env.get(s) == Some(t))
            })
    }

    pub fn templates(&self) -> impl ExactSizeIterator<Item = &NodeId> {
        self.templates.iter()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BodyErrorKind {
    NumericValuesRequired,
    InferenceRequired,
    Instantiation(Vec<String>),
    Unresolved(Vec<NodeId>),
    NominalOperator,
    MissingTarget,
    RecursiveExpansion,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyError {
    pub node_id: NodeId,
    pub span: Span,
    pub context: Option<BodyKey>,
    pub kind: BodyErrorKind,
}
impl fmt::Display for BodyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: body typing: {:?}",
            self.span.line, self.span.column, self.kind
        )
    }
}
impl std::error::Error for BodyError {}
#[derive(Clone, Copy, Debug, Default)]
pub struct BodyTyper;
impl BodyTyper {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<BodyError>> {
        let error = |node, context, kind| BodyError {
            node_id: node,
            span: program.node(node).unwrap().span(),
            context,
            kind,
        };
        if !program.has_numeric_values() {
            return Err(vec![error(
                program.root_node(),
                None,
                BodyErrorKind::NumericValuesRequired,
            )]);
        }
        let Some(baseline) = program.expression_types().inference.as_deref().cloned() else {
            return Err(vec![error(
                program.root_node(),
                None,
                BodyErrorKind::InferenceRequired,
            )]);
        };
        let mut output = BodyTable::default();
        for signature in program.signatures().functions() {
            let Some(node) = program.node(signature.declaration) else {
                continue;
            };
            if !node.as_any().is::<ast::FunctionDefinition>()
                && !node.as_any().is::<ast::MethodDefinition>()
                && !node.as_any().is::<ast::ConstructorDefinition>()
            {
                continue;
            }
            if !signature.generic_parameters.is_empty()
                || owner_parameters(program, signature.declaration)
            {
                output.templates.insert(signature.declaration);
            }
        }
        let mut queue = VecDeque::new();
        for specialization in program.generics().specializations() {
            enqueue_type(
                program,
                program.types(),
                specialization.ty,
                &Substitution::default(),
                &mut queue,
                0,
            );
        }

        for call in program
            .call_types()
            .resolved()
            .chain(program.member_types().dereferences.values().flatten())
        {
            enqueue(program, program.types(), call, &mut queue, 0);
        }
        // A layout query can instantiate a generated future without a call.
        for (_, query) in program.expression_types().layout_queries() {
            enqueue_type(
                program,
                program.types(),
                query.target,
                &Substitution::default(),
                &mut queue,
                0,
            );
        }
        let mut seen = HashSet::new();
        let mut types = program.types().clone();
        while let Some((key, substitution, requested_at, depth)) = queue.pop_front() {
            if !seen.insert(key.clone()) {
                continue;
            }
            if depth > 128 {
                return Err(vec![error(
                    requested_at,
                    Some(key),
                    BodyErrorKind::RecursiveExpansion,
                )]);
            }
            let draft = types::execution::analyze_context(
                program,
                baseline.clone(),
                true,
                Some(types::execution::Context {
                    root: key.declaration,
                    substitution,
                    types: types.clone(),
                }),
            )
            .map_err(|errors| {
                vec![error(
                    requested_at,
                    Some(key.clone()),
                    BodyErrorKind::Instantiation(
                        errors.into_iter().map(|e| e.to_string()).collect(),
                    ),
                )]
            })?;
            let types::execution::Draft {
                types: materialized,
                expressions,
                operators,
                members,
                callables,
                calls,
                values,
                nodes,
                symbols,
                equalities,
            } = draft;
            types = materialized;
            if let Some(op)=operators.deferred().find(|op|matches!(&op.reason,types::PendingOperator::Capability(types) if !types.is_empty())){return Err(vec![error(op.node_id,Some(key),BodyErrorKind::NominalOperator)]);}
            let mut pending: Vec<_> = expressions
                .deferred()
                .map(|e| e.node_id)
                .chain(equalities)
                .collect();
            pending.sort();
            pending.dedup();
            if !pending.is_empty() {
                return Err(vec![error(
                    pending[0],
                    Some(key),
                    BodyErrorKind::Unresolved(pending),
                )]);
            }
            for table in [calls.features(), callables.features()] {
                if let Some(check) = table.deferred().find(|c| {
                    program.within(c.key.node_id, key.declaration)
                        && !types::inference::dependent(&types, c.actual)
                        && !c
                            .substitution
                            .iter()
                            .any(|(_, t)| types::inference::dependent(&types, t))
                }) {
                    return Err(vec![error(
                        check.key.node_id,
                        Some(key),
                        BodyErrorKind::Instantiation(vec![format!(
                            "unsupported concrete feature requirement: {:?}",
                            check.status
                        )]),
                    )]);
                }
            }
            let numeric =
                crate::numeric_validator::analyze(program, &types, &nodes, Some(key.declaration))
                    .map_err(|errors| {
                    vec![error(
                        requested_at,
                        Some(key.clone()),
                        BodyErrorKind::Instantiation(
                            errors.into_iter().map(|e| e.to_string()).collect(),
                        ),
                    )]
                })?;
            if numeric
                .deferred()
                .any(|(_, p)| matches!(p, crate::numeric_validator::PendingNumeric::Target))
            {
                return Err(vec![error(
                    requested_at,
                    Some(key),
                    BodyErrorKind::MissingTarget,
                )]);
            }
            for call in calls
                .resolved()
                .chain(members.dereferences.values().flatten())
            {
                enqueue(program, &types, call, &mut queue, depth + 1);
            }
            let mut surrounding = Substitution::default();
            for &(symbol, ty) in &key.arguments {
                surrounding.insert(symbol, ty);
            }
            for &ty in nodes.values() {
                enqueue_type(program, &types, ty, &surrounding, &mut queue, depth + 1);
            }
            for path in callables.static_paths() {
                enqueue_type(
                    program,
                    &types,
                    path.owner,
                    &surrounding,
                    &mut queue,
                    depth + 1,
                );
            }

            let return_type =
                if let Some(signature) = program.signatures().function_at(key.declaration) {
                    let mut env = Substitution::default();
                    for &(symbol, ty) in &key.arguments {
                        env.insert(symbol, ty);
                    }
                    Some(
                        env.apply_inner(
                            &mut types,
                            program.function_return_type(signature.symbol).unwrap(),
                            &mut HashMap::new(),
                        )
                        .map_err(|e| {
                            vec![error(
                                requested_at,
                                Some(key.clone()),
                                BodyErrorKind::Instantiation(vec![e.to_string()]),
                            )]
                        })?,
                    )
                } else {
                    None
                };
            output.contexts.insert(
                key.clone(),
                BodyTyping {
                    key,
                    requested_at,
                    return_type,
                    node_types: nodes,
                    symbol_types: symbols,
                    expressions,
                    operators,
                    members,
                    callables,
                    calls,
                    values,
                    numeric,
                },
            );
        }
        output.index_contexts(program);
        output.complete = true;
        program.install_body_types(types, output);
        Ok(())
    }
}
fn enqueue_type(
    program: &Program,
    types: &types::TypeTable,
    ty: TypeId,
    surrounding: &Substitution,
    queue: &mut VecDeque<(BodyKey, Substitution, NodeId, usize)>,
    depth: usize,
) {
    match types.get(ty).unwrap() {
        types::Type::Partial { base, .. } => {
            enqueue_type(program, types, *base, surrounding, queue, depth);
            return;
        }
        types::Type::Sequence(element) => {
            enqueue_type(program, types, *element, surrounding, queue, depth);
            return;
        }
        types::Type::Tuple(elements) => {
            for &child in elements {
                enqueue_type(program, types, child, surrounding, queue, depth);
            }
            return;
        }
        types::Type::Callable(c) | types::Type::Future(c) => {
            if matches!(types.get(ty), Some(types::Type::Future(_)))
                && !types::inference::dependent(types, ty)
                && !c.arguments.is_empty()
            {
                let mut environment = Substitution::default();
                for &(symbol, ty) in &c.arguments {
                    environment.insert(symbol, ty);
                }
                queue.push_back((
                    BodyKey::new(c.declaration, &environment),
                    environment,
                    c.declaration,
                    depth,
                ));
            }
            for &child in c
                .parameters
                .iter()
                .chain([&c.return_type])
                .chain(c.arguments.iter().map(|(_, ty)| ty))
            {
                enqueue_type(program, types, child, surrounding, queue, depth);
            }
            return;
        }
        types::Type::Struct { arguments, .. } | types::Type::Enum { arguments, .. } => {
            for &child in arguments {
                enqueue_type(program, types, child, surrounding, queue, depth);
            }
        }
        _ => return,
    }
    let Some(types::Type::Struct { symbol, arguments }) = types.get(ty) else {
        return;
    };
    if arguments.is_empty() || types::inference::dependent(types, ty) {
        return;
    }
    let data = program.symbols().symbol(*symbol).unwrap();
    let Some(structure) = program
        .declaration(*symbol)
        .unwrap()
        .as_any()
        .downcast_ref::<ast::StructDefinition>()
    else {
        return;
    };
    if !structure
        .members
        .iter()
        .any(|m| matches!(m, ast::StructMember::Constant(_)))
    {
        return;
    }
    let mut substitution = surrounding.clone();
    for (&formal, &actual) in data.generic_parameters.iter().zip(arguments) {
        substitution.insert(formal, actual);
    }
    let mut ancestor = data.declaration;
    while let Some(parent) = program.parent(ancestor) {
        ancestor = parent;
        if let Some(signature) = program.signatures().function_at(parent) {
            for &t in &signature.generic_parameters {
                let formal = program.types().get(t).unwrap().symbol().unwrap();
                if substitution
                    .get(formal)
                    .is_none_or(|t| types::inference::dependent(types, t))
                {
                    return;
                }
            }
        }
    }
    let key = BodyKey::new(data.declaration, &substitution);
    queue.push_back((key, substitution, data.declaration, depth));
}
fn enqueue(
    program: &Program,
    types: &types::TypeTable,
    call: &types::CallTyping,
    queue: &mut VecDeque<(BodyKey, Substitution, NodeId, usize)>,
    depth: usize,
) {
    let Some(node) = program.node(call.declaration) else {
        return;
    };
    if !node.as_any().is::<ast::FunctionDefinition>()
        && !node.as_any().is::<ast::MethodDefinition>()
        && !node.as_any().is::<ast::ConstructorDefinition>()
    {
        return;
    }
    let mut visible = HashSet::new();
    let mut node = call.declaration;
    loop {
        if let Some(signature) = program.signatures().function_at(node) {
            for &ty in &signature.generic_parameters {
                visible.insert(program.types().get(ty).unwrap().symbol().unwrap());
            }
        }
        if program
            .node(node)
            .unwrap()
            .as_any()
            .is::<ast::StructDefinition>()
        {
            if let Some(&symbol) = program.declared_symbols(node).and_then(|v| v.first()) {
                visible.extend(
                    program
                        .symbols()
                        .symbol(symbol)
                        .unwrap()
                        .generic_parameters
                        .iter()
                        .copied(),
                );
            }
        }
        let Some(parent) = program.parent(node) else {
            break;
        };
        node = parent;
    }
    let mut environment = Substitution::default();
    for (symbol, ty) in call.substitution.iter() {
        if visible.contains(&symbol) {
            environment.insert(symbol, ty);
        }
    }
    if environment.iter().count() == 0
        || environment
            .iter()
            .any(|(_, ty)| types::inference::dependent(types, ty))
    {
        return;
    }
    let key = BodyKey::new(call.declaration, &environment);
    queue.push_back((key, environment, call.node_id, depth));
}
fn owner_parameters(program: &Program, mut node: NodeId) -> bool {
    while let Some(parent) = program.parent(node) {
        node = parent;
        if let Some(structure) = program
            .node(node)
            .unwrap()
            .as_any()
            .downcast_ref::<ast::StructDefinition>()
        {
            use ast::Identified;
            return program
                .declared_symbols(structure.node_id().unwrap())
                .is_some_and(|s| {
                    s.iter().any(|&s| {
                        !program
                            .symbols()
                            .symbol(s)
                            .unwrap()
                            .generic_parameters
                            .is_empty()
                    })
                });
        }
    }
    false
}
#[cfg(test)]
mod tests;
