//! Adapters from shared local queries to the existing saved-resource fields.
use super::*;
impl LocalContext<'_> {
    fn field<'c>(
        &'c self,
        p: &OwnershipPosition,
        field: &StructuralField,
        point: StoragePointId,
    ) -> Option<&'c ConditionalFact<StructuralValue>> {
        self.raw.fields.at(&(p.clone(), field.clone()), point)
    }
    fn facts<'c>(
        &'c self,
        p: &OwnershipPosition,
        point: StoragePointId,
    ) -> Option<&'c EvolvingPositionFacts> {
        self.raw.positions.at(p, point).and_then(Option::as_ref)
    }
    fn fields<'c>(
        &'c self,
        p: &OwnershipPosition,
        field: StructuralField,
        point: StoragePointId,
    ) -> Result<Vec<(GuardId, &'c StructuralValue)>, GuardedResourceError> {
        self.query(point, self.guards.truth(), |q| {
            let present = q.present(p)?;
            if q.guards.is_false(present)? {
                return Ok(vec![]);
            }
            if self
                .raw
                .field_births
                .get(&(p.clone(), field.clone()))
                .is_none_or(|born| *born > point.ordinal())
            {
                return Ok(vec![]);
            }
            let Some(fact) = self
                .field(p, &field, point)
                .or_else(|| self.raw.absent.get(&field))
            else {
                return Ok(vec![]);
            };
            Ok(fact.guarded_values(q.guards, present)?)
        })
    }
}
pub(super) fn storage<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c AddressId)>, GuardedResourceError> {
    let mut values = vec![];
    for (g, v) in ctx.fields(p, StructuralField::Storage, point)? {
        match v {
            StructuralValue::Storage(Some(a)) => values.push((g, a)),
            _ => return Err(GuardedResourceError::ConflictingValues),
        }
    }
    Ok(values)
}

pub(super) fn memberships<'c>(
    ctx: &'c LocalContext<'_>, key: &(OwnershipPosition, StackRegion), point: StoragePointId,
) -> Result<Vec<(GuardId, &'c OwnershipPosition)>, GuardedResourceError> {
    Ok(ctx.fields(&key.0, StructuralField::Resource(key.1.clone()), point)?.into_iter()
        .filter_map(|(when, value)| match value { StructuralValue::Resource(Some(member)) => Some((when, member)), _ => None }).collect())
}
pub(super) fn bounds<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c PositionBounds)>, GuardedResourceError> {
    ctx.query(point, ctx.guards.truth(), |q| {
        let present = q.present(p)?;
        if q.guards.is_false(present)? {
            return Ok(vec![]);
        }
        let Some(facts) = ctx.facts(p, point) else {
            return Ok(vec![]);
        };
        Ok(facts.bounds.guarded_values(q.guards, present)?)
    })
}
pub(super) fn predecessor<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c SavedPredecessor)>, GuardedResourceError> {
    ctx.query(point, ctx.guards.truth(), |q| {
        let present = q.present(p)?;
        if q.guards.is_false(present)? {
            return Ok(vec![]);
        }
        let mut values = vec![];
        let regions = q.structural(p, StructuralField::Region);
        for (under, value) in regions.guarded_values(q.guards, present)? {
            if let StructuralValue::Region(Some(r)) = value {
                if let Some(root) = q.stack(r) {
                    let predecessors = q.stacks.member_predecessor(q.guards, root, p, under)?;
                    for (g, target) in predecessors.guarded_values(q.guards, under)? {
                        let target = match target {
                            ConditionalTop::Empty => SavedPredecessor::Definitive,
                            ConditionalTop::Owner(p) => SavedPredecessor::Owner(p.clone()),
                            ConditionalTop::Input(i) => SavedPredecessor::Input(i.clone()),
                        };
                        values.push((
                            g,
                            ctx.predecessors
                                .get(&target)
                                .ok_or(EvolvingError::ForeignScope)?,
                        ));
                    }
                }
            }
        }
        Ok(values)
    })
}
macro_rules! flag_reader {
    ($name:ident,$action:expr) => {
        pub(super) fn $name<'c>(
            ctx: &'c LocalContext<'_>,
            p: &OwnershipPosition,
            point: StoragePointId,
        ) -> Result<Vec<(GuardId, &'c ())>, GuardedResourceError> {
            ctx.query(point, ctx.guards.truth(), |q| {
                let present = q.present(p)?;
                if q.guards.is_false(present)? {
                    return Ok(vec![]);
                }
                let flag = q.cached(stringify!($name), p, |q| ($action)(q, p))?;
                let flag = q.guards.and(present, flag)?;
                Ok(if q.guards.is_false(flag)? {
                    vec![]
                } else {
                    vec![(flag, &())]
                })
            })
        }
    };
}
flag_reader!(active, |q: &mut LocalQuery<'_, '_>,
                      p: &OwnershipPosition| q
    .position_active_when(p));
