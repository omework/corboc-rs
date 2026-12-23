//! Factored geometry operands. Each component and hole keeps its own condition;
//! selecting a struct's fields never constructs combinations of field masks.
use super::*;
use crate::timing::addresses::{AddressProfile, Phase};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardedCoverageHole {
    pub hole: CoverageHole,
    pub condition: ResourceCondition,
    /// A selected child is a hole only outside its saved availability guard.
    pub available: Vec<GuardId>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct GuardedCoverageOperand {
    pub slot: SlotId,
    pub root: SavedResourceValue<CoverageRoot>,
    /// Selected physical storage of this exact root. A root can be masked,
    /// so this mapping alone grants no permission to use those bytes.
    pub root_storage: Vec<SavedResourceValue<AddressId>>,
    pub pieces: Vec<SavedResourceValue<CoveragePiece>>,
    pub holes: Vec<GuardedCoverageHole>,
}
impl GuardedBodyProof {
    pub fn coverage_at(
        &self,
        point: StoragePointId,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
    ) -> Result<Vec<GuardedCoverageOperand>, GuardedResourceError> {
        self.resources.coverage_at(point, ids, types)
    }
}
impl BindingState<'_> {
    pub fn coverage_at(
        &self,
        point: StoragePointId,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
    ) -> Result<Vec<GuardedCoverageOperand>, GuardedResourceError> {
        let children = self.component_index();
        let mut result = vec![];
        for slot in self
            .slots
            .position_slots(self.points[point.ordinal()].namespace, point)
        {
            result.extend(self.coverage_for_slot(
                slot,
                point,
                ids,
                types,
                &children,
                &AddressProfile::default(),
            )?);
        }
        Ok(result)
    }

    /// Candidate edges only. Presence, activity and holes remain guarded
    /// queries at the current point. Keep the column's component order.
    pub(crate) fn component_index(
        &self,
    ) -> std::collections::BTreeMap<OwnershipPosition, Vec<Component>> {
        let mut index = std::collections::BTreeMap::new();
        for (parent, child) in self.children.keys() {
            index
                .entry(parent.clone())
                .or_insert_with(Vec::new)
                .push(*child);
        }
        index
    }

    pub(crate) fn coverage_for_slot(
        &self,
        slot: SlotId,
        point: StoragePointId,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
        children: &std::collections::BTreeMap<OwnershipPosition, Vec<Component>>,
        timings: &AddressProfile,
    ) -> Result<Vec<GuardedCoverageOperand>, GuardedResourceError> {
        let r = self;
        let saved = &r.points[point.ordinal()];
        let when = saved.source.when;
        let mut result = vec![];
        let roots = timings.measure(Phase::Roots, || {
            r.place_at(saved.namespace, &Place::whole(slot), point, when)
        })?;
        let components = timings.measure(Phase::Descendants, || {
            r.descendants_from(&roots, point, when, Some(timings))
        })?;
        for root in roots {
            let SavedSlotValue::Owned(position) = root.value else {
                continue;
            };
            let Some(&ty) = r.types.get(&position) else {
                continue;
            };
            let mut value = GuardedCoverageOperand {
                slot,
                root: SavedResourceValue {
                    condition: root.condition,
                    value: CoverageRoot {
                        position: position.clone(),
                        ty,
                    },
                },
                root_storage: vec![],
                pieces: vec![],
                holes: vec![],
            };
            for component in &components {
                let (path, child, address) = &component.value;
                if child.owner != position.owner || child.address != position.address {
                    continue;
                }
                let address = *address;
                // Each registered position is its own zero-depth descendant.
                // Keep its guarded binding even when inactive or uninitialized.
                if path.is_empty() && *child == position {
                    value.root_storage.push(SavedResourceValue {
                        condition: component.condition.clone(),
                        value: address,
                    });
                }
                let Some(&ty) = r.types.get(child) else {
                    continue;
                };
                let sequence = matches!(
                    types.get(ty),
                    Some(
                        crate::types::Type::Sequence(_)
                            | crate::types::Type::Builtin(crate::ast::BuiltinTypeKind::Str)
                    )
                );
                for (active, ()) in
                    timings.measure(Phase::Active, || r.active.at(&r.guards, child, point, when))?
                {
                    let Some(condition) = component.condition.and(&r.guards, active)? else {
                        continue;
                    };
                    for (ready, ()) in timings.measure(Phase::Initialized, || {
                        r.initialized.at(&r.guards, child, point, when)
                    })? {
                        let Some(condition) = condition.and(&r.guards, ready)? else {
                            continue;
                        };
                        let _pieces = timings.start(Phase::Pieces);
                        let mut add = |kind, condition| {
                            value.pieces.push(SavedResourceValue {
                                condition,
                                value: CoveragePiece {
                                    path: path.clone(),
                                    storage: address,
                                    ty,
                                    kind,
                                },
                            })
                        };
                        if sequence {
                            for (under, bounds) in timings.measure(Phase::SequenceBounds, || {
                                r.bounds.at(&r.guards, child, point, when)
                            })? {
                                let Some(condition) = condition.and(&r.guards, under)? else {
                                    continue;
                                };
                                if let Some(bounds) = bounds.bounds.known() {
                                    add(
                                        CoveragePieceKind::Sequence(CoverageLength::Bytes(
                                            bounds.len(),
                                        )),
                                        condition,
                                    );
                                } else {
                                    let lengths = r.lengths.at(&r.guards, child, point, when)?;
                                    if lengths.is_empty() {
                                        add(
                                            CoveragePieceKind::Sequence(
                                                CoverageLength::Initialized,
                                            ),
                                            condition.clone(),
                                        );
                                    }
                                    for (known, length) in lengths {
                                        if let Some(condition) = condition.and(&r.guards, known)? {
                                            add(
                                                CoveragePieceKind::Sequence(
                                                    length
                                                        .map(CoverageLength::Items)
                                                        .unwrap_or(CoverageLength::Initialized),
                                                ),
                                                condition,
                                            );
                                        }
                                    }
                                }
                            }
                        } else if matches!(types.get(ty), Some(crate::types::Type::Enum { .. })) {
                            add(CoveragePieceKind::Tag, condition);
                        } else if !children.contains_key(child) {
                            add(CoveragePieceKind::Leaf, condition);
                        }
                    }
                }
                if sequence {
                    let _holes = timings.start(Phase::Holes);
                    for selection in children.get(child).into_iter().flatten() {
                        let parent = child;
                        let coordinates = match *selection {
                            Component::Interval(range, _) => {
                                Some(SelectionRegion::Bytes(Some(range)))
                            }
                            Component::Index(index) => Some(SelectionRegion::Element(Some(index))),
                            Component::Selected(id) | Component::Element(id) => {
                                ids.selection_region(id)
                            }
                            _ => continue,
                        };
                        let mut selected = parent.clone();
                        selected.path.push(*selection);
                        let available = timings
                            .measure(Phase::HoleAvailability, || {
                                r.available.at(&r.guards, &selected, point, when)
                            })?
                            .into_iter()
                            .map(|(g, _)| g)
                            .collect::<Vec<_>>();
                        for (present, ()) in timings.measure(Phase::HoleMembership, || {
                            r.children
                                .at(&r.guards, &(parent.clone(), *selection), point, when)
                        })? {
                            if let Some(condition) = component.condition.and(&r.guards, present)? {
                                if !r.guards.all_imply_any(condition.terms(), &available)? {
                                    value.holes.push(GuardedCoverageHole {
                                        condition,
                                        available: available.clone(),
                                        hole: CoverageHole {
                                            path: path.clone(),
                                            descriptor: address,
                                            coordinates,
                                        },
                                    });
                                }
                            }
                        }
                    }
                }
            }
            result.push(value);
        }
        Ok(result)
    }
}
