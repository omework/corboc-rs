//! One-time translation of typed syntax into the shared primitive vocabulary.
//! Availability, restitution and read checks intentionally live in Engine.
use super::*;
use crate::{
    Program,
    ast::{self, Identified, NodeId, ScopeId},
    body_typer::{BodyKey, BodyTyping},
    symbol::SymbolId,
    types::{self, ParameterContract, Substitution, Type, TypeId, TypeTable},
};
use std::collections::{BTreeMap, HashMap, HashSet};
mod asynchronous;
mod control;
mod protocols;

const TEMP: ParameterContract = ParameterContract {
    send: false,
    retain: false,
    read: false,
};
pub(super) fn gap(message: impl Into<String>) -> ValidationError {
    ValidationError::ImplementationGap(message.into())
}
fn id(v: &impl Identified) -> NodeId {
    v.node_id().expect("indexed AST")
}

#[derive(Clone)]
struct Value {
    place: Place,
    ty: TypeId,
    owned: bool,
}
#[derive(Clone, Copy)]
struct LoopTarget {
    next: BlockId,
    end: BlockId,
    depth: usize,
}

pub(super) struct Lowerer<'a> {
    program: &'a Program,
    types: &'a mut TypeTable,
    shapes: &'a mut ShapeTable,
    context: Option<&'a BodyTyping>,
    substitution: Substitution,
    env: HashMap<SymbolId, Place>,
    graph: FlowGraph,
    origins: HashMap<BlockId, NodeId>,
    current: Option<BlockId>,
    depth: usize,
    next_slot: usize,
    construction: Option<Value>,
    loops: Vec<LoopTarget>,
    rhs_mutations: BodyRhsMutations,
    places: effects::BodyPlaces,
    /// Produced immutable operands already resolved by the upper value/type
    /// stages. This selects scalar return materialization without inspecting a
    /// callee body or pretending that an input possession is a constant.
    constant_slots: HashSet<SlotId>,
}
impl<'a> Lowerer<'a> {
    pub fn compile(
        program: &'a Program,
        types: &'a mut TypeTable,
        shapes: &'a mut ShapeTable,
        key: BodyKey,
    ) -> Result<CallableEffects, ValidationError> {
        Self::compile_with_mutations(program, types, shapes, key).map(|(code, _, _)| code)
    }

