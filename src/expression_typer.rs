//! Types names, literals and tuples over the existing AST and semantic resources.
//! Other expression forms remain explicit obligations; no earlier pass is run.
use crate::types::inference::{Binding, Input, InputKind, Session, Slot, Source};
use crate::{
    ast::{self, BuiltinTypeKind as B, Identified, NodeId, Span},
    program::Program,
    symbol::{SymbolId, SymbolKind},
    types::{
        ExpressionForm, NumericLiteralKind, OperatorInput, OperatorKind, PendingExpression,
        SignatureType, TypeId,
    },
};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpressionTypeErrorKind {
    FeatureChecksRequired,
    MissingNameBinding,
    MissingNativeType,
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
            ExpressionTypeErrorKind::MissingNativeType => {
                write!(out, "missing saved type for valueof")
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
        let mut pass = Session::new(program);
        pass.collect();
        pass.solve();
        if !pass.errors.is_empty() {
            return Err(pass.errors);
        }
        pass.publish();
        let Session { types, output, .. } = pass;
        program.install_expression_types(types, output);
        Ok(())
    }
}

impl<'a> Session<'a> {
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
            if any.is::<ast::ConstructorDefinition>() {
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
    pub(crate) fn collect(&mut self) {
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
                            || parent.is::<ast::ConstructorDefinition>()
                    });
                    self.contextual(tail, if body { self.return_type(node) } else { None });
                }
            } else if let Some(native) = any.downcast_ref::<ast::NativeInstruction>() {
                for part in &native.parts {
                    if let ast::NativePart::Operand(operand) = part {
                        self.expression(operand);
                    }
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
                self.expression(&condition.call);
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
            ast::Expression::Unit(_) => {
                let ty = self.types.intern(crate::types::Type::Unit).unwrap();
                self.equations.push((self.graph.known(ty), slot, node));
                InputKind::Linked(vec![])
            }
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
            ast::Expression::AddressOf(address) => {
                // The place's base/projections keep their ordinary resolutions.
                let target = self.expression(&address.source);
                // The prototype supplies only the constructor. The graph resolves
                // the actual pointee through the same constraints as the place.
                let unit = self.types.intern(crate::types::Type::Unit).unwrap();
                let prototype = self
                    .types
                    .intern(crate::types::Type::Address(unit))
                    .unwrap();
                let pointer = self.graph.construct(prototype, vec![target]);
                self.equations.push((pointer, slot, node));
                InputKind::Linked(vec![id(&*address.source)])
            }
            ast::Expression::ValueOf(value) => {
                self.expression(&value.address);
                if let Some(&ty) = self.base_nodes.get(&id(&value.ty)) {
                    let pointer = self.types.intern(crate::types::Type::Address(ty)).unwrap();
                    self.expect(id(&*value.address), pointer);
                    self.equations.push((self.graph.known(ty), slot, node));
                } else {
                    self.error(node, ExpressionTypeErrorKind::MissingNativeType);
                }
                InputKind::Linked(vec![id(&*value.address)])
            }
            ast::Expression::TypeLayout(layout) => {
                self.layout_query(id(&layout.ty), layout.property, slot)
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
                InputKind::Operator(OperatorInput {
                    operator: id(&value.operator),
                    kind: OperatorKind::Unary(value.operator.kind),
                    operands: vec![id(&*value.operand)],
                })
            }
            ast::Expression::Binary(value) => {
                self.expression(&value.left);
                self.expression(&value.right);
                InputKind::Operator(OperatorInput {
                    operator: id(&value.operator),
                    kind: OperatorKind::Binary(value.operator.kind),
                    operands: vec![id(&*value.left), id(&*value.right)],
                })
            }
            ast::Expression::Call(value) => {
                self.call_children(value);
                InputKind::Unsupported(ExpressionForm::Call)
            }
            ast::Expression::FieldAccess(value) => {
                self.expression(&value.receiver);
                InputKind::Unsupported(ExpressionForm::FieldAccess)
            }
            ast::Expression::RangeAccess(value) => {
                self.call(&value.call);
                self.equations
                    .push((self.inputs[&id(&value.call)].slot, slot, node));
                InputKind::Linked(vec![id(&value.call)])
            }
            ast::Expression::Index(value) => {
                self.expression(&value.receiver);
                self.expression(&value.index);
                InputKind::Unsupported(ExpressionForm::Index)
            }
            ast::Expression::Await(a) => {
                self.expression(&a.operand);
                InputKind::Unsupported(ExpressionForm::Await)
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
    fn layout_query(
        &mut self,
        target: NodeId,
        property: ast::LayoutProperty,
        slot: Slot,
    ) -> InputKind {
        let ty = self
            .types
            .intern(crate::types::Type::Builtin(ast::BuiltinTypeKind::Usize))
            .unwrap();
        let known = self.graph.known(ty);
        self.equations.push((known, slot, target));
        InputKind::LayoutQuery { target, property }
    }
    fn name(&mut self, node: NodeId, path: Option<&ast::Path>, slot: Slot) -> InputKind {
        if let Some(reference) = self.program.resolutions().layout_reference(node) {
            return self.layout_query(reference.target, reference.property, slot);
        }

        let Some(symbol) = self.program.symbol_of(node) else {
            if let Some(path) = self.program.resolutions().dependent_path(node) {
                return InputKind::DependentName(path.owner);
            }
            self.error(node, ExpressionTypeErrorKind::MissingNameBinding);
            return InputKind::Invalid;
        };
        let declaration = self.program.symbols().symbol(symbol).unwrap();
        let mut blocked = None;
        let source = match declaration.kind {
            SymbolKind::Function | SymbolKind::Method | SymbolKind::Constructor => {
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
                        let explicit = path
                            .and_then(|p| p.segments.iter().rev().nth(1))
                            .is_some_and(|p| !p.type_arguments.is_empty());
                        if !explicit {
                            let owner = self
                                .program
                                .types()
                                .get(variant.enum_type)
                                .unwrap()
                                .symbol()
                                .unwrap();
                            let formals = self
                                .program
                                .symbols()
                                .symbol(owner)
                                .unwrap()
                                .generic_parameters
                                .clone();
                            let variables = formals
                                .into_iter()
                                .map(|symbol| (symbol, self.graph.unknown()))
                                .collect();
                            self.graph.instantiate(ty, &variables, &self.types)
                        } else {
                            self.graph.known(ty)
                        }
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
                            let control_name = source.is::<ast::Identifier>()
                                && self
                                    .program
                                    .parent(declaration.declaration)
                                    .is_some_and(|p| {
                                        let parent = self.program.node(p).unwrap().as_any();
                                        parent.is::<ast::LetCondition>()
                                            || parent.is::<ast::ForInstruction>()
                                    });
                            let inferred = control_name
                                || source.is::<ast::InferredParameter>()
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
}

fn id<T: Identified + ?Sized>(node: &T) -> NodeId {
    node.node_id().expect("Program indexes the AST")
}

#[cfg(test)]
mod tests;