flag_reader!(available, |q: &mut LocalQuery<'_, '_>,
                         p: &OwnershipPosition| q
    .position_available_when(p, q.ctx.ids.as_ref()));
flag_reader!(read, |q: &mut LocalQuery<'_, '_>, p: &OwnershipPosition| q
    .position_read_when(p, q.ctx.ids.as_ref(), &q.ctx.reads));
flag_reader!(initialized, |q: &mut LocalQuery<'_, '_>,
                           p: &OwnershipPosition|
 -> Result<_, EvolvingError> {
    match q.position(p).cloned() {
        Some(f) => Ok(f
            .initialization
            .predicate(q.guards, |i| *i == Initialization::Initialized)?),
        None => Ok(q.guards.falsehood()),
    }
});
flag_reader!(initializing, |q: &mut LocalQuery<'_, '_>,
                            p: &OwnershipPosition|
 -> Result<_, EvolvingError> {
    Ok(q.position(p)
        .map_or(q.guards.falsehood(), |f| f.initializing))
});
pub(super) fn scopes<'c>(
    ctx: &'c LocalContext<'_>,
    id: &ActivationId,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c SavedScope)>, GuardedResourceError> {
    let Some(f) = ctx.raw.scopes.at(id, point) else {
        return Ok(vec![]);
    };
    ctx.query(point, ctx.guards.truth(), |q| {
        let g = q.activation_live_when(*id)?;
        Ok(if q.guards.is_false(g)? {
            vec![]
        } else {
            vec![(g, &f.saved)]
        })
    })
}
pub(super) fn declarations<'c>(
    ctx: &'c LocalContext<'_>,
    key: &(ActivationId, SlotId),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c SavedSlotPhase)>, GuardedResourceError> {
    slot_values(ctx, key, point, true)
        .map(|v| v.into_iter().map(|(g, _, phase)| (g, phase)).collect())
}
pub(super) fn slots<'c>(
    ctx: &'c LocalContext<'_>,
    key: &(ActivationId, SlotId),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c SavedSlotValue)>, GuardedResourceError> {
    slot_values(ctx, key, point, false).map(|v| {
        v.into_iter()
            .filter_map(|(g, v, _)| v.map(|v| (g, v)))
            .collect()
    })
}
pub(super) fn slot_values<'c>(
    ctx: &'c LocalContext<'_>,
    &(namespace, slot): &(ActivationId, SlotId),
    point: StoragePointId,
    phases: bool,
) -> Result<Vec<(GuardId, Option<&'c SavedSlotValue>, &'static SavedSlotPhase)>, GuardedResourceError>
{
    let chain = ctx.raw.namespace_chain(namespace, point);
    let Some(values) = ctx
        .raw
        .slots
        .at(&(namespace, slot), point)
        .and_then(Option::as_ref)
    else {
        return Ok(vec![]);
    };
    ctx.query(point, ctx.guards.truth(), |q| {
        let mut permitted = q.activation_live_when(values.declaration)?;
        for f in chain {
            if let Some(&g) = ctx.raw.exports.at(&(*f, slot), point) {
                permitted = q.guards.or(permitted, g)?;
            }
        }
        let scope = q.activation_live_when(namespace)?;
        permitted = q.guards.and(permitted, scope)?;
        let mut result = vec![];
        for (under, v) in values.raw.guarded_values(q.guards, permitted)? {
            match v {
                SlotValue::Constant(_) => {
                    for (g, v) in values.constants.guarded_values(q.guards, under)? {
                        if let Some(v) = v {
                            result.push((g, (Some(v), &SavedSlotPhase::Constant)));
                        }
                    }
                }
                SlotValue::Owned(label) => {
                    if let Some(binding) =
                        ctx.raw.bindings.at(label, point).and_then(Option::as_ref)
                    {
                        if phases {
                            for (g, b) in binding.raw.guarded_values(q.guards, under)? {
                                let phase = match b {
                                    EncounteredBinding::Position { .. } => {
                                        &SavedSlotPhase::Position
                                    }
                                    EncounteredBinding::Ended => &SavedSlotPhase::Ended,
                                    EncounteredBinding::Consumed => &SavedSlotPhase::Consumed,
                                    EncounteredBinding::Absent => &SavedSlotPhase::Absent,
                                };
                                result.push((g, (None, phase)));
                            }
                        } else {
                            for (g, v) in binding.value.guarded_values(q.guards, under)? {
                                if let Some(v @ SavedSlotValue::Owned(p)) = v {
                                    let present = q.position_present_when(p)?;
                                    let g = q.guards.and(g, present)?;
                                    if !q.guards.is_false(g)? {
                                        result.push((g, (Some(v), &SavedSlotPhase::Position)));
                                    }
                                }
                            }
                        }
                    } else if phases {
                        result.push((under, (None, &SavedSlotPhase::Absent)));
                    }
                }
                SlotValue::Vacant => {}
            }
        }
        Ok(result)
    })
    .map(|values| values.into_iter().map(|(g, (v, p))| (g, v, p)).collect())
}
// Explicit functions keep references tied to saved resource values, never to a
// temporary query cache or a cloned current-state map.
pub(super) fn regions<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c StackRegion)>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::Region, point)?
        .into_iter()
        .filter_map(|(g, v)| {
            if let StructuralValue::Region(Some(r)) = v {
                Some((g, r))
            } else {
                None
            }
        })
        .collect())
}
pub(super) fn opaque<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c ())>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::Opaque, point)?
        .into_iter()
        .filter_map(|(g, v)| (*v == StructuralValue::Flag(true)).then_some((g, &())))
        .collect())
}
pub(super) fn children<'c>(
    ctx: &'c LocalContext<'_>,
    (p, c): &(OwnershipPosition, Component),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c ())>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::Child(*c), point)?
        .into_iter()
        .filter_map(|(g, v)| (*v == StructuralValue::Flag(true)).then_some((g, &())))
        .collect())
}
pub(super) fn alternatives<'c>(
    ctx: &'c LocalContext<'_>,
    (p, t): &(OwnershipPosition, crate::symbol::SymbolId),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c ())>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::Alternative(*t), point)?
        .into_iter()
        .filter_map(|(g, v)| (*v == StructuralValue::Flag(true)).then_some((g, &())))
        .collect())
}
pub(super) fn constants<'c>(
    ctx: &'c LocalContext<'_>,
    (p, c): &(OwnershipPosition, Component),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c ConstantValue)>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::StoredConstant(*c), point)?
        .into_iter()
        .filter_map(|(g, v)| {
            if let StructuralValue::Constant(Some(v)) = v {
                Some((g, v))
            } else {
                None
            }
        })
        .collect())
}
pub(super) fn lengths<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c Option<u64>)>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::InitializedElements, point)?
        .into_iter()
        .filter_map(|(g, v)| {
            if let StructuralValue::Count(v) = v {
                Some((g, v))
            } else {
                None
            }
        })
        .collect())
}
pub(super) fn incoming<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c Option<u64>)>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::IncomingElements, point)?
        .into_iter()
        .filter_map(|(g, v)| {
            if let StructuralValue::Count(v) = v {
                Some((g, v))
            } else {
                None
            }
        })
        .collect())
}
pub(super) fn contents<'c>(
    ctx: &'c LocalContext<'_>,
    p: &OwnershipPosition,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c bool)>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::SequenceContents, point)?
        .into_iter()
        .filter_map(|(g, v)| {
            if let StructuralValue::Flag(v) = v {
                Some((g, v))
            } else {
                None
            }
        })
        .collect())
}
pub(super) fn insertions<'c>(
    ctx: &'c LocalContext<'_>,
    (p, s): &(OwnershipPosition, SelectionId),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c Component)>, GuardedResourceError> {
    Ok(ctx
        .fields(p, StructuralField::Insertion(*s), point)?
        .into_iter()
        .filter_map(|(g, v)| {
            if let StructuralValue::Insertion(Some(v)) = v {
                Some((g, v))
            } else {
                None
            }
        })
        .collect())
}
pub(super) fn booleans<'c>(
    ctx: &'c LocalContext<'_>,
    a: &AddressId,
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c GuardId)>, GuardedResourceError> {
    let Some(fact) = ctx.raw.booleans.at(a, point) else {
        return Ok(vec![]);
    };
    Ok(ctx
        .guards
        .query_fact(fact, ctx.guards.truth())?
        .into_iter()
        .filter_map(|(g, v)| v.as_ref().map(|v| (g, v)))
        .collect())
}
pub(super) fn tags<'c>(
    ctx: &'c LocalContext<'_>,
    key: &(AddressId, crate::symbol::SymbolId),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c ())>, GuardedResourceError> {
    Ok(ctx
        .raw
        .tags
        .at(key, point)
        .filter(|g| !ctx.guards.is_false(**g).unwrap())
        .map(|g| vec![(*g, &())])
        .unwrap_or_default())
}
pub(super) fn projections<'c>(
    ctx: &'c LocalContext<'_>,
    &(namespace, node): &(ActivationId, crate::ast::NodeId),
    point: StoragePointId,
) -> Result<Vec<(GuardId, &'c Component)>, GuardedResourceError> {
    let Some(saved) = ctx
        .raw
        .projections
        .at(&(namespace, node), point)
        .and_then(Option::as_ref)
    else {
        return Ok(vec![]);
    };
    let value = &saved.value;
    ctx.query(point, ctx.guards.truth(), |q| {
        let a = q.activation_live_when(namespace)?;
        let b = q.activation_live_when(saved.declaration)?;
        let g = q.guards.and(a, b)?;
        Ok(value
            .guarded_values(q.guards, g)?
            .into_iter()
            .filter_map(|(g, v)| v.as_ref().map(|v| (g, v)))
            .collect())
    })
}
macro_rules! receiver_reader {
    ($name:ident,$field:ident,$value:ty) => {
        pub(super) fn $name<'c>(
            ctx: &'c LocalContext<'_>,
            &(namespace, node): &(ActivationId, crate::ast::NodeId),
            point: StoragePointId,
        ) -> Result<Vec<(GuardId, &'c $value)>, GuardedResourceError> {
            let Some(saved) = ctx
                .raw
                .receivers
                .at(&(namespace, node), point)
                .and_then(Option::as_ref)
            else {
                return Ok(vec![]);
            };
            let value = &saved.value;
            ctx.query(point, ctx.guards.truth(), |q| {
                let a = q.activation_live_when(namespace)?;
                let b = q.activation_live_when(saved.declaration)?;
                let g = q.guards.and(a, b)?;
                let g = q.guards.and(g, value.when)?;
                Ok(value
                    .$field
                    .guarded_values(q.guards, g)?
                    .into_iter()
                    .filter_map(|(g, v)| v.as_ref().map(|v| (g, v)))
                    .collect())
            })
        }
    };
}
receiver_reader!(receiver_regions, regions, Region);
receiver_reader!(receiver_positions, positions, OwnershipPosition);
receiver_reader!(receiver_storage, storage, AddressId);
impl LocalColumn<'_, (ActivationId, SlotId), SavedSlotValue> {
    pub(crate) fn any_value(&self, predicate: impl Fn(&SavedSlotValue) -> bool) -> bool {
        self.ctx
            .raw
            .slots
            .rows
            .values()
            .flatten()
            .filter_map(|(_, v)| v.as_ref())
            .any(|slot| {
                slot.constants
                    .values()
                    .iter()
                    .any(|v| v.as_ref().is_some_and(&predicate))
            })
            || self
                .ctx
                .raw
                .bindings
                .rows
                .values()
                .flatten()
                .filter_map(|(_, v)| v.as_ref())
                .any(|b| {
                    b.value
                        .values()
                        .iter()
                        .any(|v| v.as_ref().is_some_and(&predicate))
                })
    }
}
