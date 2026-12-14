//! Types names, literals and tuples over the existing AST and semantic resources.
//! Other expression forms remain explicit obligations; no earlier pass is run.
use crate::{
    ast::{self, BuiltinTypeKind as B, Identified, NodeId, Span},
    program::Program,
    symbol::{SymbolId, SymbolKind},
    types::{
        DeferredExpression, ExpressionForm, ExpressionTypeTable, NumericLiteralKind,
        NumericLiteralTyping, PendingExpression, SignatureType, Type, TypeId, TypeTable,
    },
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt,
};
mod graph;
use graph::{Conflict, Graph, Slot};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpressionTypeErrorKind {
    FeatureChecksRequired,
    MissingNameBinding,
    MissingSymbolType(SymbolId),
    MissingSpecialization(SymbolId),
    NotValue(SymbolId),
    TypeMismatch {
        expected: String,
        actual: String,
    },
    ExpectedTuple {
        actual: String,
    },
    TupleArity {
        expected: usize,
        actual: usize,
    },
    InvalidTupleArity(usize),
    NumericType {
        kind: NumericLiteralKind,
        actual: String,
    },
    RecursiveType,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpressionTypeError {
    pub node_id: NodeId,
    pub span: Span,
    pub kind: ExpressionTypeErrorKind,
}
impl fmt::Display for ExpressionTypeError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}: ", self.span.line, self.span.column)?;
        match &self.kind {
            ExpressionTypeErrorKind::FeatureChecksRequired => {
                write!(out, "expression typing requires completed feature checking")
            }
            ExpressionTypeErrorKind::MissingNameBinding => {
                write!(out, "missing saved name binding")
            }
            ExpressionTypeErrorKind::MissingSymbolType(s) => {
                write!(out, "missing saved type for symbol {}", s.index())
            }
            ExpressionTypeErrorKind::MissingSpecialization(s) => {
                write!(out, "missing saved specialization for symbol {}", s.index())
            }
            ExpressionTypeErrorKind::NotValue(s) => {
                write!(out, "symbol {} is not a value", s.index())
            }
            ExpressionTypeErrorKind::TypeMismatch { expected, actual } => {
                write!(out, "expected {expected}, found {actual}")
            }
            ExpressionTypeErrorKind::ExpectedTuple { actual } => {
                write!(out, "expected a tuple, found {actual}")
            }
            ExpressionTypeErrorKind::TupleArity { expected, actual } => {
                write!(out, "expected {expected} tuple elements, found {actual}")
            }
            ExpressionTypeErrorKind::InvalidTupleArity(n) => {
                write!(out, "tuple needs at least two elements, found {n}")
            }
            ExpressionTypeErrorKind::NumericType { kind, actual } => {
                write!(out, "{kind:?} literal cannot have type {actual}")
            }
            ExpressionTypeErrorKind::RecursiveType => write!(out, "recursive inferred tuple type"),
        }
    }
}
impl std::error::Error for ExpressionTypeError {}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExpressionTyper;
impl ExpressionTyper {
    pub fn new() -> Self {
        Self
    }
    pub fn resolve(&self, program: &mut Program) -> Result<(), Vec<ExpressionTypeError>> {
        if !program.has_feature_checks() {
            return Err(vec![ExpressionTypeError {
                node_id: program.root_node(),
                span: program.ast().span,
                kind: ExpressionTypeErrorKind::FeatureChecksRequired,
            }]);
        }
        let mut pass = Pass::new(program);
        pass.collect();
        pass.solve();
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        pass.publish();
        let Pass { types, output, .. } = pass;
        program.install_expression_types(types, output);
        Ok(())
    }
}