    pub fn compile_with_mutations(
        program: &'a Program,
        types: &'a mut TypeTable,
        shapes: &'a mut ShapeTable,
        key: BodyKey,
    ) -> Result<(CallableEffects, BodyRhsMutations, effects::BodyPlaces), ValidationError> {
        let context = program.body_types().get(&key).or_else(|| {
            program
                .body_types()
                .for_node(key.declaration)
                .find(|c| c.key.arguments == key.arguments)
        });
        let mut substitution = Substitution::default();
        for &(s, t) in &key.arguments {
            substitution.insert(s, t);
        }
        let mut l = Self {
            program,
            types,
            shapes,
            context,
            substitution,
            env: HashMap::new(),
            graph: FlowGraph {
                entry: BlockId(0),
                blocks: vec![],
            },
            origins: HashMap::new(),
            current: None,
            depth: 1,
            next_slot: 0,
            construction: None,
            loops: vec![],
            rhs_mutations: BodyRhsMutations::new(),
            places: HashMap::new(),
            constant_slots: HashSet::new(),
        };
        let entry = l.block(key.declaration);
        l.current = Some(entry);
        let component = program
            .node(key.declaration)
            .ok_or_else(|| gap("missing callable AST"))?;
        let body;
        let return_type;
        let mut parameters = vec![];
        let mut captures = vec![];
        if let Some(sig) = program.signature_of(key.declaration) {
            return_type = l.substitute(program.function_return_type(sig.symbol).unwrap())?;
            for p in sig.receiver.iter().chain(&sig.parameters) {
                let ty = l.substitute(
                    p.ty.type_id()
                        .ok_or_else(|| gap("unresolved parameter shape"))?,
                )?;
                let slot = l.slot();
                l.declare_place(p.symbol, Place::whole(slot));
                parameters.push(EffectParameter {
                    slot,
                    origin: LabelOrigin::Binding(p.symbol),
                    ty,
                    contract: p.contract,
                    descriptor: false,
                });
            }
            body = if let Some(f) = component.as_any().downcast_ref::<ast::FunctionDefinition>() {
                &f.body
            } else if let Some(c) = component
                .as_any()
                .downcast_ref::<ast::ConstructorDefinition>()
            {
                let signature = program
                    .signatures()
                    .constructor_at(key.declaration)
                    .ok_or_else(|| gap("missing saved construction signature"))?;
                let ty = l.substitute(signature.constructed_type)?;
                let value =
                    l.reserve_value(id(c), LabelOrigin::Binding(signature.self_value.symbol), ty)?;
                l.emit(
                    id(c),
                    FlowInstruction::BeginInitialization(value.place.clone()),
                );
                l.declare_place(signature.self_value.symbol, value.place.clone());
                l.construction = Some(value);
                &c.body
            } else if let Some(m) = component.as_any().downcast_ref::<ast::MethodDefinition>() {
                &m.body
            } else {
                return Err(gap("callable signature has no executable body"));
            };
        } else if let Some(c) = component.as_any().downcast_ref::<ast::ClosureExpression>() {
            let ty = l.ty(key.declaration)?;
            let Some(Type::Callable(callable)) = l.types.get(ty).cloned() else {
                return Err(gap("missing closure interface"));
            };
            return_type = callable.return_type;
            for (index, (p, &ty)) in c.parameters.iter().zip(&callable.parameters).enumerate() {
                let symbol = l.declared(id(p))?;
                let slot = l.slot();
                l.declare_place(symbol, Place::whole(slot));
                parameters.push(EffectParameter {
                    slot,
                    origin: LabelOrigin::Binding(symbol),
                    ty,
                    contract: callable.contracts[index],
                    descriptor: false,
                });
            }
            captures = super::shapes::closure_captures(program, key.declaration);
            let descriptor = l.slot();
            parameters.push(EffectParameter {
                slot: descriptor,
                origin: LabelOrigin::Temporary(key.declaration),
                ty,
                contract: TEMP,
                descriptor: true,
            });
            for &s in &captures {
                l.declare_place(s, Place::whole(descriptor).component(Component::Field(s)));
            }
            body = &c.body;
        } else if component.as_any().is::<ast::EnumVariant>() {
            let symbol = l.declared(key.declaration)?;
            let signature = program
                .signatures()
                .variant(symbol)
                .ok_or_else(|| gap("missing variant signature"))?;
            let ty = l.substitute(signature.enum_type)?;
            let mut components = BTreeMap::new();
            for (i, &payload) in signature.payload.iter().enumerate() {
                let ty = l.substitute(payload)?;
                let slot = l.slot();
                parameters.push(EffectParameter {
                    slot,
                    origin: LabelOrigin::Temporary(key.declaration),
                    ty,
                    contract: TEMP,
                    descriptor: false,
                });
                let value = l.initialized(
                    key.declaration,
                    Value {
                        place: Place::whole(slot),
                        ty,
                        owned: false,
                    },
                );
                components.insert(Component::Alternative(symbol, i as u64), value.place);
            }
            let value = l.bind(
                key.declaration,
                LabelOrigin::Temporary(key.declaration),
                ValueInit::Aggregate { ty, components },
                ty,
            );
            let shape = l.shape(ty)?;
            l.emit(
                key.declaration,
                FlowInstruction::Expand {
                    source: value.place.clone(),
                    shape,
                },
            );
            l.emit(
                key.declaration,
                FlowInstruction::RestrictAlternatives {
                    source: value.place.clone(),
                    allowed: std::collections::BTreeSet::from([symbol]),
                },
            );
            l.end(Terminator::Exit {
                unwind: 1,
                value: Some(value.place.slot),
            });
            let parameter_scope = program.symbols().symbol(symbol).unwrap().scope_id;
            return Ok((
                CallableEffects {
                    key,
                    parameter_scope,
                    parameters,
                    return_type: ty,
                    graph: l.graph,
                    origins: l.origins,
                    captures,
                    is_async: false,
                    return_contract: None,
                },
                l.rhs_mutations,
                l.places,
            ));
        } else {
            return Err(gap("callable kind has no compiled effect program"));
        }
        let parameter_scope = l.opened(key.declaration)?;
        l.body(body, l.construction.is_none())?;
        if l.current.is_some() {
            l.return_value(key.declaration, None)?;
        }
        let is_async = program
            .signature_of(key.declaration)
            .is_some_and(|s| s.is_async);
        let return_contract = program
            .signature_of(key.declaration)
            .map(|signature| signature.return_contract.clone());
        Ok((
            CallableEffects {
                key,
                parameter_scope,
                parameters,
                return_type,
                graph: l.graph,
                origins: l.origins,
                captures,
                is_async,
                return_contract,
            },
            l.rhs_mutations,
            l.places,
        ))
    }
    fn substitute(&mut self, ty: TypeId) -> Result<TypeId, ValidationError> {
        self.substitution
            .apply(self.types, ty)
            .map_err(|e| gap(e.to_string()))
    }
    fn ty(&mut self, n: NodeId) -> Result<TypeId, ValidationError> {
        let t = self
            .context
            .and_then(|c| c.type_of(n))
            .or_else(|| self.program.type_of(n))
            .ok_or_else(|| gap(format!("missing saved type for {n:?}")))?;
        self.substitute(t)
    }
    fn shape(&mut self, ty: TypeId) -> Result<ValueShape, ValidationError> {
        let mut b = ShapeBuilder::with_table(self.program, self.types, std::mem::take(self.shapes));
        let result = b.shape(ty);
        *self.shapes = b.into_table();
        result
    }
    fn opened(&self, n: NodeId) -> Result<ScopeId, ValidationError> {
        self.program
            .introduced_scopes(n)
            .first()
            .copied()
            .ok_or_else(|| gap(format!("missing saved opened scope {n:?}")))
    }
    fn declared(&self, n: NodeId) -> Result<SymbolId, ValidationError> {
        self.program
            .declared_symbols(n)
            .and_then(|v| v.first())
            .copied()
            .or_else(|| {
                self.program
                    .parent(n)
                    .and_then(|p| self.program.declared_symbols(p))
                    .and_then(|v| v.first())
                    .copied()
            })
            .or_else(|| {
                let parent = self.program.parent(n)?;
                if !self
                    .program
                    .node(parent)?
                    .as_any()
                    .is::<ast::TupleBinding>()
                {
                    return None;
                }
                let index = self
                    .program
                    .children(parent)?
                    .iter()
                    .position(|&child| child == n)?;
                let declaration = self.program.parent(parent)?;
                self.program
                    .declared_symbols(declaration)?
                    .get(index)
                    .copied()
            })
            .ok_or_else(|| gap(format!("missing saved declaration {n:?}")))
    }
    fn symbol(&self, n: NodeId) -> Result<SymbolId, ValidationError> {
        self.program
            .symbol_of(n)
            .or_else(|| {
                self.program
                    .children(n)
                    .into_iter()
                    .flatten()
                    .find_map(|&c| self.program.symbol_of(c))
            })
            .ok_or_else(|| gap(format!("missing saved symbol {n:?}")))
    }
    fn slot(&mut self) -> SlotId {
        let s = SlotId(self.next_slot);
        self.next_slot += 1;
        s
    }
    fn block(&mut self, n: NodeId) -> BlockId {
        let b = BlockId(self.graph.blocks.len());
        self.graph.blocks.push(FlowBlock {
            instructions: vec![],
            terminator: Terminator::Halt,
        });
        self.origins.insert(b, n);
        b
    }
    fn emit(&mut self, n: NodeId, i: FlowInstruction) {
        if let Some(b) = self.current {
            self.graph.blocks[b.0]
                .instructions
                .push(LocatedInstruction {
                    node: n,
                    instruction: i,
                });
        }
    }
    fn emit_assignment(
        &mut self,
        node: NodeId,
        source_node: NodeId,
        receiving_role: NodeId,
        target: Place,
        source: &Value,
        effect: AssignmentEffect,
        acquired: bool,
        request: Option<&OwnershipScopeMutation>,
    ) -> Result<(), ValidationError> {
        if let Some(block) = self.current {
            let index = self.graph.blocks[block.0].instructions.len();
            let mutation = PreparedRhsMutation::complete(
                request,
                source_node,
                receiving_role,
                source.ty,
                self.scalar(source.ty),
                effect,
            )?;
            self.rhs_mutations.insert((block, index), mutation);
            self.emit(
                node,
                FlowInstruction::Assign {
                    target,
                    source: source.place.clone(),
                    effect,
                    acquired,
                },
            );
        }
        Ok(())
    }

