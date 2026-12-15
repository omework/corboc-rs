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
use std::collections::{BTreeMap, HashMap};
mod control;
mod protocols;

const TEMP: ParameterContract = ParameterContract {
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
    loops: Vec<LoopTarget>,
}
impl<'a> Lowerer<'a> {
    pub fn compile(
        program: &'a Program,
        types: &'a mut TypeTable,
        shapes: &'a mut ShapeTable,
        key: BodyKey,
    ) -> Result<CallableEffects, ValidationError> {
        let context = program.body_types().get(&key).or_else(|| {
            program.body_types().contexts().find(|c| {
                c.key.arguments == key.arguments && c.node_types.contains_key(&key.declaration)
            })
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
            loops: vec![],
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
            if sig.is_async {
                return Err(gap("asynchronous effects require a proved join contract"));
            }
            let annotations =
                if let Some(f) = component.as_any().downcast_ref::<ast::FunctionDefinition>() {
                    &f.header.annotations
                } else if let Some(m) = component.as_any().downcast_ref::<ast::MethodDefinition>() {
                    &m.header.annotations
                } else {
                    return Err(gap("callable signature has no definition"));
                };
            for annotation in annotations {
                if matches!(
                    annotation,
                    ast::Annotation::Branch(_)
                        | ast::Annotation::BranchJoin(_)
                        | ast::Annotation::BranchAwaitJoin(_)
                ) {
                    return Err(gap(
                        "concurrent callable effects require a proved join contract",
                    ));
                }
            }
            return_type = l.substitute(program.function_return_type(sig.symbol).unwrap())?;
            for p in sig.receiver.iter().chain(&sig.parameters) {
                let ty = l.substitute(
                    p.ty.type_id()
                        .ok_or_else(|| gap("unresolved parameter shape"))?,
                )?;
                let slot = l.slot();
                l.env.insert(p.symbol, Place::whole(slot));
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
                l.env.insert(symbol, Place::whole(slot));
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
                l.env
                    .insert(s, Place::whole(descriptor).component(Component::Field(s)));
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
            return Ok(CallableEffects {
                key,
                parameter_scope,
                parameters,
                return_type: ty,
                graph: l.graph,
                origins: l.origins,
                captures,
            });
        } else {
            return Err(gap("callable kind has no compiled effect program"));
        }
        let parameter_scope = l.opened(key.declaration)?;
        l.body(body, true)?;
        if l.current.is_some() {
            l.end(Terminator::Exit {
                unwind: l.depth,
                value: None,
            });
        }
        Ok(CallableEffects {
            key,
            parameter_scope,
            parameters,
            return_type,
            graph: l.graph,
            origins: l.origins,
            captures,
        })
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
    fn end(&mut self, t: Terminator) {
        if let Some(b) = self.current.take() {
            self.graph.blocks[b.0].terminator = t;
        }
    }
    fn bind(&mut self, n: NodeId, origin: LabelOrigin, value: ValueInit, ty: TypeId) -> Value {
        let slot = self.slot();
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
    fn body(&mut self, b: &ast::Block, return_tail: bool) -> Result<(), ValidationError> {
        if b.annotations.iter().any(|a| {
            matches!(
                a,
                ast::Annotation::Lock(_)
                    | ast::Annotation::LockOn(_)
                    | ast::Annotation::Branch(_)
                    | ast::Annotation::BranchJoin(_)
                    | ast::Annotation::BranchAwaitJoin(_)
            )
        }) {
            return Err(gap(
                "runtime synchronization annotation requires a validated intrinsic effect contract",
            ));
        }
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
        let value = v
            .map(|v| {
                if v.owned && v.place.path.is_empty() {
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
    fn expr(&mut self, e: &ast::Expression) -> Result<Value, ValidationError> {
        let n = id(e);
        let ty = self.ty(n)?;
        match e {
            ast::Expression::Literal(ast::Literal::Boolean(b)) => {
                let shape = self.shape(ty)?;
                Ok(self.bind(
                    n,
                    LabelOrigin::Temporary(n),
                    ValueInit::Boolean(shape, b.value),
                    ty,
                ))
            }
            ast::Expression::Literal(_) => self.fresh(n, ty),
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
                } else if matches!(self.types.get(ty), Some(Type::Callable(_))) {
                    self.fresh(n, ty)
                } else if self
                    .program
                    .symbols()
                    .symbol(symbol)
                    .is_some_and(|s| s.kind == crate::symbol::SymbolKind::Variant)
                {
                    let value = self.fresh(n, ty)?;
                    self.emit(
                        n,
                        FlowInstruction::RestrictAlternatives {
                            source: value.place.clone(),
                            allowed: std::collections::BTreeSet::from([symbol]),
                        },
                    );
                    Ok(value)
                } else {
                    Err(gap(
                        "constant storage semantics must be specified before acquisition",
                    ))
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
    fn call(&mut self, c: &ast::CallExpression) -> Result<Value, ValidationError> {
        let n = id(c);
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
                let v = self.expr(&f.receiver)?;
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
            let v = if expected != v.ty
                && matches!(self.types.get(expected), Some(Type::Partial { .. }))
            {
                if contract.retain {
                    return Err(gap("retain cannot be applied to an acquisition view"));
                }
                let shape = self.shape(expected)?;
                self.bind(
                    id(arg),
                    LabelOrigin::Temporary(id(arg)),
                    ValueInit::View {
                        source: v.place,
                        shape,
                        read: contract.read,
                    },
                    expected,
                )
            } else {
                self.acquire(id(arg), v, contract)
            };
            cleanup.push(v.place.slot);
            arguments.push(v.place);
        }
        let mut bindings = vec![];
        for (s, t) in saved.substitution.iter() {
            bindings.push((s, self.substitute(t)?));
        }
        bindings.sort_by_key(|x| x.0);
        let key = super::effects::callable_key(self.program, saved.declaration, bindings);
        let ty = self.ty(n)?;
        let output = self.slot();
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
                let value = self.expr(&v.initializer)?;
                let value = self.initialized(n, value);
                match &v.binding {
                    ast::Binding::Name(name) => {
                        let symbol = self.declared(id(name))?;
                        let slot = self.slot();
                        self.emit(
                            n,
                            FlowInstruction::Bind {
                                slot,
                                origin: LabelOrigin::Binding(symbol),
                                value: ValueInit::Move(value.place),
                            },
                        );
                        self.env.insert(symbol, Place::whole(slot));
                    }
                    ast::Binding::Tuple(tuple) => {
                        let Some(Type::Tuple(elements)) = self.types.get(value.ty).cloned() else {
                            return Err(gap("missing tuple binding shape"));
                        };
                        for (i, name) in tuple.names.iter().enumerate() {
                            let source = Value {
                                place: value.place.component(Component::Index(i as u64)),
                                ty: elements[i],
                                owned: false,
                            };
                            let selected = self.initialized(id(name), source);
                            let symbol = self.declared(id(name))?;
                            let slot = self.slot();
                            self.emit(
                                n,
                                FlowInstruction::Bind {
                                    slot,
                                    origin: LabelOrigin::Binding(symbol),
                                    value: ValueInit::Move(selected.place),
                                },
                            );
                            self.env.insert(symbol, Place::whole(slot));
                        }
                    }
                }
            }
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
                let v = self.expr(&a.value)?;
                let ty = self
                    .context
                    .and_then(|c| c.values.assignment(n))
                    .or_else(|| self.program.value_types().assignment(n))
                    .map(|v| v.target)
                    .ok_or_else(|| gap("missing assignment type"))?;
                let ty = self.substitute(ty)?;
                if self.scalar(ty) {
                    let v = if a.operator.kind != ast::AssignmentOperatorKind::Assign {
                        self.emit(
                            n,
                            FlowInstruction::Access {
                                source: target.clone(),
                                write: false,
                            },
                        );
                        self.read(n, &v);
                        if v.owned {
                            self.emit(n, FlowInstruction::Finalize(v.place));
                        }
                        self.fresh(n, ty)?
                    } else {
                        v
                    };
                    self.emit(
                        n,
                        FlowInstruction::Write {
                            target,
                            source: v.place.clone(),
                        },
                    );
                    if v.owned {
                        self.emit(n, FlowInstruction::Finalize(v.place));
                    }
                } else {
                    if target.path.is_empty() && !target_temporaries.is_empty() {
                        return Err(gap(
                            "composite indexed replacement requires a writable-cell effect contract",
                        ));
                    }
                    let v = self.initialized(n, v);
                    if target.path.is_empty() {
                        self.emit(
                            n,
                            FlowInstruction::Rebind {
                                slot: target.slot,
                                origin: LabelOrigin::Temporary(n),
                                value: ValueInit::Move(v.place),
                            },
                        );
                    } else {
                        self.emit(
                            n,
                            FlowInstruction::Replace {
                                target,
                                source: v.place,
                            },
                        );
                    }
                }
                self.emit(
                    n,
                    FlowInstruction::Finish {
                        slots: target_temporaries,
                        survivors: vec![],
                    },
                );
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
                    ty = self.ty(id(f))?;
                }
                ast::PlaceProjection::Index(i) => {
                    let member = self
                        .context
                        .and_then(|c| c.members.get(id(i)))
                        .or_else(|| self.program.member_types().get(id(i)))
                        .ok_or_else(|| gap("missing saved indexed-place method"))?;
                    let symbol = member.symbol;
                    let contract = member
                        .signature
                        .as_ref()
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
                    ty = result.ty;
                    temporaries.push(place.slot);
                }
            }
        }
        Ok((place, temporaries))
    }
}
