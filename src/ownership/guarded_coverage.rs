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
#[derive(Debug)]
pub struct GuardedCoverageOperand {
    pub slot: SlotId,
    pub root: SavedResourceValue<CoverageRoot>,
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
        self.measured_coverage_at(point, ids, types, &AddressProfile::default())
    }
    pub(crate) fn measured_coverage_at(
        &self,
        point: StoragePointId,
        ids: &OwnershipIdentities,
        types: &crate::types::TypeTable,
        timings: &AddressProfile,
    ) -> Result<Vec<GuardedCoverageOperand>, GuardedResourceError> {
        let r = self;
        let saved = &r.points[point.ordinal()];
        let namespace = saved.namespace;
        let when = saved.source.when;
        let mut result = vec![];
        let mut slots = r.slots.position_slots(namespace, point);
        while let Some(slot) = timings.measure(Phase::SlotScan, || slots.next()) {
            for root in timings.measure(Phase::Roots, || {
                r.place_at(namespace, &Place::whole(slot), point, when)
            })? {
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
                    pieces: vec![],
                    holes: vec![],
                };
                for component in timings.measure(Phase::Descendants, || {
                    r.measured_descendants_at(
                        namespace,
                        &Place::whole(slot),
                        point,
                        when,
                        Some(timings),
                    )
                })? {
                    let (path, child, address) = component.value;
                    if child.owner != position.owner || child.address != position.address {
                        continue;
                    }
                    let Some(&ty) = r.types.get(&child) else {
                        continue;
                    };
                    let sequence = matches!(
                        types.get(ty),
                        Some(
                            crate::types::Type::Sequence(_)
                                | crate::types::Type::Builtin(crate::ast::BuiltinTypeKind::Str)
                        )
                    );
                    for (active, ()) in timings.measure(Phase::Active, || {
                        r.active.at(&r.guards, &child, point, when)
                    })? {
                        let Some(condition) = component.condition.and(&r.guards, active)? else {
                            continue;
                        };
                        for (ready, ()) in timings.measure(Phase::Initialized, || {
                            r.initialized.at(&r.guards, &child, point, when)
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
                                for (under, bounds) in timings
                                    .measure(Phase::SequenceBounds, || {
                                        r.bounds.at(&r.guards, &child, point, when)
                                    })?
                                {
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
                                        let lengths =
                                            r.lengths.at(&r.guards, &child, point, when)?;
                                        if lengths.is_empty() {
                                            add(
                                                CoveragePieceKind::Sequence(
                                                    CoverageLength::Initialized,
                                                ),
                                                condition.clone(),
                                            );
                                        }
                                        for (known, length) in lengths {
                                            if let Some(condition) =
                                                condition.and(&r.guards, known)?
                                            {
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
                            } else if matches!(types.get(ty), Some(crate::types::Type::Enum { .. }))
                            {
                                add(CoveragePieceKind::Tag, condition);
                            } else if !r.children.keys().any(|(parent, _)| parent == &child) {
                                add(CoveragePieceKind::Leaf, condition);
                            }
                        }
                    }
                    if sequence {
                        let _holes = timings.start(Phase::Holes);
                        for (parent, selection) in r.children.keys().filter(|(p, _)| p == &child) {
                            let coordinates = match *selection {
                                Component::Interval(range, _) => {
                                    Some(SelectionRegion::Bytes(Some(range)))
                                }
                                Component::Index(index) => {
                                    Some(SelectionRegion::Element(Some(index)))
                                }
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
                                if let Some(condition) =
                                    component.condition.and(&r.guards, present)?
                                {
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
        }
        Ok(result)
    }
}