    fn end(&mut self, t: Terminator) {
        if let Some(b) = self.current.take() {
            self.graph.blocks[b.0].terminator = t;
        }
    }
    fn bind(&mut self, n: NodeId, origin: LabelOrigin, value: ValueInit, ty: TypeId) -> Value {
        let slot = self.slot();
        let constant = match &value {
            ValueInit::Constant(_) => true,
            ValueInit::Move(source) | ValueInit::Acquire { source, .. } =>
                source.path.is_empty() && self.constant_slots.contains(&source.slot),
            _ => false,
        };
        if constant { self.constant_slots.insert(slot); }
        self.emit(
            n,
            FlowInstruction::Bind {
                slot,
                origin,
                value,
            },
        );
        Value {
            place: Place::whole(slot),
            ty,
            owned: true,
        }
    }
    fn fresh(&mut self, n: NodeId, ty: TypeId) -> Result<Value, ValidationError> {
        let shape = self.shape(ty)?;
        Ok(self.bind(n, LabelOrigin::Temporary(n), ValueInit::Fresh(shape), ty))
    }
    fn scalar(&self, ty: TypeId) -> bool {
        matches!(self.types.get(ty),Some(Type::Builtin(b)) if *b!=ast::BuiltinTypeKind::Str)
    }
    fn read(&mut self, n: NodeId, v: &Value) {
        self.emit(
            n,
            FlowInstruction::Access {
                source: v.place.clone(),
                write: false,
            },
        );
    }
    fn acquire(&mut self, n: NodeId, v: Value, contract: ParameterContract) -> Value {
        self.bind(
            n,
            LabelOrigin::Temporary(n),
            ValueInit::Acquire {
                source: v.place,
                contract,
            },
            v.ty,
        )
    }
    fn initialized(&mut self, n: NodeId, v: Value) -> Value {
        let init = if self.scalar(v.ty) {
            ValueInit::Copy(v.place.clone())
        } else if v.owned {
            ValueInit::Move(v.place.clone())
        } else {
            ValueInit::Acquire {
                source: v.place.clone(),
                contract: TEMP,
            }
        };
        let result = self.bind(n, LabelOrigin::Temporary(n), init, v.ty);
        if v.owned && self.scalar(v.ty) {
            self.emit(n, FlowInstruction::Finalize(v.place));
        }
        result
    }
    fn reserve_value(
        &mut self,
        n: NodeId,
        origin: LabelOrigin,
        ty: TypeId,
    ) -> Result<Value, ValidationError> {
        let shape = self.shape(ty)?;
        let slot = self.slot();
        self.emit(
            n,
            FlowInstruction::Reserve {
                slot,
                origin,
                shape,
            },
        );
        Ok(Value {
            place: Place::whole(slot),
            ty,
            owned: true,
        })
    }
    fn assignment_effect(
        &self,
        source: &Value,
        operator: ast::AssignmentOperatorKind,
    ) -> AssignmentEffect {
        if operator == ast::AssignmentOperatorKind::Temporary {
            AssignmentEffect::Temporary
        } else if self.scalar(source.ty) || !source.owned {
            AssignmentEffect::Definitive
        } else {
            AssignmentEffect::Produced
        }
    }
    fn finish_assignment_source(
        &mut self,
        n: NodeId,
        source: &Value,
        effect: AssignmentEffect,
        survivors: &[Place],
    ) {
        if source.owned && effect != AssignmentEffect::Temporary {
            self.emit(
                n,
                FlowInstruction::Finish {
                    slots: vec![source.place.slot],
                    survivors: survivors.to_vec(),
                },
            );
        }
    }
    fn initialize_binding(
        &mut self,
        name: &ast::Identifier,
        source: Value,
        operator: ast::AssignmentOperatorKind,
        source_node: NodeId,
        request: Option<&OwnershipScopeMutation>,
    ) -> Result<Place, ValidationError> {
        let n = id(name);
        let symbol = self.declared(n)?;
        let ty = self
            .context
            .and_then(|c| c.type_of_symbol(symbol))
            .or_else(|| self.program.type_of_symbol(symbol))
            .unwrap_or(source.ty);
        let ty = self.substitute(ty)?;
        let target = self.reserve_value(n, LabelOrigin::Binding(symbol), ty)?;
        let effect = self.assignment_effect(&source, operator);
        self.emit_assignment(
            n,
            source_node,
            n,
            target.place.clone(),
            &source,
            effect,
            false,
            request,
        )?;
        self.finish_assignment_source(n, &source, effect, std::slice::from_ref(&target.place));
        self.declare_place(symbol, target.place.clone());
        Ok(target.place)
    }
    fn body(&mut self, b: &ast::Block, return_tail: bool) -> Result<(), ValidationError> {
        let scope = self.opened(id(b))?;
        self.emit(id(b), FlowInstruction::EnterScope(scope));
        self.depth += 1;
        for s in &b.statements {
            if self.current.is_some() && self.program.is_active(id(s)) != Some(false) {
                self.statement(s)?;
            }
        }
        if self.current.is_some() {
            if let Some(e) = &b.tail {
                let v = self.expr(e)?;
                if return_tail {
                    self.return_value(id(b), Some(v))?;
                } else if v.owned {
                    self.emit(id(b), FlowInstruction::Finalize(v.place));
                }
            }
        }
        if self.current.is_some() {
            self.emit(id(b), FlowInstruction::LeaveScope { carry: None });
        }
        self.depth -= 1;
        Ok(())
    }
    fn return_value(&mut self, n: NodeId, v: Option<Value>) -> Result<(), ValidationError> {
        let v = if let Some(construction) = self.construction.clone() {
            if v.is_some() {
                return Err(gap("constructor cannot return an explicit value"));
            }
            self.emit(
                n,
                FlowInstruction::CompleteInitialization(construction.place.clone()),
            );
            Some(construction)
        } else {
            v
        };
        let value = v
            .map(|v| {
                if self.scalar(v.ty) && v.place.path.is_empty() && self.constant_slots.contains(&v.place.slot) {
                    // A returned scalar constant produces independent owned
                    // storage. Ordinary owned inputs keep their temporary
                    // acquisition/return contract; this does not copy them.
                    self.bind(n, LabelOrigin::Temporary(n), ValueInit::Copy(v.place.clone()), v.ty)
                } else if v.owned && v.place.path.is_empty() {
                    v
                } else {
                    self.acquire(n, v, TEMP)
                }
            })
            .map(|v| v.place.slot);
        self.end(Terminator::Exit {
            unwind: self.depth,
            value,
        });
        Ok(())
    }
    fn record_place(&mut self, node: NodeId, place: &Place) {
        let places = self.places.entry(node).or_default();
        if !places.contains(place) {
            places.push(place.clone());
        }
    }

