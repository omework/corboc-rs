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
    Literal(Option<NumericLiteralKind>),
    Name {
        symbol: SymbolId,
        blocked: Option<PendingExpression>,
    },
    Tuple(Vec<NodeId>),
    Operator(OperatorInput),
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
    pub(crate) types: TypeTable,
    pub(crate) base_nodes: HashMap<NodeId, TypeId>,
    pub(crate) base_symbols: HashMap<SymbolId, TypeId>,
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
            types: program.types().clone(),
            base_nodes,
            base_symbols,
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
        session.graph = plan.graph;
        session.inputs = plan.inputs;
        session.symbols = plan.symbols;
        session.sources = plan.sources;
        session.bindings = plan.bindings;
        session.variables = plan.variables;
        session
    }
    pub(crate) fn type_name(&self, ty: TypeId) -> String {
        match self.types.get(ty).unwrap() {
            Type::Builtin(kind) => format!("{kind:?}").to_lowercase(),
            Type::Unit => "unit".into(),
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
        if let Err(error) = self.graph.unify(left, right, &self.types) {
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
            .filter_map(|(&node, input)| match input.kind {
                InputKind::Literal(Some(kind)) => Some((node, input.slot, kind)),
                _ => None,
            })
            .collect();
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
                if !valid {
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
            InputKind::Literal(_) => projection.is_empty(),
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
            InputKind::Unsupported(_) | InputKind::Invalid => false,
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
        let mut nodes: Vec<_> = self.inputs.keys().copied().collect();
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
                    InputKind::Invalid => unreachable!("invalid input prevents publication"),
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
                    InputKind::Unsupported(kind) => PendingExpression::Unsupported(*kind),
                    InputKind::Literal(_) => {
                        unreachable!("every numeric literal has context or an explicit default")
                    }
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
        for index in 0..self.bindings.len() {
            let binding = &self.bindings[index];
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
