//! Exact shared conditional facts. A condition is compiler proof metadata, not
//! a source reference, a runtime address or an independent ownership position.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChoiceId {
    domain: usize,
    bit: usize,
}

/// A reduced ordered decision graph. Equal branches reduce to one fact; a mixed
/// Available/Transferred fact never reduces to Transferred.
#[derive(Debug, PartialEq, Eq)]
pub struct CanBe<T>(Arc<Fact<T>>, Option<usize>);
impl<T> Clone for CanBe<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone(), self.1)
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Fact<T> {
    Unreachable,
    Known(T),
    Choice {
        id: ChoiceId,
        yes: CanBe<T>,
        no: CanBe<T>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConditionalError {
    EmptyDomain,
    UnreachableCondition,
    WrongCaseCount { expected: usize, actual: usize },
    MissingChoice(ChoiceId),
    DifferentDomains,
    InvalidCase(usize),
}

/// A partial assignment shared by every fact in one conditional state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChoiceCondition {
    values: BTreeMap<ChoiceId, bool>,
}
impl ChoiceCondition {
    pub fn branch(id: ChoiceId, yes: bool) -> Self {
        Self {
            values: [(id, yes)].into(),
        }
    }
    pub fn and(&self, other: &Self) -> Option<Self> {
        let mut result = self.clone();
        for (&id, &value) in &other.values {
            if result.values.get(&id).is_some_and(|old| *old != value) {
                return None;
            }
            result.values.insert(id, value);
        }
        Some(result)
    }
}

impl<T> CanBe<T> {
    pub fn known(value: T) -> Self {
        Self(Arc::new(Fact::Known(value)), None)
    }
    pub fn as_known(&self) -> Option<&T>
    where
        T: PartialEq,
    {
        let mut pending = vec![self];
        let mut value = None;
        let mut seen = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(Arc::as_ptr(&node.0) as usize) {
                continue;
            }
            match node.0.as_ref() {
                Fact::Unreachable => {}
                Fact::Known(next) => {
                    if value.is_some_and(|old| old != next) {
                        return None;
                    }
                    value = Some(next);
                }
                Fact::Choice { yes, no, .. } => {
                    pending.push(yes);
                    pending.push(no);
                }
            }
        }
        value
    }
    pub fn shares_with(&self, other: &Self) -> bool {
        self.1 == other.1 && Arc::ptr_eq(&self.0, &other.0)
    }
    fn choice_id(&self) -> Option<ChoiceId> {
        match self.0.as_ref() {
            Fact::Choice { id, .. } => Some(*id),
            _ => None,
        }
    }
    fn at_choice(&self, choice: ChoiceId, yes: bool) -> &Self {
        match self.0.as_ref() {
            Fact::Choice { id, yes: a, no: b } if *id == choice => {
                if yes {
                    a
                } else {
                    b
                }
            }
            _ => self,
        }
    }
    pub fn evaluate(&self, condition: &ChoiceCondition) -> Result<&T, ConditionalError> {
        if self
            .1
            .is_some_and(|domain| condition.values.keys().any(|id| id.domain != domain))
        {
            return Err(ConditionalError::DifferentDomains);
        }
        let mut node = self;
        loop {
            match node.0.as_ref() {
                Fact::Unreachable => return Err(ConditionalError::UnreachableCondition),
                Fact::Known(value) => return Ok(value),
                Fact::Choice { id, yes, no } => {
                    node = if *condition
                        .values
                        .get(id)
                        .ok_or(ConditionalError::MissingChoice(*id))?
                    {
                        yes
                    } else {
                        no
                    };
                }
            }
        }
    }
    pub fn all(&self, predicate: impl Fn(&T) -> bool) -> bool {
        let mut pending = vec![self];
        let mut seen = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(Arc::as_ptr(&node.0) as usize) {
                continue;
            }
            match node.0.as_ref() {
                Fact::Unreachable => {}
                Fact::Known(value) if !predicate(value) => return false,
                Fact::Known(_) => {}
                Fact::Choice { yes, no, .. } => {
                    pending.push(yes);
                    pending.push(no);
                }
            }
        }
        true
    }
    pub fn node_count(&self) -> usize {
        let mut pending = vec![self];
        let mut seen = BTreeSet::new();
        while let Some(node) = pending.pop() {
            if !seen.insert(Arc::as_ptr(&node.0) as usize) {
                continue;
            }
            if let Fact::Choice { yes, no, .. } = node.0.as_ref() {
                pending.push(yes);
                pending.push(no);
            }
        }
        seen.len()
    }
}
impl<T: Eq> CanBe<T> {
    fn choice(id: ChoiceId, mut yes: Self, mut no: Self) -> Self {
        debug_assert!(yes.1.is_none_or(|domain| domain == id.domain));
        debug_assert!(no.1.is_none_or(|domain| domain == id.domain));
        yes.1 = Some(id.domain);
        no.1 = Some(id.domain);
        if Arc::ptr_eq(&yes.0, &no.0) || yes.0 == no.0 {
            return yes;
        }
        debug_assert!(yes.choice_id().is_none_or(|child| id < child));
        debug_assert!(no.choice_id().is_none_or(|child| id < child));
        Self(Arc::new(Fact::Choice { id, yes, no }), Some(id.domain))
    }
    pub fn under(&self, condition: &ChoiceCondition) -> Result<Self, ConditionalError> {
        if self
            .1
            .is_some_and(|domain| condition.values.keys().any(|id| id.domain != domain))
        {
            return Err(ConditionalError::DifferentDomains);
        }
        fn select<T: Eq>(node: &CanBe<T>, condition: &ChoiceCondition) -> CanBe<T> {
            match node.0.as_ref() {
                Fact::Unreachable | Fact::Known(_) => node.clone(),
                Fact::Choice { id, yes, no } => match condition.values.get(id) {
                    Some(true) => select(yes, condition),
                    Some(false) => select(no, condition),
                    None => CanBe::choice(*id, select(yes, condition), select(no, condition)),
                },
            }
        }
        Ok(select(self, condition))
    }
    pub fn map<U: Eq>(&self, f: impl Fn(&T) -> U) -> CanBe<U> {
        fn visit<T, U: Eq>(
            node: &CanBe<T>,
            f: &impl Fn(&T) -> U,
            cache: &mut BTreeMap<usize, CanBe<U>>,
        ) -> CanBe<U> {
            let key = Arc::as_ptr(&node.0) as usize;
            if let Some(value) = cache.get(&key) {
                return value.clone();
            }
            let result = match node.0.as_ref() {
                Fact::Unreachable => CanBe(Arc::new(Fact::Unreachable), None),
                Fact::Known(value) => CanBe::known(f(value)),
                Fact::Choice { id, yes, no } => {
                    CanBe::choice(*id, visit(yes, f, cache), visit(no, f, cache))
                }
            };
            cache.insert(key, result.clone());
            result
        }
        let mut result = visit(self, &f, &mut BTreeMap::new());
        result.1 = self.1;
        result
    }
    /// Correlate facts from the same domain. This never forms a product of
    /// unrelated condition spaces or independently unions restitution targets.
    pub fn zip<U: Eq, V: Eq>(
        &self,
        other: &CanBe<U>,
        f: impl Fn(&T, &U) -> V,
    ) -> Result<CanBe<V>, ConditionalError> {
        if let (Some(a), Some(b)) = (self.1, other.1) {
            if a != b {
                return Err(ConditionalError::DifferentDomains);
            }
        }
        fn visit<T: Eq, U: Eq, V: Eq>(
            a: &CanBe<T>,
            b: &CanBe<U>,
            f: &impl Fn(&T, &U) -> V,
            cache: &mut BTreeMap<(usize, usize), CanBe<V>>,
        ) -> CanBe<V> {
            let key = (Arc::as_ptr(&a.0) as usize, Arc::as_ptr(&b.0) as usize);
            if let Some(result) = cache.get(&key) {
                return result.clone();
            }
            let result = match (a.0.as_ref(), b.0.as_ref()) {
                (Fact::Unreachable, _) | (_, Fact::Unreachable) => {
                    CanBe(Arc::new(Fact::Unreachable), None)
                }
                (Fact::Known(x), Fact::Known(y)) => CanBe::known(f(x, y)),
                _ => {
                    let id = a
                        .choice_id()
                        .into_iter()
                        .chain(b.choice_id())
                        .min()
                        .unwrap();
                    CanBe::choice(
                        id,
                        visit(a.at_choice(id, true), b.at_choice(id, true), f, cache),
                        visit(a.at_choice(id, false), b.at_choice(id, false), f, cache),
                    )
                }
            };
            cache.insert(key, result.clone());
            result
        }
        let mut result = visit(self, other, &f, &mut BTreeMap::new());
        result.1 = self.1.or(other.1);
        Ok(result)
    }
}

