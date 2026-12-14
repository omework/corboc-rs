//! Temporary equality constraints. Unknowns never enter the semantic type table.
use crate::types::{Type, TypeId, TypeTable};
use std::collections::{HashMap, HashSet};

pub(crate) type Slot = usize;
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shape {
    Unknown,
    Known(TypeId),
    Tuple(Vec<Slot>),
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
            Shape::Tuple(elements) => elements.iter().any(|&s| self.contains(s, target, seen)),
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
            if let Shape::Tuple(elements) = &shape {
                if elements.iter().any(|&s| {
                    self.contains(s, r, &mut HashSet::new())
                        || self.contains(s, p, &mut HashSet::new())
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
