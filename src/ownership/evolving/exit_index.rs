//! Reverse lookups for the live ledger. Edges narrow a search. A conditional
//! binding or stack still decides whether the edge exists on the active path.
use super::*;
use std::collections::BTreeSet;

fn unlink<K: std::hash::Hash + Eq, V: Ord>(map: &mut HashMap<K, BTreeSet<V>>, key: &K, value: &V) {
    if let Some(set) = map.get_mut(key) {
        set.remove(value);
        if set.is_empty() {
            map.remove(key);
        }
    }
}

/// Each overlay has its own reverse edges. Dropping a child also drops its
/// shadows. Only entries actually written back become part of the parent.
#[derive(Clone, Debug, Default)]
pub(super) struct FrameIndex {
    pub(super) labels: HashMap<OwnerId, BTreeSet<LabelId>>,
    parents: HashMap<Component, BTreeSet<OwnershipPosition>>,
}

impl FrameIndex {
    pub(super) fn track_child(
        &mut self,
        parent: &OwnershipPosition,
        field: &StructuralField,
        value: Option<&ConditionalFact<StructuralValue>>,
    ) {
        let StructuralField::Child(key @ (Component::Selected(_) | Component::Interval(..))) =
            field
        else {
            return;
        };
        if value.is_some_and(|fact| fact.as_known() != Some(&StructuralValue::Flag(false))) {
            self.parents.entry(*key).or_default().insert(parent.clone());
        } else {
            unlink(&mut self.parents, key, parent);
        }
    }
}

impl ScopeLedger {
    pub(super) fn write_binding(
        &mut self,
        label: LabelId,
        value: Option<ConditionalFact<EncounteredBinding>>,
    ) -> Option<ConditionalFact<EncounteredBinding>> {
        let old = self.bindings.remove(&label);
        if let Some(binding) = &old {
            for arm in binding.values() {
                if let EncounteredBinding::Position { position, .. } = arm {
                    unlink(&mut self.index.labels, &position.owner, &label);
                }
            }
        }
        if let Some(binding) = value {
            for arm in binding.values() {
                if let EncounteredBinding::Position { position, .. } = arm {
                    self.index
                        .labels
                        .entry(position.owner)
                        .or_default()
                        .insert(label);
                }
            }
            self.bindings.insert(label, binding);
        }
        old
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LinkRole {
    Target,
    HolderOrTarget,
}

/// Owners can appear in more than one component stack. A restitution target
/// must have a push above it. A contained holder can also be the top entry.
#[derive(Clone, Debug, Default)]
pub(super) struct LinkIndex {
    members: HashMap<OwnerId, BTreeSet<StackRegion>>,
    targets: HashMap<OwnerId, BTreeSet<StackRegion>>,
    changed: BTreeSet<StackRegion>,
    unchecked: BTreeSet<StackRegion>,
}

impl LinkIndex {
    pub(super) fn invalidate(&mut self, owner: OwnerId) {
        if let Some(regions) = self.members.get(&owner) {
            self.changed.extend(regions.iter().cloned());
        }
    }
}

impl EvolvingScopeState {
    /// A parent overlay may still name an owner shadowed by a child. The
    /// caller reads the visible binding and intersects its arm with reach.
    pub(super) fn labels_for(
        &self,
        owners: impl IntoIterator<Item = OwnerId>,
    ) -> BTreeSet<LabelId> {
        let mut labels = BTreeSet::new();
        for owner in owners {
            for ledger in &self.frames {
                if let Some(entries) = ledger.index.labels.get(&owner) {
                    labels.extend(entries);
                }
            }
        }
        labels
    }

    pub(super) fn selection_parents(
        &self,
        component: Option<Component>,
    ) -> BTreeSet<OwnershipPosition> {
        let mut parents = BTreeSet::new();
        for frame in &self.frames {
            if let Some(key) = component {
                if let Some(entries) = frame.index.parents.get(&key) {
                    parents.extend(entries.iter().cloned());
                }
            } else {
                parents.extend(frame.index.parents.values().flatten().cloned());
            }
        }
        #[cfg(test)]
        for frame in &self.frames {
            for (p, fields) in &frame.structure {
                for (field, value) in fields {
                    if let StructuralField::Child(
                        key @ (Component::Selected(_) | Component::Interval(..)),
                    ) = field
                        && component.is_none_or(|c| c == *key)
                        && value
                            .values()
                            .iter()
                            .any(|v| matches!(v, StructuralValue::Flag(true)))
                    {
                        assert!(parents.contains(p));
                    }
                }
            }
        }
        parents
    }

    pub(super) fn index_stack(&mut self, region: &StackRegion, previous: Option<StackId>) {
        let current = self.stack(region);
        if current == previous {
            return;
        }
        if let Some(old) = previous {
            for (p, below) in self.stacks.member_candidates(old) {
                unlink(&mut self.links.members, &p.owner, region);
                if below {
                    unlink(&mut self.links.targets, &p.owner, region);
                }
            }
        }
        if let Some(new) = current {
            for (p, below) in self.stacks.member_candidates(new) {
                self.links
                    .members
                    .entry(p.owner)
                    .or_default()
                    .insert(region.clone());
                if below {
                    self.links
                        .targets
                        .entry(p.owner)
                        .or_default()
                        .insert(region.clone());
                }
            }
        }
        self.links.changed.insert(region.clone());
    }

    /// The full relationship walk also rejected invalid region links for
    /// unrelated owners. Skip a stack only if membership implies the right
    /// structural region on *every* path, regardless of liveness. Otherwise
    /// retain the ordinary guarded check, including after any reach change.
    fn region_consistent(&mut self, region: &StackRegion) -> Result<bool, EvolvingError> {
        let Some(root) = self.stack(region) else {
            return Ok(true);
        };
        let members = self
            .stacks
            .member_candidates(root)
            .into_iter()
            .map(|(p, _)| p.clone())
            .collect::<Vec<_>>();
        for p in members {
            let actual = self.structural(&p, StructuralField::Region);
            if matches!(actual.as_known(), Some(StructuralValue::Region(Some(r))) if r == region) {
                continue;
            }
            let valid = actual.predicate(
                &mut self.guards,
                |v| matches!(v, StructuralValue::Region(Some(r)) if r == region),
            )?;
            let member = self.stacks.contains_when(&mut self.guards, root, &p)?;
            if !self.guards.implies(member, valid)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn link_regions(
        &mut self,
        owners: impl IntoIterator<Item = OwnerId>,
        role: LinkRole,
    ) -> Result<BTreeSet<StackRegion>, EvolvingError> {
        while let Some(region) = self.links.changed.first().cloned() {
            if self.region_consistent(&region)? {
                self.links.unchecked.remove(&region);
            } else {
                self.links.unchecked.insert(region.clone());
            }
            self.links.changed.remove(&region);
        }
        let mut result = self.links.unchecked.clone();
        let by_owner = if role == LinkRole::HolderOrTarget {
            &self.links.members
        } else {
            &self.links.targets
        };
        for owner in owners {
            if let Some(regions) = by_owner.get(&owner) {
                result.extend(regions.iter().cloned());
            }
        }
        Ok(result)
    }
}
