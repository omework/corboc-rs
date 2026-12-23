//! Factored access-geometry evidence. Root bindings, regions and holes have
//! independent memberships; a struct's independent field masks never require
//! constructing every complete coverage combination.
use super::*;
use crate::{
    symbol::SymbolId,
    types::{Type, TypeTable},
};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CoverageRoot {
    pub position: OwnershipPosition,
    pub ty: TypeId,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CoverageLength {
    Bytes(u64),
    Items(u64),
    Initialized,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CoveragePieceKind {
    Leaf,
    Tag,
    Sequence(CoverageLength),
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CoveragePiece {
    pub path: Vec<Component>,
    pub storage: AddressId,
    pub ty: TypeId,
    pub kind: CoveragePieceKind,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CoverageHole {
    pub path: Vec<Component>,
    pub descriptor: AddressId,
    pub coordinates: Option<SelectionRegion>,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NameAddressResource {
    pub symbol: SymbolId,
    pub address: Option<AddressId>,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Member<T> {
    value: T,
    points: PointMembership,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Column<T: Eq + std::hash::Hash> {
    entries: Vec<Member<T>>,
    index: HashMap<T, usize>,
}
impl<T: Eq + std::hash::Hash> Default for Column<T> {
    fn default() -> Self {
        Self {
            entries: vec![],
            index: HashMap::new(),
        }
    }
}
impl<T: Clone + Eq + std::hash::Hash> Column<T> {
    fn record(&mut self, value: T, point: StoragePointId) {
        let index = *self.index.entry(value.clone()).or_insert_with(|| {
            let i = self.entries.len();
            self.entries.push(Member {
                value,
                points: PointMembership::default(),
            });
            i
        });
        self.entries[index].points.add(point.ordinal());
    }
    fn at(&self, point: StoragePointId) -> impl Iterator<Item = &T> {
        self.entries
            .iter()
            .filter(move |entry| entry.points.contains(point.ordinal()))
            .map(|entry| &entry.value)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg(test)]
pub struct CoverageEvidence {
    domain: Option<usize>,
    roots: BTreeMap<SlotId, Column<CoverageRoot>>,
    pieces: BTreeMap<SlotId, Column<CoveragePiece>>,
    holes: BTreeMap<SlotId, Column<CoverageHole>>,
    names: BTreeMap<SlotId, Column<NameAddressResource>>,
    pub error: Option<String>,
}
#[cfg(test)]
impl CoverageEvidence {
    pub fn slots(&self) -> impl Iterator<Item = SlotId> + '_ {
        self.roots.keys().copied()
    }
    pub fn root(&self, point: StoragePointId, slot: SlotId) -> Option<&CoverageRoot> {
        if self.domain != Some(point.domain()) {
            return None;
        }
        self.roots.get(&slot)?.at(point).next()
    }
    pub fn pieces(
        &self,
        point: StoragePointId,
        slot: SlotId,
    ) -> impl Iterator<Item = &CoveragePiece> {
        self.pieces
            .get(&slot)
            .filter(|_| self.domain == Some(point.domain()))
            .into_iter()
            .flat_map(move |column| column.at(point))
    }
    pub fn holes(
        &self,
        point: StoragePointId,
        slot: SlotId,
    ) -> impl Iterator<Item = &CoverageHole> {
        self.holes
            .get(&slot)
            .filter(|_| self.domain == Some(point.domain()))
            .into_iter()
            .flat_map(move |column| column.at(point))
    }
    pub fn name(&self, point: StoragePointId, symbol: SymbolId) -> Option<&NameAddressResource> {
        if self.domain != Some(point.domain()) {
            return None;
        }
        self.names
            .values()
            .rev()
            .flat_map(|column| column.at(point))
            .find(|name| name.symbol == symbol)
    }
    #[cfg(test)]
    pub(super) fn observe(
        &mut self,
        state: &CurrentOwnership,
        point: StoragePointId,
        ids: &OwnershipIdentities,
        types: &TypeTable,
    ) {
        if self.domain.is_none() {
            self.domain = Some(point.domain());
        }
        assert_eq!(self.domain, Some(point.domain()));
        for (&slot, &label) in &state.bindings {
            let view = state.path.lookup(label);
            let owner = view
                .and_then(|v| v.owners)
                .and_then(|v| v.stack.active())
                .filter(|o| o.label() == label);
            if let Some(LabelOrigin::Binding(symbol)) = ids.label_origin(label) {
                self.names.entry(slot).or_default().record(
                    NameAddressResource {
                        symbol,
                        address: view.map(|v| v.address),
                        available: owner
                            .is_some_and(|o| o.tree().availability() != Availability::Transferred),
                    },
                    point,
                );
            }
            let Some(owner) = owner else { continue };
            let Some(ty) = ids.address(owner.tree().address()).map(|a| a.ty) else {
                self.error = Some("missing coverage type".into());
                continue;
            };
            self.roots.entry(slot).or_default().record(
                CoverageRoot {
                    position: owner.position(),
                    ty,
                },
                point,
            );
            self.walk(owner.tree(), slot, &mut vec![], point, ids, types);
        }
    }
    fn walk(
        &mut self,
        tree: &OwnershipTree,
        slot: SlotId,
        path: &mut Vec<Component>,
        point: StoragePointId,
        ids: &OwnershipIdentities,
        types: &TypeTable,
    ) {
        if tree.initialization() == Initialization::Ended
            || tree.availability() == Availability::Transferred
        {
            return;
        }
        let Some(ty) = ids.address(tree.address()).map(|a| a.ty) else {
            self.error = Some("missing component coverage type".into());
            return;
        };
        let sequence = matches!(
            types.get(ty),
            Some(Type::Sequence(_) | Type::Builtin(crate::ast::BuiltinTypeKind::Str))
        );
        if sequence {
            if tree.initialization() != Initialization::Initialized {
                return;
            }
            let length = tree
                .bounds()
                .bounds
                .known()
                .map(|r| CoverageLength::Bytes(r.len()))
                .or_else(|| tree.initialized_elements().map(CoverageLength::Items))
                .unwrap_or(CoverageLength::Initialized);
            self.pieces.entry(slot).or_default().record(
                CoveragePiece {
                    path: path.clone(),
                    storage: tree.address(),
                    ty,
                    kind: CoveragePieceKind::Sequence(length),
                },
                point,
            );
            let mut unknown = false;
            for (&component, child) in tree.children() {
                if child.availability() == Availability::Available {
                    continue;
                }
                let coordinates = match component {
                    Component::Interval(range, _) => Some(SelectionRegion::Bytes(Some(range))),
                    Component::Index(index) => Some(SelectionRegion::Element(Some(index))),
                    Component::Selected(selection) | Component::Element(selection) => {
                        ids.selection_region(selection)
                    }
                    _ => continue,
                };
                unknown |= matches!(
                    coordinates,
                    None | Some(SelectionRegion::Element(None) | SelectionRegion::Bytes(None))
                );
                self.holes.entry(slot).or_default().record(
                    CoverageHole {
                        path: path.clone(),
                        descriptor: tree.address(),
                        coordinates,
                    },
                    point,
                );
            }
            if unknown {
                return;
            }
            if let Some(contents) = tree.sequence_contents() {
                for stored in contents.inserted() {
                    if let Some(child) = tree.children().get(&stored.component) {
                        path.push(stored.component);
                        self.walk(child, slot, path, point, ids, types);
                        path.pop();
                    }
                }
            }
            return;
        }
        let enumeration = matches!(types.get(ty), Some(Type::Enum { .. }));
        if enumeration && tree.initialization() == Initialization::Initialized {
            self.pieces.entry(slot).or_default().record(
                CoveragePiece {
                    path: path.clone(),
                    storage: tree.address(),
                    ty,
                    kind: CoveragePieceKind::Tag,
                },
                point,
            );
        }
        if !tree.children().is_empty() {
            for (&component, child) in tree.children() {
                if let Component::Alternative(tag, _) = component {
                    if tree.alternatives().is_some_and(|tags| !tags.contains(&tag)) {
                        continue;
                    }
                }
                path.push(component);
                self.walk(child, slot, path, point, ids, types);
                path.pop();
            }
        } else if tree.initialization() == Initialization::Initialized && !enumeration {
            self.pieces.entry(slot).or_default().record(
                CoveragePiece {
                    path: path.clone(),
                    storage: tree.address(),
                    ty,
                    kind: CoveragePieceKind::Leaf,
                },
                point,
            );
        }
    }
}
#[cfg(test)]
impl FlowResult {
    pub(super) fn resolve_coverage(&mut self, _ids: &OwnershipIdentities, _types: &TypeTable) {
        self.coverage = self.stream.0.borrow().coverage.clone();
    }
}
