//! Temporary equality constraints. Unknowns never enter the semantic type table.
use crate::types::{Type, TypeId, TypeTable};
use std::collections::{HashMap, HashSet};

pub(crate) type Slot = usize;
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shape {
    Unknown,
    Known(TypeId),
    Tuple(Vec<Slot>),
    Apply {
        prototype: TypeId,
        head: Slot,
        arguments: Vec<Slot>,
    },
    Construct {
        prototype: TypeId,
        children: Vec<Slot>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    parent: Slot,
    rank: u32,
    shape: Shape,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Graph {
    entries: Vec<Entry>,
    known: HashMap<TypeId, Slot>,
}
#[derive(Clone, Debug)]
pub(crate) enum Conflict {
    Types { expected: TypeId, actual: TypeId },
    NotTuple(TypeId),
    TupleArity { expected: usize, actual: usize },
    Recursive,
}
impl Graph {
    pub fn unknown(&mut self) -> Slot {
        self.add(Shape::Unknown)
    }
    fn add(&mut self, shape: Shape) -> Slot {
        let slot = self.entries.len();
        self.entries.push(Entry {
            parent: slot,
            rank: 0,
            shape,
        });
        slot
    }
    pub fn known(&mut self, ty: TypeId) -> Slot {
        if let Some(&slot) = self.known.get(&ty) {
            return slot;
        }
        let slot = self.add(Shape::Known(ty));
        self.known.insert(ty, slot);
        slot
    }
    /// Create a call-local structural type; rigid declaration parameters remain
    /// rigid unless explicitly present in `variables`.
    pub fn instantiate(
        &mut self,
        ty: TypeId,
        variables: &HashMap<crate::symbol::SymbolId, Slot>,
        types: &TypeTable,
    ) -> Slot {
        if let Some(Type::Parameter { symbol, arguments }) = types.get(ty) {
            if arguments.is_empty() {
                if let Some(&slot) = variables.get(symbol) {
                    return slot;
                }
            } else if let Some(&head) = variables.get(symbol) {
                let arguments = arguments
                    .iter()
                    .map(|&t| self.instantiate(t, variables, types))
                    .collect();
                return self.add(Shape::Apply {
                    prototype: ty,
                    head,
                    arguments,
                });
            }
        }
        let children = children(types.get(ty).unwrap());
        if children.is_empty() {
            return self.known(ty);
        }
        let slots = children
            .into_iter()
            .map(|t| self.instantiate(t, variables, types))
            .collect();
        if matches!(types.get(ty), Some(Type::Tuple(_))) {
            self.tuple(slots)
        } else {
            self.construct(ty, slots)
        }
    }
    pub fn construct(&mut self, prototype: TypeId, children: Vec<Slot>) -> Slot {
        self.add(Shape::Construct {
            prototype,
            children,
        })
    }
    pub fn tuple(&mut self, elements: Vec<Slot>) -> Slot {
        self.add(Shape::Tuple(elements))
    }
    fn root(&self, mut slot: Slot) -> Slot {
        while self.entries[slot].parent != slot {
            slot = self.entries[slot].parent;
        }
        slot
    }
    fn contains(&self, slot: Slot, target: Slot, seen: &mut HashSet<Slot>) -> bool {
        let slot = self.root(slot);
        if slot == target {
            return true;
        }
        if !seen.insert(slot) {
            return false;
        }
        match &self.entries[slot].shape {
            Shape::Tuple(elements)
            | Shape::Construct {
                children: elements, ..
            } => elements.iter().any(|&s| self.contains(s, target, seen)),
            Shape::Apply {
                head, arguments, ..
            } => {
                self.contains(*head, target, seen)
                    || arguments.iter().any(|&s| self.contains(s, target, seen))
            }
            _ => false,
        }
    }
    pub fn unify(
        &mut self,
        expected: Slot,
        actual: Slot,
        types: &TypeTable,
    ) -> Result<(), Conflict> {
        let mut pending = vec![(expected, actual)];
        while let Some((expected, actual)) = pending.pop() {
            let mut r = self.root(expected);
            let mut p = self.root(actual);
            if r == p {
                continue;
            }
            let rs = self.entries[r].shape.clone();
            let ps = self.entries[p].shape.clone();
            let shape = match (&rs, &ps) {
                (Shape::Unknown, _) => ps.clone(),
                (_, Shape::Unknown) => rs.clone(),
                (Shape::Known(r), Shape::Known(p)) => {
                    if r != p {
                        return Err(Conflict::Types {
                            expected: *r,
                            actual: *p,
                        });
                    }
                    rs.clone()
                }
                (Shape::Tuple(r), Shape::Tuple(p)) => {
                    if r.len() != p.len() {
                        return Err(Conflict::TupleArity {
                            expected: r.len(),
                            actual: p.len(),
                        });
                    }
                    pending.extend(r.iter().copied().zip(p.iter().copied()).rev());
                    rs.clone()
                }
                (
                    Shape::Construct {
                        prototype: r,
                        children: rc,
                    },
                    Shape::Construct {
                        prototype: p,
                        children: pc,
                    },
                ) => {
                    if !same_head(types.get(*r).unwrap(), types.get(*p).unwrap())
                        || rc.len() != pc.len()
                    {
                        return Err(Conflict::Types {
                            expected: *r,
                            actual: *p,
                        });
                    }
                    pending.extend(rc.iter().copied().zip(pc.iter().copied()).rev());
                    rs.clone()
                }
                (
                    Shape::Construct {
                        prototype,
                        children: elements,
                    },
                    Shape::Known(ty),
                )
                | (
                    Shape::Known(ty),
                    Shape::Construct {
                        prototype,
                        children: elements,
                    },
                ) => {
                    if !same_head(types.get(*prototype).unwrap(), types.get(*ty).unwrap()) {
                        return Err(Conflict::Types {
                            expected: *prototype,
                            actual: *ty,
                        });
                    }
                    let children = children(types.get(*ty).unwrap());
                    if children.len() != elements.len() {
                        return Err(Conflict::Types {
                            expected: *prototype,
                            actual: *ty,
                        });
                    }
                    for (child, &element) in children.into_iter().zip(elements).rev() {
                        let known = self.known(child);
                        pending.push((known, element));
                    }
                    Shape::Known(*ty)
                }
                (
                    Shape::Apply {
                        prototype,
                        head,
                        arguments,
                    },
                    other,
                )
                | (
                    other,
                    Shape::Apply {
                        prototype,
                        head,
                        arguments,
                    },
                ) => {
                    let (other_head, other_args) = match other {
                        Shape::Apply {
                            head, arguments, ..
                        } => (*head, arguments.clone()),
                        Shape::Known(ty) => {
                            let value = types.get(*ty).unwrap();
                            if value.symbol().is_none() {
                                return Err(Conflict::Types {
                                    expected: *prototype,
                                    actual: *ty,
                                });
                            }
                            let h = self.construct(*ty, vec![]);
                            let a = children(value).into_iter().map(|t| self.known(t)).collect();
                            (h, a)
                        }
                        Shape::Construct {
                            prototype: ty,
                            children: args,
                        } => {
                            if types.get(*ty).unwrap().symbol().is_none() {
                                return Err(Conflict::Types {
                                    expected: *prototype,
                                    actual: *ty,
                                });
                            }
                            (self.construct(*ty, vec![]), args.clone())
                        }
                        _ => return Err(Conflict::NotTuple(*prototype)),
                    };
                    if arguments.len() != other_args.len() {
                        return Err(Conflict::TupleArity {
                            expected: arguments.len(),
                            actual: other_args.len(),
                        });
                    }
                    pending.push((*head, other_head));
                    pending.extend(arguments.iter().copied().zip(other_args));
                    Shape::Apply {
                        prototype: *prototype,
                        head: *head,
                        arguments: arguments.clone(),
                    }
                }
                (Shape::Construct { prototype, .. }, Shape::Tuple(_))
                | (Shape::Tuple(_), Shape::Construct { prototype, .. }) => {
                    return Err(Conflict::NotTuple(*prototype));
                }
                (Shape::Known(ty), Shape::Tuple(elements))
                | (Shape::Tuple(elements), Shape::Known(ty)) => {
                    let Some(Type::Tuple(known)) = types.get(*ty) else {
                        return Err(Conflict::NotTuple(*ty));
                    };
                    if known.len() != elements.len() {
                        return Err(Conflict::TupleArity {
                            expected: known.len(),
                            actual: elements.len(),
                        });
                    }
                    for (&known, &element) in known.iter().zip(elements).rev() {
                        let known = self.known(known);
                        pending.push((known, element));
                    }
                    Shape::Known(*ty)
                }
            };
            if let Shape::Tuple(elements)
            | Shape::Construct {
                children: elements, ..
            } = &shape
            {
                if elements.iter().any(|&s| {
                    self.contains(s, r, &mut HashSet::new())
                        || self.contains(s, p, &mut HashSet::new())
                }) {
                    return Err(Conflict::Recursive);
                }
            }
            if let Shape::Apply {
                head, arguments, ..
            } = &shape
            {
                if std::iter::once(head).chain(arguments).any(|&child| {
                    self.contains(child, r, &mut HashSet::new())
                        || self.contains(child, p, &mut HashSet::new())
                }) {
                    return Err(Conflict::Recursive);
                }
            }
            if self.entries[r].rank < self.entries[p].rank {
                std::mem::swap(&mut r, &mut p);
            }
            if self.entries[r].rank == self.entries[p].rank {
                self.entries[r].rank += 1;
            }
            self.entries[p].parent = r;
            self.entries[r].shape = shape;
        }
        Ok(())
    }
    pub fn import(
        &mut self,
        other: &Self,
        slot: Slot,
        variables: &HashMap<crate::symbol::SymbolId, Slot>,
        types: &TypeTable,
        memo: &mut HashMap<Slot, Slot>,
    ) -> Slot {
        let root = other.root(slot);
        if let Some(&known) = memo.get(&root) {
            return known;
        }
        let imported = match other.entries[root].shape.clone() {
            Shape::Unknown => self.unknown(),
            Shape::Known(ty) => self.instantiate(ty, variables, types),
            Shape::Tuple(elements) => {
                let elements = elements
                    .into_iter()
                    .map(|s| self.import(other, s, variables, types, memo))
                    .collect();
                self.tuple(elements)
            }
            Shape::Construct {
                prototype,
                children,
            } => {
                let children = children
                    .into_iter()
                    .map(|s| self.import(other, s, variables, types, memo))
                    .collect();
                self.construct(prototype, children)
            }
            Shape::Apply {
                prototype,
                head,
                arguments,
            } => {
                let head = self.import(other, head, variables, types, memo);
                let arguments = arguments
                    .into_iter()
                    .map(|s| self.import(other, s, variables, types, memo))
                    .collect();
                self.add(Shape::Apply {
                    prototype,
                    head,
                    arguments,
                })
            }
        };
        memo.insert(root, imported);
        imported
    }
    pub fn depends(&self, slot: Slot, types: &TypeTable) -> bool {
        match &self.entries[self.root(slot)].shape {
            Shape::Unknown => false,
            Shape::Known(ty) => super::dependent(types, *ty),
            Shape::Tuple(elements) => elements.iter().any(|&s| self.depends(s, types)),
            Shape::Construct { children, .. } => children.iter().any(|&s| self.depends(s, types)),
            Shape::Apply {
                head, arguments, ..
            } => self.depends(*head, types) || arguments.iter().any(|&s| self.depends(s, types)),
        }
    }
    pub fn specialize(
        &mut self,
        env: &crate::types::Substitution,
        types: &mut TypeTable,
    ) -> Result<(), crate::types::SubstitutionError> {
        for entry in &mut self.entries {
            match &mut entry.shape {
                Shape::Known(ty)
                | Shape::Construct { prototype: ty, .. }
                | Shape::Apply { prototype: ty, .. } => {
                    *ty = env.apply_inner(types, *ty, &mut HashMap::new())?;
                }
                _ => {}
            }
        }
        self.known.clear();
        for slot in 0..self.entries.len() {
            if let Shape::Known(ty) = self.entries[slot].shape {
                self.known.entry(ty).or_insert(slot);
            }
        }
        Ok(())
    }
    pub fn nominal_parts(&mut self, slot: Slot, types: &TypeTable) -> Option<(TypeId, Vec<Slot>)> {
        match self.entries[self.root(slot)].shape.clone() {
            Shape::Known(ty) => {
                let value = types.get(ty)?;
                value.symbol()?;
                let args = children(value).into_iter().map(|t| self.known(t)).collect();
                Some((ty, args))
            }
            Shape::Construct {
                prototype,
                children,
            } if types.get(prototype)?.symbol().is_some() => Some((prototype, children)),
            _ => None,
        }
    }
    /// Replace invocation binders while preserving existing owner unknowns.
    pub fn freshen(
        &mut self,
        slot: Slot,
        variables: &HashMap<crate::symbol::SymbolId, Slot>,
        types: &TypeTable,
    ) -> Slot {
        match self.entries[self.root(slot)].shape.clone() {
            Shape::Unknown => slot,
            Shape::Known(ty) => self.instantiate(ty, variables, types),
            Shape::Tuple(elements) => {
                let elements = elements
                    .into_iter()
                    .map(|s| self.freshen(s, variables, types))
                    .collect();
                self.tuple(elements)
            }
            Shape::Construct {
                prototype,
                children,
            } => {
                let children = children
                    .into_iter()
                    .map(|s| self.freshen(s, variables, types))
                    .collect();
                self.construct(prototype, children)
            }
            Shape::Apply {
                prototype,
                head,
                arguments,
            } => {
                let head = self.freshen(head, variables, types);
                let arguments = arguments
                    .into_iter()
                    .map(|s| self.freshen(s, variables, types))
                    .collect();
                self.add(Shape::Apply {
                    prototype,
                    head,
                    arguments,
                })
            }
        }
    }
    pub fn partial_base(&mut self, slot: Slot, types: &TypeTable) -> Option<Slot> {
        match self.entries[self.root(slot)].shape.clone() {
            Shape::Known(ty) => {
                let Type::Partial { base, .. } = types.get(ty)? else {
                    return None;
                };
                Some(self.known(*base))
            }
            Shape::Construct {
                prototype,
                children,
            } if matches!(types.get(prototype), Some(Type::Partial { .. })) => {
                children.first().copied()
            }
            _ => None,
        }
    }
    pub fn callable_parts(
        &mut self,
        slot: Slot,
        types: &TypeTable,
    ) -> Option<(crate::types::CallableType, Vec<Slot>, Slot)> {
        match self.entries[self.root(slot)].shape.clone() {
            Shape::Known(ty) => {
                let Type::Callable(c) = types.get(ty)?.clone() else {
                    return None;
                };
                let ps = c.parameters.iter().map(|&t| self.known(t)).collect();
                let result = self.known(c.return_type);
                Some((c, ps, result))
            }
            Shape::Construct {
                prototype,
                mut children,
            } => {
                let Type::Callable(c) = types.get(prototype)?.clone() else {
                    return None;
                };
                let result = children.get(c.parameters.len()).copied()?;
                children.truncate(c.parameters.len());
                Some((c, children, result))
            }
            _ => None,
        }
    }
    pub fn future_result(&mut self, slot: Slot, types: &TypeTable) -> Option<Slot> {
        match self.entries[self.root(slot)].shape.clone() {
            Shape::Known(ty) => match types.get(ty)? {
                Type::Future(c) => Some(self.known(c.return_type)),
                _ => None,
            },
            Shape::Construct {
                prototype,
                children,
            } => match types.get(prototype)? {
                Type::Future(c) => children.get(c.parameters.len()).copied(),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn is_tuple(&self, slot: Slot, types: &TypeTable) -> bool {
        match &self.entries[self.root(slot)].shape {
            Shape::Tuple(_) => true,
            Shape::Known(ty) => matches!(types.get(*ty), Some(Type::Tuple(_))),
            _ => false,
        }
    }
    pub fn resolve(&self, slot: Slot, types: &mut TypeTable) -> Option<TypeId> {
        match &self.entries[self.root(slot)].shape {
            Shape::Unknown => None,
            Shape::Known(ty) => Some(*ty),
            Shape::Apply {
                head, arguments, ..
            } => {
                let head = self.resolve(*head, types)?;
                let args = arguments
                    .iter()
                    .map(|&s| self.resolve(s, types))
                    .collect::<Option<Vec<_>>>()?;
                let head = types.get(head)?.clone();
                types.intern(rebuild(head, args)).ok()
            }
            Shape::Construct {
                prototype,
                children,
            } => {
                let values = children
                    .iter()
                    .map(|&s| self.resolve(s, types))
                    .collect::<Option<Vec<_>>>()?;
                let ty = rebuild(types.get(*prototype).unwrap().clone(), values);
                types.intern(ty).ok()
            }
            Shape::Tuple(elements) => {
                let types_ = elements
                    .iter()
                    .map(|&s| self.resolve(s, types))
                    .collect::<Option<Vec<_>>>()?;
                Some(
                    types
                        .intern(Type::Tuple(types_))
                        .expect("collected tuples have valid child types and arity"),
                )
            }
        }
    }
}

fn children(ty: &Type) -> Vec<TypeId> {
    match ty {
        Type::Struct { arguments, .. }
        | Type::Enum { arguments, .. }
        | Type::Parameter { arguments, .. }
        | Type::Tuple(arguments) => arguments.clone(),
        Type::Partial { base, .. } => vec![*base],
        Type::Address(element) | Type::Sequence(element) => vec![*element],
        Type::Callable(c) | Type::Future(c) => c
            .parameters
            .iter()
            .copied()
            .chain([c.return_type])
            .chain(c.arguments.iter().map(|&(_, ty)| ty))
            .collect(),
        _ => vec![],
    }
}
fn same_head(a: &Type, b: &Type) -> bool {
    match (a, b) {
        (Type::Address(_), Type::Address(_)) | (Type::Sequence(_), Type::Sequence(_)) => true,
        (Type::Struct { symbol: a, .. }, Type::Struct { symbol: b, .. })
        | (Type::Enum { symbol: a, .. }, Type::Enum { symbol: b, .. })
        | (Type::Parameter { symbol: a, .. }, Type::Parameter { symbol: b, .. }) => a == b,
        (Type::Partial { fields: a, .. }, Type::Partial { fields: b, .. }) => a == b,
        (Type::Callable(a), Type::Callable(b)) | (Type::Future(a), Type::Future(b)) => {
            a.declaration == b.declaration
                && a.contracts == b.contracts
                && a.return_contract == b.return_contract
                && a.generic_parameters == b.generic_parameters
                && a.arguments
                    .iter()
                    .map(|(s, _)| s)
                    .eq(b.arguments.iter().map(|(s, _)| s))
                && a.is_async == b.is_async
                && a.partial_parameters
                    .iter()
                    .map(|(i, p)| (i, p.node_id, p.fields))
                    .eq(b
                        .partial_parameters
                        .iter()
                        .map(|(i, p)| (i, p.node_id, p.fields)))
        }
        _ => false,
    }
}
fn rebuild(ty: Type, mut children: Vec<TypeId>) -> Type {
    let future = matches!(ty, Type::Future(_));
    match ty {
        Type::Address(_) => Type::Address(children[0]),
        Type::Sequence(_) => Type::Sequence(children[0]),
        Type::Struct { symbol, .. } => Type::Struct {
            symbol,
            arguments: children,
        },
        Type::Enum { symbol, .. } => Type::Enum {
            symbol,
            arguments: children,
        },
        Type::Parameter { symbol, .. } => Type::Parameter {
            symbol,
            arguments: children,
        },
        Type::Partial { fields, .. } => Type::Partial {
            base: children[0],
            fields,
        },
        Type::Callable(mut c) | Type::Future(mut c) => {
            for ((_, ty), child) in c
                .arguments
                .iter_mut()
                .zip(children.drain(c.parameters.len() + 1..))
            {
                *ty = child;
            }
            c.return_type = children.pop().unwrap();
            c.parameters = children;
            for (index, partial) in &mut c.partial_parameters {
                partial.base = c.parameters[*index];
            }
            if future {
                Type::Future(c)
            } else {
                Type::Callable(c)
            }
        }
        _ => unreachable!(),
    }
}