    /// Keep a declaration's exact place even after leaving its lexical
    /// environment. Only the live binding can grant access to this slot.
    fn declare_place(&mut self, symbol: SymbolId, place: Place) {
        if let Some(binding) = self.program.symbols().symbol(symbol) {
            self.record_place(binding.declaration, &place);
        }
        self.env.insert(symbol, place);
    }

    /// Both local and field initializers form the same bounded address. The
    /// receipt is already an exclusive acquisition at this point.
    fn form_address(
        &mut self,
        n: NodeId,
        ty: TypeId,
        source: Place,
    ) -> Result<Value, ValidationError> {
        let shape = self.shape(ty)?;
        let output = self.slot();
        self.emit(
            n,
            FlowInstruction::AddressOf {
                source,
                output,
                origin: LabelOrigin::Temporary(n),
                shape,
            },
        );
        Ok(Value {
            place: Place::whole(output),
            ty,
            owned: true,
        })
    }

    fn expr(&mut self, e: &ast::Expression) -> Result<Value, ValidationError> {
        let value = self.lower_expr(e)?;
        self.record_place(id(e), &value.place);
        Ok(value)
    }

    fn lower_expr(&mut self, e: &ast::Expression) -> Result<Value, ValidationError> {
        let n = id(e);
        let ty = self.ty(n)?;
        if let Some(mut query) = self
            .context
            .and_then(|c| c.expressions.layout_query(n))
            .or_else(|| self.program.expression_types().layout_query(n))
        {
            query.target = self.substitute(query.target)?;
            return Ok(self.bind(
                n,
                LabelOrigin::Temporary(n),
                ValueInit::Constant(ConstantValue {
                    origin: ConstantOrigin::TypeLayout(query),
                    ty,
                }),
                ty,
            ));
        }
        match e {
            ast::Expression::AddressOf(address) => {
                let source = self.expr(&address.source)?;
                let receipt = self.acquire(n, source, TEMP);
                let binding = self.form_address(n, ty, receipt.place.clone())?;
                self.emit(
                    n,
                    FlowInstruction::BindAddress {
                        binding: binding.place.clone(),
                        receipt: receipt.place,
                    },
                );
                self.emit(n, FlowInstruction::Limit(binding.place.clone()));
                Ok(binding)
            }
            ast::Expression::ValueOf(value) => {
                let binding = self.expr(&value.address)?;
                let shape = self.shape(ty)?;
                let output = self.slot();
                self.emit(
                    n,
                    FlowInstruction::ValueOf {
                        binding: binding.place,
                        output,
                        origin: LabelOrigin::Temporary(n),
                        shape,
                    },
                );
                Ok(Value {
                    place: Place::whole(output),
                    ty,
                    owned: true,
                })
            }
            ast::Expression::TypeLayout(_) => Err(gap("missing saved layout query")),
            ast::Expression::Await(a) => self.await_value(a),
            ast::Expression::Literal(ast::Literal::Boolean(b)) => {
                let shape = self.shape(ty)?;
                Ok(self.bind(
                    n,
                    LabelOrigin::Temporary(n),
                    ValueInit::Boolean(shape, b.value),
                    ty,
                ))
            }
            ast::Expression::Unit(_) | ast::Expression::Literal(_) => self.fresh(n, ty),
            ast::Expression::Name(_) | ast::Expression::SelfValue(_) => {
                let symbol = self
                    .context
                    .and_then(|c| c.callables.static_path(n))
                    .or_else(|| self.program.callable_types().static_path(n))
                    .map(|p| p.symbol)
                    .map(Ok)
                    .unwrap_or_else(|| self.symbol(n))?;
                if let Some(place) = self.env.get(&symbol) {
                    Ok(Value {
                        place: place.clone(),
                        ty,
                        owned: false,
                    })
                } else if self
                    .program
                    .symbols()
                    .symbol(symbol)
                    .is_some_and(|s| s.kind == crate::symbol::SymbolKind::Constant)
                {
                    let owner = self
                        .context
                        .and_then(|c| c.callables.static_path(n))
                        .or_else(|| self.program.callable_types().static_path(n))
                        .map(|p| p.owner)
                        .or_else(|| match e {
                            ast::Expression::Name(name) => name
                                .path
                                .segments
                                .iter()
                                .rev()
                                .nth(1)
                                .and_then(|s| self.program.generics().application(id(s)))
                                .map(|a| a.ty),
                            _ => None,
                        });
                    let origin = if let Some(owner) = owner {
                        let owner = self.substitute(owner)?;
                        if matches!(self.types.get(owner),Some(Type::Struct { arguments, .. }) if !arguments.is_empty())
                        {
                            ConstantOrigin::SpecializedSymbol { symbol, owner }
                        } else {
                            ConstantOrigin::Symbol(symbol)
                        }
                    } else {
                        ConstantOrigin::Symbol(symbol)
                    };
                    Ok(self.bind(
                        n,
                        LabelOrigin::Temporary(n),
                        ValueInit::Constant(ConstantValue { origin, ty }),
                        ty,
                    ))
                } else if matches!(self.types.get(ty), Some(Type::Callable(_))) {
                    self.fresh(n, ty)
                } else if self
                    .program
                    .symbols()
                    .symbol(symbol)
                    .is_some_and(|s| s.kind == crate::symbol::SymbolKind::Variant)
                {
                    let value = self.fresh(n, ty)?;
                    if self.types.is_scoped(ty) {
                        self.emit(n, FlowInstruction::Limit(value.place.clone()));
                    }
                    self.emit(
                        n,
                        FlowInstruction::RestrictAlternatives {
                            source: value.place.clone(),
                            allowed: std::collections::BTreeSet::from([symbol]),
                        },
                    );
                    Ok(value)
                } else {
                    Err(gap("missing resolved runtime binding"))
                }
            }
            ast::Expression::Unary(u) => {
                let v = self.expr(&u.operand)?;
                self.read(n, &v);
                if v.owned {
                    self.emit(n, FlowInstruction::Finalize(v.place));
                }
                self.fresh(n, ty)
            }
            ast::Expression::Binary(b) => {
                let left = self.expr(&b.left)?;
                self.read(n, &left);
                if matches!(
                    b.operator.kind,
                    ast::BinaryOperatorKind::LogicalAnd | ast::BinaryOperatorKind::LogicalOr
                ) {
                    let rhs = self.block(n);
                    let join = self.block(n);
                    let (yes, no) = if b.operator.kind == ast::BinaryOperatorKind::LogicalAnd {
                        (rhs, join)
                    } else {
                        (join, rhs)
                    };
                    self.end(Terminator::TestBoolean {
                        source: left.place.clone(),
                        yes: Edge::direct(yes),
                        no: Edge::direct(no),
                    });
                    self.current = Some(rhs);
                    let right = self.expr(&b.right)?;
                    self.read(n, &right);
                    if right.owned {
                        self.emit(n, FlowInstruction::Finalize(right.place));
                    }
                    self.end(Terminator::Jump(Edge::direct(join)));
                    self.current = Some(join);
                } else {
                    let right = self.expr(&b.right)?;
                    self.read(n, &right);
                    if right.owned {
                        self.emit(n, FlowInstruction::Finalize(right.place));
                    }
                }
                if left.owned {
                    self.emit(n, FlowInstruction::Finalize(left.place));
                }
                self.fresh(n, ty)
            }
            ast::Expression::Tuple(t) => {
                let mut components = BTreeMap::new();
                for (i, e) in t.elements.iter().enumerate() {
                    let v = self.expr(e)?;
                    let v = self.initialized(id(e), v);
                    components.insert(Component::Index(i as u64), v.place);
                }
                Ok(self.bind(
                    n,
                    LabelOrigin::Temporary(n),
                    ValueInit::Aggregate { ty, components },
                    ty,
                ))
            }
            ast::Expression::FieldAccess(f) => {
                let receiver = self.expr(&f.receiver)?;
                let member = self
                    .context
                    .and_then(|c| c.members.get(n))
                    .or_else(|| self.program.member_types().get(n))
                    .ok_or_else(|| gap("missing saved member"))?;
                if member.kind == types::MemberKind::Method {
                    let p = member
                        .signature
                        .as_ref()
                        .and_then(|s| s.receiver.as_ref())
                        .ok_or_else(|| gap("static method has no captured receiver"))?;
                    let captured = self.acquire(n, receiver, p.contract);
                    return Ok(self.bind(
                        n,
                        LabelOrigin::Temporary(n),
                        ValueInit::Aggregate {
                            ty,
                            components: BTreeMap::from([(
                                Component::Field(p.symbol),
                                captured.place,
                            )]),
                        },
                        ty,
                    ));
                }
                let shape = self.shape(receiver.ty)?;
                self.emit(
                    n,
                    FlowInstruction::Expand {
                        source: receiver.place.clone(),
                        shape,
                    },
                );
                Ok(Value {
                    place: receiver.place.component(Component::Field(member.symbol)),
                    ty,
                    owned: false,
                })
            }
            ast::Expression::Call(c) => self.call(c),
            ast::Expression::Question(q) => self.question(q),
            ast::Expression::Index(i) => self.index(i),
            ast::Expression::RangeAccess(range) => self.call(&range.call),
            ast::Expression::Closure(_) => {
                let mut components = BTreeMap::new();
                for s in super::shapes::closure_captures(self.program, n) {
                    let place = self
                        .env
                        .get(&s)
                        .cloned()
                        .ok_or_else(|| gap("capture has no active lexical slot"))?;
                    let t = self
                        .context
                        .and_then(|c| c.type_of_symbol(s))
                        .or_else(|| self.program.type_of_symbol(s))
                        .ok_or_else(|| gap("capture type missing"))?;
                    let t = self.substitute(t)?;
                    let v = self.initialized(
                        n,
                        Value {
                            place,
                            ty: t,
                            owned: false,
                        },
                    );
                    components.insert(Component::Field(s), v.place);
                }
                Ok(self.bind(
                    n,
                    LabelOrigin::Temporary(n),
                    ValueInit::Aggregate { ty, components },
                    ty,
                ))
            }
        }
    }
    /// Evaluate the receiver once, then apply the saved protocol calls in
    /// order. Primitive sequence methods share this path with user methods.
    fn method_receiver(&mut self, f: &ast::FieldAccessExpression) -> Result<Value, ValidationError> {
        let mut v = self.expr(&f.receiver)?;
        let chain = self
            .context
            .map(|c| &c.members)
            .unwrap_or_else(|| self.program.member_types())
            .dereferences(id(f))
            .to_vec();
        for step in chain {
            let mut finish = vec![];
            if v.owned {
                finish.push(v.place.slot);
            }
            let input = self.acquire(id(f), v, TEMP);
            finish.push(input.place.slot);
            let target = self.substitute(step.return_type)?;
            v = self.invoke_typed(id(f), &step, vec![input.place], finish, None, target)?;
        }
        Ok(v)
    }