/// The same decision variables encode every column of a joined current state.
/// Cases are existing reachable proof inputs, not invented combinations. An
/// unused suffix bit selects the same case, never an extra ownership outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceDomain {
    id: usize,
    choices: Arc<[ChoiceId]>,
    count: usize,
    active: Arc<[usize]>,
}
impl ChoiceDomain {
    pub fn new(count: usize) -> Result<Self, ConditionalError> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        if count == 0 {
            return Err(ConditionalError::EmptyDomain);
        }
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .expect("proof condition identity overflow");
        let bits = usize::BITS as usize - (count - 1).leading_zeros() as usize;
        Ok(Self {
            id,
            choices: (0..bits).map(|bit| ChoiceId { domain: id, bit }).collect(),
            count,
            active: (0..count).collect(),
        })
    }
    pub fn case_count(&self) -> usize {
        self.active.len()
    }
    pub fn choices(&self) -> &[ChoiceId] {
        &self.choices
    }
    pub fn accepts(&self, condition: &ChoiceCondition) -> bool {
        condition.values.keys().all(|id| self.choices.contains(id))
    }
    pub fn condition(&self, case: usize) -> Result<ChoiceCondition, ConditionalError> {
        let case = *self
            .active
            .get(case)
            .ok_or(ConditionalError::InvalidCase(case))?;
        Ok(ChoiceCondition {
            values: self
                .choices
                .iter()
                .enumerate()
                .map(|(bit, &id)| (id, case & (1 << (self.choices.len() - bit - 1)) == 0))
                .collect(),
        })
    }
    pub fn restricted(&self, condition: &ChoiceCondition) -> Result<Self, ConditionalError> {
        if !self.accepts(condition) {
            return Err(ConditionalError::DifferentDomains);
        }
        let active: Vec<_> = (0..self.case_count())
            .filter(|&case| self.condition(case).unwrap().and(condition).is_some())
            .map(|case| self.active[case])
            .collect();
        if active.is_empty() {
            return Err(ConditionalError::UnreachableCondition);
        }
        Ok(Self {
            id: self.id,
            choices: self.choices.clone(),
            count: self.count,
            active: active.into(),
        })
    }
    pub fn factor<T: Eq + Clone>(&self, values: &[T]) -> Result<CanBe<T>, ConditionalError> {
        if values.len() != self.active.len() {
            return Err(ConditionalError::WrongCaseCount {
                expected: self.active.len(),
                actual: values.len(),
            });
        }
        let mut reachable = vec![None; self.count];
        for (&case, value) in self.active.iter().zip(values) {
            reachable[case] = Some(value);
        }
        fn build<T: Eq + Clone>(
            values: &[Option<&T>],
            choices: &[ChoiceId],
            leaves: &mut Vec<CanBe<T>>,
            nodes: &mut BTreeMap<(ChoiceId, usize, usize), CanBe<T>>,
        ) -> CanBe<T> {
            if values.is_empty() || values.iter().all(Option::is_none) {
                return CanBe(Arc::new(Fact::Unreachable), None);
            }
            if choices.is_empty() {
                if let Some(old) = leaves.iter().find(|old| old.as_known() == values[0]) {
                    return old.clone();
                }
                let result = CanBe::known(values[0].unwrap().clone());
                leaves.push(result.clone());
                return result;
            }
            let split = (1usize << (choices.len() - 1)).min(values.len());
            let yes = build(&values[..split], &choices[1..], leaves, nodes);
            let no = build(&values[split..], &choices[1..], leaves, nodes);
            if yes.shares_with(&no) || yes == no {
                return yes;
            }
            let key = (
                choices[0],
                Arc::as_ptr(&yes.0) as usize,
                Arc::as_ptr(&no.0) as usize,
            );
            nodes
                .entry(key)
                .or_insert_with(|| CanBe::choice(choices[0], yes, no))
                .clone()
        }
        let mut result = build(&reachable, &self.choices, &mut vec![], &mut BTreeMap::new());
        result.1 = Some(self.id);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_choices_share_facts_without_losing_their_four_correlated_results() {
        let domain = ChoiceDomain::new(4).unwrap();
        let x = domain.factor(&['a', 'a', 'b', 'b']).unwrap();
        let y = domain.factor(&['c', 'd', 'c', 'd']).unwrap();
        assert_eq!(x.node_count(), 3);
        assert_eq!(y.node_count(), 3);
        let common = domain.factor(&[true; 4]).unwrap();
        assert_eq!(common.as_known(), Some(&true));
        assert_eq!(common.node_count(), 1);
        let pair = x.zip(&y, |x, y| (*x, *y)).unwrap();
        for (case, expected) in [('a', 'c'), ('a', 'd'), ('b', 'c'), ('b', 'd')]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                pair.evaluate(&domain.condition(case).unwrap()).unwrap(),
                &expected
            );
        }
        let sibling = x.map(|x| if *x == 'a' { 'b' } else { 'a' });
        assert!(
            x.zip(&sibling, |a, b| a != b)
                .unwrap()
                .all(|distinct| *distinct)
        );
        let under_b = x
            .under(&ChoiceCondition::branch(domain.choices()[0], false))
            .unwrap();
        assert_eq!(under_b.as_known(), Some(&'b'));
        assert_eq!(
            y.under(&ChoiceCondition::branch(domain.choices()[0], false))
                .unwrap(),
            y
        );
    }

    #[test]
    fn three_cases_never_invent_a_fourth_and_restriction_preserves_choice_identity() {
        let domain = ChoiceDomain::new(3).unwrap();
        let x = domain.factor(&[10, 20, 30]).unwrap();
        let y = domain.factor(&[1, 2, 3]).unwrap();
        let pair = x.zip(&y, |x, y| (*x, *y)).unwrap();
        assert!(pair.all(|p| matches!(p, (10, 1) | (20, 2) | (30, 3))));
        let impossible = ChoiceCondition::branch(domain.choices()[0], false)
            .and(&ChoiceCondition::branch(domain.choices()[1], false))
            .unwrap();
        assert_eq!(
            pair.evaluate(&impossible),
            Err(ConditionalError::UnreachableCondition)
        );
        let selected = domain
            .restricted(&ChoiceCondition::branch(domain.choices()[1], true))
            .unwrap();
        assert_eq!(selected.case_count(), 2);
        assert_eq!(selected.choices(), domain.choices());
        let reduced = selected.factor(&[10, 30]).unwrap();
        assert_eq!(
            reduced.evaluate(&selected.condition(0).unwrap()).unwrap(),
            &10
        );
        assert_eq!(
            reduced.evaluate(&selected.condition(1).unwrap()).unwrap(),
            &30
        );
        assert!(domain.factor(&[7; 3]).unwrap().all(|v| *v == 7));
    }

    #[test]
    fn unrelated_domains_cannot_be_zipped_even_when_one_fact_is_constant() {
        let a = ChoiceDomain::new(2).unwrap();
        let b = ChoiceDomain::new(2).unwrap();
        assert_eq!(
            a.factor(&[1, 1])
                .unwrap()
                .zip(&b.factor(&[2, 3]).unwrap(), |a, b| a + b),
            Err(ConditionalError::DifferentDomains)
        );
        let literal = CanBe::known(1);
        assert_eq!(
            literal
                .zip(&b.factor(&[2, 3]).unwrap(), |a, b| a + b)
                .unwrap()
                .evaluate(&b.condition(0).unwrap())
                .unwrap(),
            &3
        );
        assert_eq!(
            a.factor(&[true, true])
                .unwrap()
                .evaluate(&b.condition(0).unwrap()),
            Err(ConditionalError::DifferentDomains)
        );
        assert_eq!(
            a.restricted(&ChoiceCondition::branch(b.choices()[0], true)),
            Err(ConditionalError::DifferentDomains)
        );
        assert_eq!(
            a.factor(&[true, true])
                .unwrap()
                .under(&b.condition(0).unwrap()),
            Err(ConditionalError::DifferentDomains)
        );
        assert_eq!(ChoiceDomain::new(0), Err(ConditionalError::EmptyDomain));
        assert!(matches!(
            a.factor(&[1]),
            Err(ConditionalError::WrongCaseCount { .. })
        ));
    }
}