#[derive(Clone)]
enum InputKind {
    Invalid,
    Literal(Option<NumericLiteralKind>),
    Name {
        symbol: SymbolId,
        blocked: Option<PendingExpression>,
    },
    Tuple(Vec<NodeId>),
    Unsupported(ExpressionForm),
}
struct Input {
    slot: Slot,
    kind: InputKind,
}
#[derive(Clone)]
struct Source {
    node: NodeId,
    projection: Vec<usize>,
}
struct Binding {
    name: NodeId,
    symbol: SymbolId,
    slot: Slot,
    source: Source,
}
struct Pass<'a> {
    program: &'a Program,
    types: TypeTable,
    base_nodes: HashMap<NodeId, TypeId>,
    base_symbols: HashMap<SymbolId, TypeId>,
    graph: Graph,
    inputs: HashMap<NodeId, Input>,
    symbols: HashMap<SymbolId, Slot>,
    sources: HashMap<SymbolId, Source>,
    bindings: Vec<Binding>,
    variables: Vec<(NodeId, Slot)>,
    equations: Vec<(Slot, Slot, NodeId)>,
    defaulted: HashSet<NodeId>,
    readiness: RefCell<HashMap<(NodeId, Vec<usize>), bool>>,
    errors: Vec<ExpressionTypeError>,
    output: ExpressionTypeTable,
}
impl<'a> Pass<'a> {
    fn new(program: &'a Program) -> Self {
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
            defaulted: HashSet::new(),
            readiness: RefCell::new(HashMap::new()),
            errors: vec![],
            output: ExpressionTypeTable::default(),
        }
    }
    fn error(&mut self, node: NodeId, kind: ExpressionTypeErrorKind) {
        self.errors.push(ExpressionTypeError {
            node_id: node,
            span: self.program.node(node).unwrap().span(),
            kind,
        });
    }
    fn builtin(&mut self, kind: B) -> TypeId {
        self.types.intern(Type::Builtin(kind)).unwrap()
    }
    fn symbol_slot(&mut self, symbol: SymbolId) -> Slot {
        if let Some(&slot) = self.symbols.get(&symbol) {
            return slot;
        }
        let slot = if let Some(&ty) = self.base_symbols.get(&symbol) {
            self.graph.known(ty)
        } else {
            self.graph.unknown()
        };
        self.symbols.insert(symbol, slot);
        slot
    }
    fn expect(&mut self, node: NodeId, ty: TypeId) {
        let expected = self.graph.known(ty);
        let actual = self.inputs[&node].slot;
        self.equations.push((expected, actual, node));
    }
    fn return_type(&self, mut node: NodeId) -> Option<TypeId> {
        while let Some(parent) = self.program.parent(node) {
            node = parent;
            let any = self.program.node(node)?.as_any();
            if any.is::<ast::ClosureExpression>() {
                return None;
            }
            if any.is::<ast::FunctionDefinition>() || any.is::<ast::MethodDefinition>() {
                return self.program.signature_of(node)?.return_type;
            }
        }
        None
    }
    fn contextual(&mut self, expression: &ast::Expression, ty: Option<TypeId>) {
        self.expression(expression);
        if let Some(ty) = ty {
            self.expect(id(expression), ty);
        }
    }
    fn collect(&mut self) {
        let program = self.program;
        for node in program.node_ids() {
            if program.is_active(node) != Some(true) {
                continue;
            }
            let any = program.node(node).unwrap().as_any();
            if let Some(variable) = any.downcast_ref::<ast::VariableDeclaration>() {
                let slot = self.expression(&variable.initializer);
                if let Some(&ty) = self.base_nodes.get(&node) {
                    self.expect(id(&variable.initializer), ty);
                }
                self.variables.push((node, slot));
                let symbols = program.declared_symbols(node).unwrap();
                let names: Vec<_> = match &variable.binding {
                    ast::Binding::Name(name) => vec![name],
                    ast::Binding::Tuple(tuple) => tuple.names.iter().collect(),
                };
                let destructured = matches!(&variable.binding, ast::Binding::Tuple(_));
                let mut slots = vec![];
                for (index, (&symbol, name)) in symbols.iter().zip(names).enumerate() {
                    let binding_slot = self.symbol_slot(symbol);
                    let source = Source {
                        node: id(&variable.initializer),
                        projection: if destructured { vec![index] } else { vec![] },
                    };
                    self.sources.insert(symbol, source.clone());
                    self.bindings.push(Binding {
                        name: id(name),
                        symbol,
                        slot: binding_slot,
                        source,
                    });
                    slots.push(binding_slot);
                }
                let binding_slot = if destructured {
                    if slots.len() < 2 {
                        self.error(
                            node,
                            ExpressionTypeErrorKind::InvalidTupleArity(slots.len()),
                        );
                        continue;
                    }
                    self.graph.tuple(slots)
                } else {
                    slots[0]
                };
                self.equations
                    .push((binding_slot, slot, id(&variable.initializer)));
            } else if let Some(constant) = any.downcast_ref::<ast::ConstantDefinition>() {
                self.contextual(&constant.value, self.base_nodes.get(&node).copied());
            } else if let Some(statement) = any.downcast_ref::<ast::ExpressionStatement>() {
                self.expression(&statement.expression);
            } else if let Some(instruction) = any.downcast_ref::<ast::ReturnInstruction>() {
                if let Some(value) = &instruction.value {
                    self.contextual(value, self.return_type(node));
                }
            } else if let Some(block) = any.downcast_ref::<ast::Block>() {
                if let Some(tail) = &block.tail {
                    let body = program.parent(node).is_some_and(|parent| {
                        let parent = program.node(parent).unwrap().as_any();
                        parent.is::<ast::FunctionDefinition>()
                            || parent.is::<ast::MethodDefinition>()
                    });
                    self.contextual(tail, if body { self.return_type(node) } else { None });
                }
            } else if let Some(assignment) = any.downcast_ref::<ast::Assignment>() {
                self.expression(&assignment.value);
            } else if let Some(condition) = any.downcast_ref::<ast::IfInstruction>() {
                if let ast::Condition::Expression(value) = &condition.condition {
                    self.expression(value);
                }
            } else if let Some(condition) = any.downcast_ref::<ast::WhileInstruction>() {
                if let ast::Condition::Expression(value) = &condition.condition {
                    self.expression(value);
                }
            } else if let Some(condition) = any.downcast_ref::<ast::LetCondition>() {
                self.call(&condition.call);
            } else if let Some(iterator) = any.downcast_ref::<ast::ForInstruction>() {
                if let ast::ForIterator::Expression(value) = &iterator.iterator {
                    self.expression(value);
                }
            } else if let Some(range) = any.downcast_ref::<ast::RangeExpression>() {
                self.expression(&range.start);
                self.expression(&range.end);
            } else if let Some(instruction) = any.downcast_ref::<ast::MatchInstruction>() {
                self.expression(&instruction.value);
            } else if let Some(index) = any.downcast_ref::<ast::IndexProjection>() {
                self.expression(&index.index);
            } else if let Some(join) = any.downcast_ref::<ast::BranchJoinAnnotation>() {
                self.call(&join.join);
            } else if let Some(entry) = any.downcast_ref::<ast::OverrideEntry>() {
                self.expression(&entry.value);
            }
        }
    }
    fn expression(&mut self, expression: &ast::Expression) -> Slot {
        let node = id(expression);
        if let Some(input) = self.inputs.get(&node) {
            return input.slot;
        }
        let slot = self.graph.unknown();
        let kind = match expression {
            ast::Expression::Literal(literal) => {
                let numeric = match literal {
                    ast::Literal::Integer(_) => Some(NumericLiteralKind::Integer),
                    ast::Literal::Float(_) => Some(NumericLiteralKind::Float),
                    ast::Literal::Boolean(_) => {
                        let ty = self.builtin(B::Bool);
                        self.equations.push((self.graph.known(ty), slot, node));
                        None
                    }
                    ast::Literal::Character(_) => {
                        let ty = self.builtin(B::Char);
                        self.equations.push((self.graph.known(ty), slot, node));
                        None
                    }
                    ast::Literal::String(_) => {
                        let ty = self.builtin(B::Str);
                        self.equations.push((self.graph.known(ty), slot, node));
                        None
                    }
                };
                InputKind::Literal(numeric)
            }
            ast::Expression::Name(name) => self.name(node, Some(&name.path), slot),
            ast::Expression::SelfValue(_) => self.name(node, None, slot),
            ast::Expression::Tuple(tuple) => {
                let slots: Vec<_> = tuple.elements.iter().map(|e| self.expression(e)).collect();
                if slots.len() < 2 {
                    self.error(
                        node,
                        ExpressionTypeErrorKind::InvalidTupleArity(slots.len()),
                    );
                } else {
                    let tuple = self.graph.tuple(slots);
                    self.equations.push((tuple, slot, node));
                }
                InputKind::Tuple(tuple.elements.iter().map(id).collect())
            }
            ast::Expression::Unary(value) => {
                self.expression(&value.operand);
                InputKind::Unsupported(ExpressionForm::Unary)
            }
            ast::Expression::Binary(value) => {
                self.expression(&value.left);
                self.expression(&value.right);
                InputKind::Unsupported(ExpressionForm::Binary)
            }
            ast::Expression::Call(value) => {
                self.call_children(value);
                InputKind::Unsupported(ExpressionForm::Call)
            }
            ast::Expression::FieldAccess(value) => {
                self.expression(&value.receiver);
                InputKind::Unsupported(ExpressionForm::FieldAccess)
            }
            ast::Expression::Index(value) => {
                self.expression(&value.receiver);
                self.expression(&value.index);
                InputKind::Unsupported(ExpressionForm::Index)
            }
            ast::Expression::Closure(_) => InputKind::Unsupported(ExpressionForm::Closure),
            ast::Expression::Question(value) => {
                self.expression(&value.operand);
                if let ast::QuestionAction::Return { value: Some(value) } = &value.suffix.action {
                    self.contextual(value, self.return_type(node));
                }
                InputKind::Unsupported(ExpressionForm::Question)
            }
        };
        self.inputs.insert(node, Input { slot, kind });
        slot
    }
    fn call_children(&mut self, call: &ast::CallExpression) {
        self.expression(&call.callee);
        for argument in &call.arguments {
            self.expression(&argument.value);
        }
    }
    fn call(&mut self, call: &ast::CallExpression) {
        if self.inputs.contains_key(&id(call)) {
            return;
        }
        self.call_children(call);
        let slot = self.graph.unknown();
        self.inputs.insert(
            id(call),
            Input {
                slot,
                kind: InputKind::Unsupported(ExpressionForm::Call),
            },
        );
    }
    fn name(&mut self, node: NodeId, path: Option<&ast::Path>, slot: Slot) -> InputKind {
        let Some(symbol) = self.program.symbol_of(node) else {
            self.error(node, ExpressionTypeErrorKind::MissingNameBinding);
            return InputKind::Invalid;
        };
        let declaration = self.program.symbols().symbol(symbol).unwrap();
        let mut blocked = None;
        let source = match declaration.kind {
            SymbolKind::Function | SymbolKind::Method => {
                blocked = Some(PendingExpression::CallableType(symbol));
                self.graph.unknown()
            }
            SymbolKind::Struct | SymbolKind::Enum | SymbolKind::TypeParameter => {
                blocked = Some(PendingExpression::Constructor(symbol));
                self.graph.unknown()
            }
            SymbolKind::Variant => {
                if let Some(variant) = self.program.signatures().variant(symbol) {
                    if variant.payload.is_empty() {
                        let ty = self
                            .specialized_member(path, symbol)
                            .unwrap_or(variant.enum_type);
                        self.graph.known(ty)
                    } else {
                        blocked = Some(PendingExpression::CallableType(symbol));
                        self.graph.unknown()
                    }
                } else {
                    self.error(node, ExpressionTypeErrorKind::MissingSymbolType(symbol));
                    self.graph.unknown()
                }
            }
            SymbolKind::Variable
            | SymbolKind::Parameter
            | SymbolKind::Constant
            | SymbolKind::Field => {
                if let Some(ty) = self.specialized_member(path, symbol) {
                    self.graph.known(ty)
                } else {
                    if !self.base_symbols.contains_key(&symbol) {
                        let partial = self
                            .program
                            .signatures()
                            .parameter(symbol)
                            .is_some_and(|p| matches!(p.ty, SignatureType::Partial(_)));
                        if partial {
                            blocked = Some(PendingExpression::PartialParameter(symbol));
                        } else {
                            let source = self.program.declaration(symbol).unwrap().as_any();
                            let inferred = source.is::<ast::InferredParameter>()
                                || source.is::<ast::LetCondition>()
                                || source.is::<ast::ForInstruction>()
                                || source.is::<ast::BindingPattern>()
                                || source.is::<ast::VariantPattern>()
                                || source
                                    .downcast_ref::<ast::VariableDeclaration>()
                                    .is_some_and(|v| v.ty.is_none());
                            if !inferred {
                                self.error(
                                    node,
                                    ExpressionTypeErrorKind::MissingSymbolType(symbol),
                                );
                            }
                        }
                    }
                    self.symbol_slot(symbol)
                }
            }
            _ => {
                self.error(node, ExpressionTypeErrorKind::NotValue(symbol));
                self.graph.unknown()
            }
        };
        self.equations.push((source, slot, node));
        InputKind::Name { symbol, blocked }
    }
    fn specialized_member(&mut self, path: Option<&ast::Path>, member: SymbolId) -> Option<TypeId> {
        let path = path?;
        for segment in path.segments.iter().rev().skip(1) {
            let owner = self.program.symbol_of(id(segment))?;
            let owner = self.program.symbols().symbol(owner)?;
            if !matches!(owner.kind, SymbolKind::Struct | SymbolKind::Enum) {
                continue;
            }
            if owner.member_scope != Some(self.program.symbols().symbol(member)?.scope_id) {
                continue;
            }
            let applied = self
                .program
                .generics()
                .application(id(segment))
                .map(|a| a.ty)
                .or_else(|| self.base_symbols.get(&owner.id).copied())?;
            if let Some(specialization) = self.program.generics().specialization(applied) {
                if let Some(ty) = specialization.member_type(member) {
                    return Some(ty);
                }
                if let Some(variant) = specialization.variant(member) {
                    return Some(variant.enum_type);
                }
            }
            self.error(
                id(path),
                ExpressionTypeErrorKind::MissingSpecialization(member),
            );
            return None;
        }
        None
    }
    fn type_name(&self, ty: TypeId) -> String {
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
    fn unify(&mut self, left: Slot, right: Slot, at: NodeId) {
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
    fn solve(&mut self) {
        for (left, right, node) in std::mem::take(&mut self.equations) {
            self.unify(left, right, node);
        }
        if !self.errors.is_empty() {
            return;
        }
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
    fn ready(&self, node: NodeId, projection: &[usize], seen: &mut HashSet<NodeId>) -> bool {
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
            InputKind::Unsupported(_) | InputKind::Invalid => false,
        };
        seen.remove(&node);
        self.readiness.borrow_mut().insert(key, ready);
        ready
    }
    fn add_node(&mut self, node: NodeId, ty: TypeId) {
        if !self.base_nodes.contains_key(&node) {
            self.output.added_nodes.insert(node, ty);
        }
    }
    fn publish(&mut self) {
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

#[cfg(test)]
mod tests;