    fn call(&mut self, c: &ast::CallExpression) -> Result<Value, ValidationError> {
        let n = id(c);
        if let Some(query) = self
            .context
            .and_then(|ctx| ctx.calls.sequence_query(n))
            .or_else(|| self.program.call_types().sequence_query(n))
            .cloned()
        {
            return self.sequence_query(c, query.kind);
        }
        if self
            .context
            .and_then(|ctx| ctx.calls.sequence_push(n))
            .or_else(|| self.program.call_types().sequence_push(n))
            .is_some()
        {
            return self.sequence_push(c);
        }
        if self
            .context
            .and_then(|ctx| ctx.calls.byte_range(n))
            .or_else(|| self.program.call_types().byte_range(n))
            .is_some()
        {
            return self.byte_range(c);
        }
        let saved = self
            .context
            .and_then(|t| t.calls.get(n))
            .or_else(|| self.program.call_types().get(n))
            .cloned()
            .ok_or_else(|| gap("missing saved call typing"))?;
        let mut arguments = vec![];
        let mut cleanup = vec![];
        let mut descriptor = None;
        let sig = self.program.signature_of(saved.declaration);
        let callee_ty = self.ty(id(&*c.callee))?;
        let contracts = match self.types.get(callee_ty) {
            Some(Type::Callable(c)) => c.contracts.clone(),
            _ => vec![],
        };
        if let (Some(sig), ast::Expression::FieldAccess(f)) = (sig, &*c.callee) {
            if let Some(receiver) = &sig.receiver {
                let v = self.method_receiver(f)?;
                if v.owned {
                    cleanup.push(v.place.slot);
                }
                let selected = self
                    .context
                    .and_then(|c| c.members.get(id(f)))
                    .or_else(|| self.program.member_types().get(id(f)))
                    .and_then(|m| m.signature.as_ref())
                    .and_then(|s| s.receiver.as_ref())
                    .and_then(|r| r.ty.type_id());
                let expected =
                    self.substitute(selected.unwrap_or(receiver.ty.type_id().unwrap()))?;
                let v = if expected != v.ty
                    && matches!(self.types.get(expected), Some(Type::Partial { .. }))
                {
                    let shape = self.shape(expected)?;
                    self.bind(
                        n,
                        LabelOrigin::Temporary(n),
                        ValueInit::View {
                            source: v.place,
                            shape,
                            read: receiver.contract.read,
                        },
                        expected,
                    )
                } else {
                    self.acquire(n, v, receiver.contract)
                };
                cleanup.push(v.place.slot);
                arguments.push(v.place);
            }
        } else {
            let target = self.expr(&c.callee)?;
            if self
                .program
                .node(saved.declaration)
                .is_some_and(|c| c.as_any().is::<ast::ClosureExpression>())
            {
                if target.owned {
                    cleanup.push(target.place.slot);
                }
                let v = self.acquire(n, target, TEMP);
                cleanup.push(v.place.slot);
                descriptor = Some(v.place);
            } else if let Some(receiver) = sig.and_then(|s| s.receiver.as_ref()) {
                let borrowed = self.acquire(n, target, TEMP);
                cleanup.push(borrowed.place.slot);
                let receiver_ty = self.substitute(receiver.ty.type_id().unwrap())?;
                let v = self.acquire(
                    n,
                    Value {
                        place: borrowed.place.component(Component::Field(receiver.symbol)),
                        ty: receiver_ty,
                        owned: false,
                    },
                    receiver.contract,
                );
                cleanup.push(v.place.slot);
                arguments.push(v.place);
            } else if target.owned {
                self.emit(n, FlowInstruction::Finalize(target.place));
            }
        }
        let ty = self.ty(n)?;
        // A directly initialized address field is scoped at the constructor
        // call even when the holder has no explicit qualifier. A retained
        // nested holder keeps its earlier limit instead.
        let mut address_fields = vec![];
        if self
            .program
            .signatures()
            .constructor_at(saved.declaration)
            .is_some()
        {
            if self.shapes.get(ty).is_none() {
                self.shape(ty)?;
            }
            let shape = self
                .shapes
                .get(ty)
                .ok_or_else(|| gap("missing constructor shape"))?;
            for (&field, child) in &shape.children {
                if let Some(Type::Address(target)) = self.types.get(child.ty) {
                    address_fields.push((field, *target));
                }
            }
        }
        for (i, arg) in c.arguments.iter().enumerate() {
            let v = self.expr(&arg.value)?;
            if v.owned {
                cleanup.push(v.place.slot);
            }
            let contract = sig
                .and_then(|s| s.parameters.get(i))
                .map(|p| p.contract)
                .or_else(|| contracts.get(i).copied())
                .unwrap_or(TEMP);
            let expected = self.substitute(saved.parameters[i])?;
            if !contract.retain
                && address_fields.iter().any(|&(_, target)| target == expected)
                && self
                    .program
                    .signature_of(saved.declaration)
                    .is_some_and(|sig| {
                        sig.return_contract
                            .alternatives
                            .iter()
                            .flatten()
                            .any(|s| s.parameter == i)
                    })
            {
                self.emit(
                    id(arg),
                    FlowInstruction::CheckTemporarySource(v.place.clone()),
                );
            }
            let v = self.call_argument(id(arg), v, expected, contract)?;
            cleanup.push(v.place.slot);
            arguments.push(v.place);
        }
        let result = self.invoke_typed(n, &saved, arguments, cleanup, descriptor, ty)?;
        for (field, _) in address_fields {
            self.emit(n, FlowInstruction::Limit(result.place.component(field)));
        }
        Ok(result)
    }
    fn call_argument(
        &mut self,
        n: NodeId,
        value: Value,
        expected: TypeId,
        contract: ParameterContract,
    ) -> Result<Value, ValidationError> {
        if expected != value.ty && matches!(self.types.get(expected), Some(Type::Partial { .. })) {
            if contract.retain {
                return Err(gap("retain cannot be applied to an acquisition view"));
            }
            let shape = self.shape(expected)?;
            Ok(self.bind(
                n,
                LabelOrigin::Temporary(n),
                ValueInit::View {
                    source: value.place,
                    shape,
                    read: contract.read,
                },
                expected,
            ))
        } else {
            Ok(self.acquire(n, value, contract))
        }
    }
    fn invoke_typed(
        &mut self,
        n: NodeId,
        saved: &types::CallTyping,
        arguments: Vec<Place>,
        cleanup: Vec<SlotId>,
        descriptor: Option<Place>,
        ty: TypeId,
    ) -> Result<Value, ValidationError> {
        let sig = self.program.signature_of(saved.declaration);
        let mut bindings = vec![];
        for (s, t) in saved.substitution.iter() {
            bindings.push((s, self.substitute(t)?));
        }
        bindings.sort_by_key(|x| x.0);
        let key = super::effects::callable_key(self.program, saved.declaration, bindings);
        let output = self.slot();
        if sig.is_some_and(|signature| signature.is_async) {
            if descriptor.is_some() {
                return Err(gap(
                    "async closure descriptors require a generated interface",
                ));
            }
            self.emit(
                n,
                FlowInstruction::Capture {
                    ty,
                    operands: arguments,
                    output,
                    origin: LabelOrigin::Temporary(n),
                },
            );
            self.emit(
                n,
                FlowInstruction::Finish {
                    slots: cleanup,
                    survivors: vec![Place::whole(output)],
                },
            );
        } else {
            self.emit(
                n,
                FlowInstruction::Invoke {
                    callee: key,
                    arguments,
                    descriptor,
                    output,
                    cleanup,
                },
            );
        }
        if self.types.is_scoped(ty)
            && self.program.node(saved.declaration).is_some_and(|node| {
                node.as_any().is::<ast::ConstructorDefinition>()
                    || node.as_any().is::<ast::EnumVariant>()
            })
        {
            self.emit(n, FlowInstruction::Limit(Place::whole(output)));
        }
        Ok(Value {
            place: Place::whole(output),
            ty,
            owned: true,
        })
    }
    fn statement(&mut self, s: &ast::Statement) -> Result<(), ValidationError> {
        let n = id(s);
        match s {
            ast::Statement::Variable(v) => {
                let typed = self
                    .context
                    .and_then(|c| c.values.initialization(n))
                    .or_else(|| self.program.value_types().initialization(n))
                    .ok_or_else(|| gap("missing saved initialization typing"))?;
                let operator = typed.operator;
                let request = v.scope_mutation();
                let source = self.expr(&v.initializer)?;
                match &v.binding {
                    ast::Binding::Name(name) => {
                        self.initialize_binding(
                            name,
                            source,
                            operator,
                            id(&v.initializer),
                            request.as_ref(),
                        )?;
                    }
                    ast::Binding::Tuple(tuple) => {
                        // The saved tuple shape resolves the aggregate request
                        // into exact component operands before RHS preparation.
                        // Each selected source/receiver below is already bound;
                        // do not pass an unresolved whole-tuple request as if it
                        // described one of those individual bindings.
                        let ty = source.ty;
                        let Some(Type::Tuple(elements)) = self.types.get(ty).cloned() else {
                            return Err(gap("missing tuple initialization shape"));
                        };
                        if operator == ast::AssignmentOperatorKind::Temporary {
                            self.emit(
                                n,
                                FlowInstruction::CheckTemporarySource(source.place.clone()),
                            );
                            let source = self.acquire(n, source, TEMP);
                            for (i, name) in tuple.names.iter().enumerate() {
                                let selected = Value {
                                    place: source.place.component(Component::Index(i as u64)),
                                    ty: elements[i],
                                    owned: false,
                                };
                                self.initialize_binding(
                                    name,
                                    selected,
                                    operator,
                                    id(&v.initializer),
                                    None,
                                )?;
                            }
                        } else {
                            let bundle = self.reserve_value(n, LabelOrigin::Temporary(n), ty)?;
                            let effect = self.assignment_effect(&source, operator);
                            self.emit_assignment(
                                n,
                                id(&v.initializer),
                                n,
                                bundle.place.clone(),
                                &source,
                                effect,
                                false,
                                None,
                            )?;
                            self.finish_assignment_source(
                                n,
                                &source,
                                effect,
                                &[bundle.place.clone()],
                            );
                            let mut components = vec![];
                            let mut parts = vec![];
                            for (i, &ty) in elements.iter().enumerate() {
                                let slot = self.slot();
                                components.push((
                                    Component::Index(i as u64),
                                    slot,
                                    LabelOrigin::Temporary(n),
                                ));
                                parts.push(Value {
                                    place: Place::whole(slot),
                                    ty,
                                    owned: true,
                                });
                            }
                            self.emit(
                                n,
                                FlowInstruction::Unpack {
                                    source: bundle.place.clone(),
                                    components,
                                },
                            );
                            let mut survivors = vec![];
                            for (name, part) in tuple.names.iter().zip(parts) {
                                survivors.push(self.initialize_binding(
                                    name,
                                    part,
                                    operator,
                                    id(&v.initializer),
                                    None,
                                )?);
                            }
                            self.emit(
                                n,
                                FlowInstruction::Finish {
                                    slots: vec![bundle.place.slot],
                                    survivors,
                                },
                            );
                        }
                    }
                }
            }
            ast::Statement::Yield(_) => self.emit(n, FlowInstruction::Suspend),
            ast::Statement::Expression(e) => {
                let v = self.expr(&e.expression)?;
                self.read(n, &v);
                if v.owned {
                    self.emit(n, FlowInstruction::Finalize(v.place));
                }
            }
            ast::Statement::Block(b) => self.body(b, false)?,
            ast::Statement::Return(r) => {
                let value = r.value.as_ref().map(|e| self.expr(e)).transpose()?;
                self.return_value(n, value)?;
            }
            ast::Statement::If(i) => self.if_instruction(i)?,
            ast::Statement::Match(m) => self.match_instruction(m)?,
            ast::Statement::With(w) => self.with_instruction(w)?,
            ast::Statement::While(w) => {
                if let ast::Condition::Let(c) = &w.condition {
                    return self.while_let(w, c);
                }
                let header = self.block(n);
                let body = self.block(n);
                let end = self.block(n);
                self.end(Terminator::Jump(Edge::direct(header)));
                self.current = Some(header);
                self.branch(&w.condition, body, end)?;
                self.loops.push(LoopTarget {
                    next: header,
                    end,
                    depth: self.depth,
                });
                self.current = Some(body);
                self.body(&w.body, false)?;
                self.end(Terminator::Jump(Edge::direct(header)));
                self.loops.pop();
                self.current = Some(end);
            }
            ast::Statement::Loop(l) => {
                let header = self.block(n);
                let end = self.block(n);
                self.end(Terminator::Jump(Edge::direct(header)));
                self.loops.push(LoopTarget {
                    next: header,
                    end,
                    depth: self.depth,
                });
                self.current = Some(header);
                self.body(&l.body, false)?;
                self.end(Terminator::Jump(Edge::direct(header)));
                self.loops.pop();
                self.current = Some(end);
            }
            ast::Statement::For(f) => self.for_instruction(f)?,
            ast::Statement::Break(_) | ast::Statement::Continue(_) => {
                let target = *self
                    .loops
                    .last()
                    .ok_or_else(|| gap("control exit outside loop"))?;
                self.end(Terminator::Jump(Edge {
                    target: if matches!(s, ast::Statement::Break(_)) {
                        target.end
                    } else {
                        target.next
                    },
                    unwind: self.depth - target.depth,
                    carry: None,
                }));
            }
            ast::Statement::Assignment(a) => {
                let (target, target_temporaries) = self.place(&a.target)?;
                let ty = self
                    .context
                    .and_then(|c| c.values.assignment(n))
                    .or_else(|| self.program.value_types().assignment(n))
                    .map(|t| t.target)
                    .ok_or_else(|| gap("missing saved assignment typing"))?;
                let ty = self.substitute(ty)?;
                // A direct field initializer installs the constructor's
                // existing parameter receipt in the caller-created result.
                // A local address has its own, shorter activation instead.
                let (value, receipt) = if matches!(self.types.get(ty), Some(Type::Address(_))) {
                    let Some(owner) = &self.construction else {
                        return Err(ValidationError::ImmutableAddress);
                    };
                    if target.slot != owner.place.slot || target.path.len() != 1 {
                        return Err(ValidationError::InvalidAddressOrigin);
                    }
                    let ast::Expression::AddressOf(address) = &a.value else {
                        return Err(ValidationError::InvalidAddressOrigin);
                    };
                    let expr = id(&a.value);
                    let ty = self.ty(expr)?;
                    let source = self.expr(&address.source)?;
                    let value = self.form_address(expr, ty, source.place.clone())?;
                    self.record_place(expr, &value.place);
                    (value, Some(source.place))
                } else {
                    (self.expr(&a.value)?, None)
                };
                let value = if !matches!(
                    a.operator.kind,
                    ast::AssignmentOperatorKind::Assign | ast::AssignmentOperatorKind::Temporary
                ) {
                    self.emit(
                        n,
                        FlowInstruction::Access {
                            source: target.clone(),
                            write: false,
                        },
                    );
                    self.read(n, &value);
                    if value.owned {
                        self.emit(n, FlowInstruction::Finalize(value.place));
                    }
                    self.fresh(n, ty)?
                } else {
                    value
                };
                let effect = self.assignment_effect(&value, a.operator.kind);
                let acquired = target.path.is_empty() && target_temporaries.contains(&target.slot);
                let source_node = if matches!(
                    a.operator.kind,
                    ast::AssignmentOperatorKind::Assign | ast::AssignmentOperatorKind::Temporary
                ) {
                    id(&a.value)
                } else {
                    n
                };
                self.emit_assignment(
                    n,
                    source_node,
                    id(&a.target),
                    target.clone(),
                    &value,
                    effect,
                    acquired,
                    a.scope_mutation().as_ref(),
                )?;
                self.finish_assignment_source(
                    n,
                    &value,
                    effect,
                    if acquired {
                        &[]
                    } else {
                        std::slice::from_ref(&target)
                    },
                );
                self.emit(
                    n,
                    FlowInstruction::Finish {
                        slots: target_temporaries,
                        survivors: vec![],
                    },
                );
                if let Some(receipt) = receipt {
                    self.emit(
                        n,
                        FlowInstruction::BindAddress {
                            binding: target.clone(),
                            receipt,
                        },
                    );
                }
                self.emit(n, FlowInstruction::FinishProjection(target));
            }
            ast::Statement::Conditional(c) => {
                for s in &c.statements {
                    if self.program.is_active(id(s)) != Some(false) {
                        self.statement(s)?;
                    }
                }
            }
            ast::Statement::Struct(_) | ast::Statement::Enum(_) => {}
            ast::Statement::Unchecked(u) => self.body(&u.body, false)?,
            ast::Statement::Native(native) => {
                let mut operands = vec![];
                for part in &native.parts {
                    if let ast::NativePart::Operand(value) = part {
                        operands.push(self.expr(value)?.place);
                    }
                }
                self.emit(n, FlowInstruction::OpaqueEffect { operands });
            }
        }
        Ok(())
    }
    fn branch(
        &mut self,
        c: &ast::Condition,
        yes: BlockId,
        no: BlockId,
    ) -> Result<(), ValidationError> {
        let ast::Condition::Expression(e) = c else {
            return Err(gap("let condition requires alternative payload projection"));
        };
        let n = id(e);
        let v = self.expr(e)?;
        self.read(n, &v);
        let v = if v.owned { v } else { self.initialized(n, v) };
        let a = self.block(n);
        let b = self.block(n);
        self.end(Terminator::TestBoolean {
            source: v.place.clone(),
            yes: Edge::direct(a),
            no: Edge::direct(b),
        });
        self.current = Some(a);
        self.emit(n, FlowInstruction::Finalize(v.place.clone()));
        self.end(Terminator::Jump(Edge::direct(yes)));
        self.current = Some(b);
        self.emit(n, FlowInstruction::Finalize(v.place));
        self.end(Terminator::Jump(Edge::direct(no)));
        Ok(())
    }
    fn if_instruction(&mut self, i: &ast::IfInstruction) -> Result<(), ValidationError> {
        if let ast::Condition::Let(c) = &i.condition {
            return self.if_let(i, c);
        }
        let n = id(i);
        let yes = self.block(n);
        let no = self.block(n);
        let join = self.block(n);
        self.branch(&i.condition, yes, no)?;
        self.current = Some(yes);
        self.body(&i.body, false)?;
        self.end(Terminator::Jump(Edge::direct(join)));
        self.current = Some(no);
        if let Some(other) = &i.otherwise {
            match other {
                ast::ElseBranch::Block(b) => self.body(b, false)?,
                ast::ElseBranch::If(i) => self.if_instruction(i)?,
            }
        }
        self.end(Terminator::Jump(Edge::direct(join)));
        self.current = Some(join);
        Ok(())
    }
    fn place(&mut self, p: &ast::PlaceExpression) -> Result<(Place, Vec<SlotId>), ValidationError> {
        let s = self.symbol(id(&p.base))?;
        let mut place = self
            .env
            .get(&s)
            .cloned()
            .ok_or_else(|| gap("missing place binding"))?;
        let ty = self
            .context
            .and_then(|c| c.type_of_symbol(s))
            .or_else(|| self.program.type_of_symbol(s))
            .ok_or_else(|| gap("missing place base type"))?;
        let mut ty = self.substitute(ty)?;
        self.record_place(id(&p.base), &place);
        let mut temporaries = vec![];
        for projection in &p.projections {
            match projection {
                ast::PlaceProjection::Field(f) => {
                    let s = self
                        .context
                        .and_then(|c| c.values.place_member(id(f)))
                        .or_else(|| self.program.value_types().place_member(id(f)))
                        .ok_or_else(|| gap("missing field projection"))?;
                    let shape = self.shape(ty)?;
                    self.emit(
                        id(f),
                        FlowInstruction::Expand {
                            source: place.clone(),
                            shape,
                        },
                    );
                    place = place.component(Component::Field(s));
                    self.record_place(id(f), &place);
                    ty = self.ty(id(f))?;
                }
                ast::PlaceProjection::Index(i) => {
                    let saved = self
                        .context
                        .and_then(|c| c.values.index(id(i)))
                        .or_else(|| self.program.value_types().index(id(i)))
                        .ok_or_else(|| gap("missing saved indexed-place typing"))?;
                    if saved.method.is_none()
                        && matches!(self.types.get(saved.receiver), Some(Type::Sequence(_)))
                    {
                        let result = self.sequence_index(
                            id(i),
                            Value {
                                place,
                                ty,
                                owned: false,
                            },
                            &i.index,
                            saved.result,
                        )?;
                        place = result.place;
                        self.record_place(id(i), &place);
                        ty = result.ty;
                        continue;
                    }
                    let symbol = saved
                        .method
                        .ok_or_else(|| gap("indexed place has no saved implementation"))?;
                    let contract = self
                        .program
                        .signature(symbol)
                        .and_then(|s| s.receiver.as_ref())
                        .ok_or_else(|| gap("indexed place has no receiver contract"))?
                        .contract;
                    let receiver = self.acquire(
                        id(i),
                        Value {
                            place,
                            ty,
                            owned: false,
                        },
                        contract,
                    );
                    let index = self.expr(&i.index)?;
                    let result = self.method(id(i), symbol, receiver, vec![index])?;
                    place = result.place;
                    self.record_place(id(i), &place);
                    ty = result.ty;
                    temporaries.push(place.slot);
                }
            }
        }
        self.record_place(id(p), &place);
        Ok((place, temporaries))
    }
}
