//! Equality of currently observed boolean values after scalar Copy/Write.
//! Storage and owners remain independent. Writes detach a destination; ending
//! a snapshot removes it without losing equality between surviving copies.
use super::{AddressId, Shared};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BooleanSnapshots {
    groups: Shared<Vec<BTreeSet<AddressId>>>,
}
impl BooleanSnapshots {
    pub fn groups(&self) -> &[BTreeSet<AddressId>] {
        &self.groups
    }
    pub(super) fn copied(&mut self, source: AddressId, destination: AddressId) {
        if source == destination {
            return;
        }
        self.forget(destination);
        if let Some(group) = self.groups.iter_mut().find(|group| group.contains(&source)) {
            group.insert(destination);
        } else {
            self.groups.push([source, destination].into());
        }
        self.groups.sort();
    }
    pub(super) fn forget(&mut self, address: AddressId) {
        if !self.groups.iter().any(|g| g.contains(&address)) {
            return;
        }
        for group in self.groups.iter_mut() {
            group.remove(&address);
        }
        self.groups.retain(|group| group.len() > 1);
    }
    pub(super) fn clear(&mut self) {
        self.groups.clear();
    }
    pub(super) fn assume(
        &self,
        facts: &mut Shared<BTreeMap<AddressId, u8>>,
        address: AddressId,
        allowed: u8,
    ) -> bool {
        let members = self.groups.iter().find(|g| g.contains(&address));
        if let Some(group) = members {
            if group
                .iter()
                .any(|a| facts.get(a).copied().unwrap_or(3) & allowed == 0)
            {
                return false;
            }
            for &a in group {
                facts.insert(a, allowed);
            }
        } else {
            if facts.get(&address).copied().unwrap_or(3) & allowed == 0 {
                return false;
            }
            facts.insert(address, allowed);
        }
        true
    }
}
