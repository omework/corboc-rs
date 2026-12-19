//! Saved expression constraints and shared operations over semantic data.
//! Resuming this state never runs an earlier compiler pass or recollects source.
use crate::{
    ast::{self, BuiltinTypeKind as B, Identified, NodeId},
    expression_typer::{ExpressionTypeError, ExpressionTypeErrorKind},
    program::Program,
    symbol::SymbolId,
    types::{
        DeferredExpression, ExpressionForm, ExpressionTypeTable, NumericLiteralKind,
        NumericLiteralTyping, OperatorInput, OperatorKind, PendingExpression, Type, TypeId,
        TypeTable,
    },
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
mod graph;
pub(crate) use graph::{Conflict, Graph, Slot};
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InferencePlan {
    pub provided: HashMap<SymbolId, (NodeId, Slot)>,
    pub demand_numeric: Vec<(NodeId, Slot, NumericLiteralKind)>,
    pub deferred_equalities: Vec<(Slot, Slot, NodeId)>,
    pub graph: Graph,
    pub inputs: HashMap<NodeId, Input>,
    pub symbols: HashMap<SymbolId, Slot>,
    pub sources: HashMap<SymbolId, Source>,
    pub bindings: Vec<Binding>,
    pub variables: Vec<(NodeId, Slot)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum InputKind {
    Invalid,
    DependentName(SymbolId),
    LayoutQuery {
        target: NodeId,
        property: ast::LayoutProperty,
    },
    Literal(Option<NumericLiteralKind>),
    Name {
        symbol: SymbolId,
        blocked: Option<PendingExpression>,
    },
    Tuple(Vec<NodeId>),
    Operator(OperatorInput),
    Linked(Vec<NodeId>),
    Unsupported(ExpressionForm),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Input {
    pub(crate) slot: Slot,
    pub(crate) kind: InputKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) node: NodeId,
    pub(crate) projection: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub(crate) name: NodeId,
    pub(crate) symbol: SymbolId,
    pub(crate) slot: Slot,
    pub(crate) source: Source,
}
pub(crate) struct Session<'a> {
    pub(crate) program: &'a Program,
    pub(crate) environment: crate::types::Substitution,
    pub(crate) context_root: Option<NodeId>,
    pub(crate) demand_numeric: Vec<(NodeId, Slot, NumericLiteralKind)>,
    pub(crate) deferred_equalities: Vec<(Slot, Slot, NodeId)>,
    pub(crate) types: TypeTable,
    pub(crate) base_nodes: HashMap<NodeId, TypeId>,
    pub(crate) base_symbols: HashMap<SymbolId, TypeId>,
    pub(crate) provided: HashMap<SymbolId, (NodeId, Slot)>,
    pub(crate) graph: Graph,
    pub(crate) inputs: HashMap<NodeId, Input>,
    pub(crate) symbols: HashMap<SymbolId, Slot>,
    pub(crate) sources: HashMap<SymbolId, Source>,
    pub(crate) bindings: Vec<Binding>,
    pub(crate) variables: Vec<(NodeId, Slot)>,
    pub(crate) equations: Vec<(Slot, Slot, NodeId)>,
    pub(crate) valid_operators: HashSet<NodeId>,
    pub(crate) operator_pending: HashMap<NodeId, PendingExpression>,
    pub(crate) defaulted: HashSet<NodeId>,
    pub(crate) readiness: RefCell<HashMap<(NodeId, Vec<usize>), bool>>,
    pub(crate) errors: Vec<ExpressionTypeError>,
    pub(crate) output: ExpressionTypeTable,
}
impl<'a> Session<'a> {
    pub(crate) fn new(program: &'a Program) -> Self {
        let (base_nodes, base_symbols) = program.expression_inputs();
        Self {
            program,
            environment: crate::types::Substitution::default(),
            context_root: None,
            demand_numeric: vec![],
            deferred_equalities: vec![],
            types: program.types().clone(),
            base_nodes,
            base_symbols,
            provided: HashMap::new(),
            graph: Graph::default(),
            inputs: HashMap::new(),
            symbols: HashMap::new(),
            sources: HashMap::new(),
            bindings: vec![],
            variables: vec![],
            equations: vec![],
            valid_operators: HashSet::new(),
            operator_pending: HashMap::new(),
            defaulted: HashSet::new(),
            readiness: RefCell::new(HashMap::new()),
            errors: vec![],
            output: ExpressionTypeTable::default(),
        }
    }
    pub(crate) fn error(&mut self, node: NodeId, kind: ExpressionTypeErrorKind) {
        self.errors.push(ExpressionTypeError {
            node_id: node,
            span: self.program.node(node).unwrap().span(),
            kind,
        });
    }
    pub(crate) fn builtin(&mut self, kind: B) -> TypeId {
        self.types.intern(Type::Builtin(kind)).unwrap()
    }
    pub(crate) fn snapshot(&self) -> InferencePlan {
        InferencePlan {
            provided: self.provided.clone(),
            demand_numeric: self.demand_numeric.clone(),
            deferred_equalities: self.deferred_equalities.clone(),
            graph: self.graph.clone(),
            inputs: self.inputs.clone(),
            symbols: self.symbols.clone(),
            sources: self.sources.clone(),
            bindings: self.bindings.clone(),
            variables: self.variables.clone(),
        }
    }
    pub(crate) fn save_inference(&mut self) {
        self.output.inference = Some(Box::new(self.snapshot()));
    }
    pub(crate) fn resume(program: &'a Program, plan: InferencePlan) -> Self {
        let mut session = Self::new(program);
        session.output.inference = Some(Box::new(plan.clone()));
        session.demand_numeric = plan.demand_numeric;
        session.deferred_equalities = plan.deferred_equalities;
        session.provided = plan.provided;
        session.graph = plan.graph;
        session.inputs = plan.inputs;
        session.symbols = plan.symbols;
        session.sources = plan.sources;
        session.bindings = plan.bindings;
        session.variables = plan.variables;
        session
    }
    pub(crate) fn includes(&self, mut node: NodeId) -> bool {
        let Some(root) = self.context_root else {
            return true;
        };
        loop {
            if node == root {
                return true;
            }
            if self.program.node(node).is_some_and(|n| {
                n.as_any().is::<ast::FunctionDefinition>()
                    || n.as_any().is::<ast::MethodDefinition>()
                    || n.as_any().is::<ast::ConstructorDefinition>()
                    || (n.as_any().is::<ast::StructDefinition>()
                        && self.program.declared_symbols(node).is_some_and(|ids| {
                            ids.iter().any(|&s| {
                                !self
                                    .program
                                    .symbols()
                                    .symbol(s)
                                    .unwrap()
                                    .generic_parameters
                                    .is_empty()
                            })
                        }))
            }) {
                return false;
            }
            let Some(parent) = self.program.parent(node) else {
                return false;
            };
            node = parent;
        }
    }
    pub(crate) fn contextual_type(&mut self, ty: TypeId) -> TypeId {
        self.environment
            .apply_inner(&mut self.types, ty, &mut HashMap::new())
            .expect("validated context substitution")
    }
    pub(crate) fn contextual_callable_type(&mut self, ty: TypeId) -> TypeId {
        let mut env = self.environment.clone();
        if let Some(Type::Callable(c)) = self.types.get(ty) {
            for &symbol in &c.generic_parameters {
                env.remove(symbol);
            }
        }
        env.apply_inner(&mut self.types, ty, &mut HashMap::new())
            .expect("validated callable context")
    }
    pub(crate) fn specialize(
        &mut self,
        root: NodeId,
        environment: crate::types::Substitution,
    ) -> Result<(), String> {
        self.context_root = Some(root);
        self.environment = environment;
        self.graph
            .specialize(&self.environment, &mut self.types)
            .map_err(|e| e.to_string())?;
        let nodes: Vec<_> = self.base_nodes.iter().map(|(&n, &t)| (n, t)).collect();
        for (n, t) in nodes {
            let t = self.contextual_type(t);
            self.base_nodes.insert(n, t);
        }
        let symbols: Vec<_> = self.base_symbols.iter().map(|(&n, &t)| (n, t)).collect();
        for (n, t) in symbols {
            let t = self.contextual_type(t);
            self.base_symbols.insert(n, t);
        }
        for p in self.program.signatures().parameters() {
            if !self.includes(p.declaration) {
                continue;
            }
            if let crate::types::SignatureType::Partial(partial) = &p.ty {
                let mut partial = partial.clone();
                partial.base = self.contextual_type(partial.base);
                if let Some(ty) = crate::types::selection::resolve_selection(
                    self.program,
                    &mut self.types,
                    &mut crate::types::FieldResolutionTable::default(),
                    partial,
                )
                .map_err(|e| e[0].to_string())?
                {
                    self.base_symbols.insert(p.symbol, ty);
                    self.base_nodes.insert(p.declaration, ty);
                    if let Some(&slot) = self.symbols.get(&p.symbol) {
                        let known = self.graph.known(ty);
                        self.unify(known, slot, p.declaration);
                    }
                    for input in self.inputs.values_mut() {
                        if matches!(&input.kind,InputKind::Name{symbol,blocked:Some(PendingExpression::PartialParameter(_))} if *symbol==p.symbol)
                        {
                            input.kind = InputKind::Name {
                                symbol: p.symbol,
                                blocked: None,
                            };
                        }
                    }
                }
            }
        }
        // A type property can query a partial descriptor outside a parameter.
        // Resolve its saved selection under this body's concrete substitution.
        let queries = self
            .inputs
            .iter()
            .filter_map(|(&node, input)| match input.kind {
                InputKind::LayoutQuery { target, .. } if self.includes(node) => Some(target),
                _ => None,
            })
            .collect::<Vec<_>>();
        for target in queries {
            let Some(mut partial) = self
                .program
                .signatures()
                .partial_types()
                .find(|p| p.node_id == target)
                .cloned()
            else {
                continue;
            };
            partial.base = self.contextual_type(partial.base);
            if let Some(ty) = crate::types::selection::resolve_selection(
                self.program,
                &mut self.types,
                &mut crate::types::FieldResolutionTable::default(),
                partial,
            )
            .map_err(|e| e[0].to_string())?
            {
                self.base_nodes.insert(target, ty);
            }
        }
        for (left, right, node) in std::mem::take(&mut self.deferred_equalities) {
            if !self.includes(node) {
                continue;
            }
            self.unify(left, right, node);
        }
        Ok(())
    }
    pub(crate) fn type_name(&self, ty: TypeId) -> String {
        match self.types.get(ty).unwrap() {
            Type::Callable(callable) | Type::Future(callable) => format!(
                "callable@{}({}) -> {}",
                callable.declaration.index(),
                callable
                    .parameters
                    .iter()
                    .map(|&t| self.type_name(t))
                    .collect::<Vec<_>>()
                    .join(", "),
                self.type_name(callable.return_type)
            ),
            Type::Builtin(kind) => format!("{kind:?}").to_lowercase(),
            Type::Unit => "unit".into(),
            Type::NativeAddress => "native address".into(),
            Type::Sequence(element) => format!("[{}]", self.type_name(*element)),
            Type::Tuple(elements) => format!(
                "({})",
                elements
                    .iter()
                    .map(|&t| self.type_name(t))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Type::Struct { symbol, arguments }
            | Type::Enum { symbol, arguments }
            | Type::Parameter { symbol, arguments } => {
                let name = &self.program.symbols().symbol(*symbol).unwrap().name;
                if arguments.is_empty() {
                    name.clone()
                } else {
                    format!(
                        "{name}<{}>",
                        arguments
                            .iter()
                            .map(|&t| self.type_name(t))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            }
            Type::Partial { base, .. } => format!("partial {}", self.type_name(*base)),
        }
    }
    pub(crate) fn unify(&mut self, left: Slot, right: Slot, at: NodeId) {
        let previous = self.graph.clone();
        if let Err(error) = self.graph.unify(left, right, &self.types) {
            self.graph = previous;
            if self.graph.depends(left, &self.types) || self.graph.depends(right, &self.types) {
                let equality = (left, right, at);
                if !self.deferred_equalities.contains(&equality) {
                    self.deferred_equalities.push(equality);
                }
                return;
            }
            let error = match error {
                Conflict::Types { expected, actual } => ExpressionTypeErrorKind::TypeMismatch {
                    expected: self.type_name(expected),
                    actual: self.type_name(actual),
                },
                Conflict::NotTuple(ty) => ExpressionTypeErrorKind::ExpectedTuple {
                    actual: self.type_name(ty),
                },
                Conflict::TupleArity { expected, actual } => {
                    ExpressionTypeErrorKind::TupleArity { expected, actual }
                }
                Conflict::Recursive => ExpressionTypeErrorKind::RecursiveType,
            };
            self.error(at, error);
        }
    }
    pub(crate) fn solve(&mut self) {
        for (left, right, node) in std::mem::take(&mut self.equations) {
            self.unify(left, right, node);
        }
        if !self.errors.is_empty() {
            return;
        }
        self.save_inference();
        self.finish_numeric();
    }
    pub(crate) fn finish_numeric(&mut self) {
        let mut numeric: Vec<_> = self
            .inputs
            .iter()
            .filter_map(|(&node, input)| {
                if !self.includes(node) {
                    return None;
                }
                match input.kind {
                    InputKind::Literal(Some(kind)) => Some((node, input.slot, kind)),
                    _ => None,
                }
            })
            .collect();
        numeric.extend(self.demand_numeric.iter().copied());
        numeric.sort_by_key(|&(node, ..)| node);
        let without_context: Vec<_> = numeric
            .iter()
            .copied()
            .filter(|&(_, slot, _)| self.graph.resolve(slot, &mut self.types).is_none())
            .collect();
        for (node, slot, kind) in without_context {
            self.defaulted.insert(node);
            let ty = self.builtin(match kind {
                NumericLiteralKind::Integer => B::I64,
                NumericLiteralKind::Float => B::F64,
            });
            let ty = self.graph.known(ty);
            self.unify(ty, slot, node);
        }
        // A failed equality already explains the mismatch; avoid cascading
        // numeric-category errors from that same unsuccessful merge.
        if !self.errors.is_empty() {
            return;
        }
        for (node, slot, kind) in numeric {
            if let Some(ty) = self.graph.resolve(slot, &mut self.types) {
                let valid = matches!(
                    (kind, self.types.get(ty)),
                    (
                        NumericLiteralKind::Integer,
                        Some(Type::Builtin(
                            B::U8
                                | B::U16
                                | B::U32
                                | B::U64
                                | B::Usize
                                | B::I8
                                | B::I16
                                | B::I32
                                | B::I64
                                | B::Isize
                        ))
                    ) | (
                        NumericLiteralKind::Float,
                        Some(Type::Builtin(B::F32 | B::F64))
                    )
                );
                if !valid && !crate::types::inference::dependent(&self.types, ty) {
                    self.error(
                        node,
                        ExpressionTypeErrorKind::NumericType {
                            kind,
                            actual: self.type_name(ty),
                        },
                    );
                }
            }
        }
    }
    pub(crate) fn ready(
        &self,
        node: NodeId,
        projection: &[usize],
        seen: &mut HashSet<NodeId>,
    ) -> bool {
        let key = (node, projection.to_vec());
        if let Some(&ready) = self.readiness.borrow().get(&key) {
            return ready;
        }
        if !seen.insert(node) {
            return false;
        }
        let Some(input) = self.inputs.get(&node) else {
            return false;
        };
        let ready = match &input.kind {
            InputKind::Literal(kind) => {
                projection.is_empty()
                    && (kind.is_none() || !self.graph.depends(input.slot, &self.types))
            }
            InputKind::Tuple(elements) => {
                if let Some((&index, rest)) = projection.split_first() {
                    elements
                        .get(index)
                        .is_some_and(|&e| self.ready(e, rest, seen))
                } else {
                    elements.iter().all(|&e| self.ready(e, &[], seen))
                }
            }
            InputKind::Name { symbol, blocked } => {
                blocked.is_none()
                    && ((self.base_symbols.contains_key(symbol)
                        || self.provided.contains_key(symbol)
                        || self
                            .program
                            .signatures()
                            .variant(*symbol)
                            .is_some_and(|v| v.payload.is_empty()))
                        || self.sources.get(symbol).is_some_and(|source| {
                            let mut path = source.projection.clone();
                            path.extend(projection);
                            self.ready(source.node, &path, seen)
                        }))
            }
            InputKind::Operator(operator) => {
                projection.is_empty()
                    && self.valid_operators.contains(&node)
                    && operator
                        .operands
                        .iter()
                        .all(|&operand| self.ready(operand, &[], seen))
            }
            InputKind::LayoutQuery { target, .. } => {
                projection.is_empty() && self.base_nodes.contains_key(target)
            }
            InputKind::Linked(dependencies) => {
                // A resolved call/member has one complete output type. Tuple
                // binding equations already check its shape and arity; every
                // projected binding can use that saved output once its inputs
                // are ready. Requiring an empty projection strands call results.
                dependencies.iter().all(|&n| self.ready(n, &[], seen))
            }
            InputKind::Unsupported(_) | InputKind::DependentName(_) | InputKind::Invalid => false,
        };
        seen.remove(&node);
        self.readiness.borrow_mut().insert(key, ready);
        ready
    }
    pub(crate) fn add_node(&mut self, node: NodeId, ty: TypeId) {
        if !self.base_nodes.contains_key(&node) {
            self.output.added_nodes.insert(node, ty);
        }
    }
    pub(crate) fn publish(&mut self) {
        let mut nodes: Vec<_> = self
            .inputs
            .keys()
            .copied()
            .filter(|&n| self.includes(n))
            .collect();
        nodes.sort();
        for node in nodes {
            let input = &self.inputs[&node];
            let ty = self.graph.resolve(input.slot, &mut self.types);
            if self.ready(node, &[], &mut HashSet::new()) && ty.is_some() {
                let ty = ty.unwrap();
                if let InputKind::Literal(Some(kind)) = input.kind {
                    self.output.numeric.insert(
                        node,
                        NumericLiteralTyping {
                            node_id: node,
                            kind,
                            ty,
                            defaulted: self.defaulted.contains(&node),
                        },
                    );
                }
                if let InputKind::LayoutQuery { target, property } = input.kind {
                    let target = self.base_nodes[&target];
                    self.output
                        .layouts
                        .insert(node, crate::types::TypeLayoutQuery { target, property });
                }
                self.output.resolved.insert(node, ty);
                self.add_node(node, ty);
                if let Some(name) = self
                    .program
                    .node(node)
                    .unwrap()
                    .as_any()
                    .downcast_ref::<ast::NameExpression>()
                {
                    for component in [
                        id(&name.path),
                        id(name.path.segments.last().unwrap()),
                        id(&name.path.segments.last().unwrap().name),
                    ] {
                        self.add_node(component, ty);
                    }
                }
            } else {
                let reason = match &input.kind {
                    InputKind::LayoutQuery { target, .. } => {
                        PendingExpression::LayoutTarget(*target)
                    }
                    InputKind::Invalid => unreachable!("invalid input prevents publication"),
                    InputKind::DependentName(owner) => PendingExpression::DependentName(*owner),
                    InputKind::Name { symbol, blocked } => blocked
                        .clone()
                        .unwrap_or(PendingExpression::SymbolType(*symbol)),
                    InputKind::Tuple(elements) => PendingExpression::TupleElements(
                        elements
                            .iter()
                            .copied()
                            .filter(|&e| !self.ready(e, &[], &mut HashSet::new()))
                            .collect(),
                    ),
                    InputKind::Operator(operator) => self
                        .operator_pending
                        .get(&node)
                        .cloned()
                        .unwrap_or_else(|| {
                            PendingExpression::Unsupported(match operator.kind {
                                OperatorKind::Unary(_) => ExpressionForm::Unary,
                                OperatorKind::Binary(_) => ExpressionForm::Binary,
                            })
                        }),
                    InputKind::Linked(dependencies) => PendingExpression::Dependencies(
                        dependencies
                            .iter()
                            .copied()
                            .filter(|&n| !self.ready(n, &[], &mut HashSet::new()))
                            .collect(),
                    ),
                    InputKind::Unsupported(kind) => PendingExpression::Unsupported(*kind),
                    InputKind::Literal(_) => PendingExpression::NumericContext(
                        ty.expect("a dependent literal has its contextual type"),
                    ),
                };
                self.output.deferred.insert(
                    node,
                    DeferredExpression {
                        node_id: node,
                        expected: ty,
                        reason,
                    },
                );
            }
        }
        for (symbol, (node, slot)) in self.provided.clone() {
            if let Some(ty) = self.graph.resolve(slot, &mut self.types) {
                self.output.inferred_symbols.insert(symbol, ty);
                self.add_node(node, ty);
                if let Some(declaration) =
                    self.program.symbols().symbol(symbol).map(|s| s.declaration)
                {
                    self.add_node(declaration, ty);
                }
            }
        }
        for index in 0..self.bindings.len() {
            let binding = &self.bindings[index];
            if !self.includes(binding.name) {
                continue;
            }
            if self.base_symbols.contains_key(&binding.symbol)
                || !self.ready(
                    binding.source.node,
                    &binding.source.projection,
                    &mut HashSet::new(),
                )
            {
                continue;
            }
            if let Some(ty) = self.graph.resolve(binding.slot, &mut self.types) {
                let (symbol, name) = (binding.symbol, binding.name);
                self.output.inferred_symbols.insert(symbol, ty);
                self.add_node(name, ty);
            }
        }
        for (node, slot) in self.variables.clone() {
            if !self.includes(node) {
                continue;
            }
            let variable = self
                .program
                .node(node)
                .unwrap()
                .as_any()
                .downcast_ref::<ast::VariableDeclaration>()
                .unwrap();
            if !self.ready(id(&variable.initializer), &[], &mut HashSet::new()) {
                continue;
            }
            if let Some(ty) = self.graph.resolve(slot, &mut self.types) {
                self.add_node(node, ty);
                if let ast::Binding::Tuple(binding) = &variable.binding {
                    self.add_node(id(binding), ty);
                }
            }
        }
    }
}
fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("Program indexes the AST")
}

pub(crate) fn dependent(types: &TypeTable, ty: TypeId) -> bool {
    dependent_inner(types, ty, &HashSet::new())
}
fn dependent_inner(types: &TypeTable, ty: TypeId, bound: &HashSet<SymbolId>) -> bool {
    match types.get(ty).unwrap() {
        Type::Parameter { symbol, arguments } => {
            !bound.contains(symbol) || arguments.iter().any(|&t| dependent_inner(types, t, bound))
        }
        Type::Struct { arguments, .. } | Type::Enum { arguments, .. } | Type::Tuple(arguments) => {
            arguments.iter().any(|&t| dependent_inner(types, t, bound))
        }
        Type::Partial { base, .. } => dependent_inner(types, *base, bound),
        Type::Sequence(element) => dependent_inner(types, *element, bound),
        Type::Callable(c) | Type::Future(c) => {
            let mut bound = bound.clone();
            bound.extend(&c.generic_parameters);
            c.parameters
                .iter()
                .chain([&c.return_type])
                .chain(c.arguments.iter().map(|(_, ty)| ty))
                .any(|&t| dependent_inner(types, t, &bound))
        }
        _ => false,
    }
}
