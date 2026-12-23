//! Immutable append-only proof events. Clones share their existing prefix;
//! appending never mutates an entry reachable from another proof state.
use std::{fmt, iter::FusedIterator, sync::Arc};

pub struct ProofLog<T> {
    tail: Option<Arc<Entry<T>>>,
    len: usize,
}
struct Entry<T> {
    previous: Option<Arc<Entry<T>>>,
    value: T,
}

// Arc normally drops its last child's chain recursively. Detach uniquely owned
// predecessors iteratively; a shared predecessor stays alive for its other log.
impl<T> Drop for Entry<T> {
    fn drop(&mut self) {
        let mut previous = self.previous.take();
        while let Some(entry) = previous {
            match Arc::into_inner(entry) {
                Some(mut entry) => previous = entry.previous.take(),
                None => break,
            }
        }
    }
}
impl<T> ProofLog<T> {
    pub fn new() -> Self {
        Self { tail: None, len: 0 }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn last(&self) -> Option<&T> {
        self.tail.as_ref().map(|entry| &entry.value)
    }
    /// Identity of the complete immutable sequence, not generic payload equality.
    pub fn shares_with(&self, other: &Self) -> bool {
        self.len == other.len
            && match (&self.tail, &other.tail) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
    /// Existing immutable prefixes in chronological order. No event is cloned
    /// or re-executed; contract application can retain the original witness.
    pub(super) fn prefixes(&self) -> Vec<Self> {
        let mut entries = Vec::with_capacity(self.len);
        let mut entry = self.tail.as_ref();
        while let Some(node) = entry {
            entries.push(node.clone());
            entry = node.previous.as_ref();
        }
        entries
            .into_iter()
            .rev()
            .enumerate()
            .map(|(i, tail)| Self {
                tail: Some(tail),
                len: i + 1,
            })
            .collect()
    }
    pub fn push(&mut self, value: T) {
        let len = self
            .len
            .checked_add(1)
            .expect("proof history length overflow");
        self.tail = Some(Arc::new(Entry {
            previous: self.tail.take(),
            value,
        }));
        self.len = len;
    }
    pub fn clear(&mut self) {
        let tail = self.tail.take();
        self.len = 0;
        drop(tail);
    }
    /// Reads saved events in their original order. Only references are collected
    /// for forward traversal; event payloads and shared prefixes are not copied.
    pub fn iter(&self) -> ProofLogIter<'_, T> {
        let mut values = Vec::with_capacity(self.len);
        let mut entry = self.tail.as_deref();
        while let Some(node) = entry {
            values.push(&node.value);
            entry = node.previous.as_deref();
        }
        ProofLogIter {
            inner: values.into_iter().rev(),
        }
    }
    pub fn extend_from_slice(&mut self, values: &[T])
    where
        T: Clone,
    {
        self.extend(values.iter().cloned());
    }
}
impl<T> Default for ProofLog<T> {
    fn default() -> Self {
        Self::new()
    }
}
impl<T> Clone for ProofLog<T> {
    fn clone(&self) -> Self {
        Self {
            tail: self.tail.clone(),
            len: self.len,
        }
    }
}
impl<T> Extend<T> for ProofLog<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, values: I) {
        for value in values {
            self.push(value);
        }
    }
}
impl<T> FromIterator<T> for ProofLog<T> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        let mut result = Self::new();
        result.extend(values);
        result
    }
}
impl<T> From<Vec<T>> for ProofLog<T> {
    fn from(values: Vec<T>) -> Self {
        values.into_iter().collect()
    }
}
impl<T: PartialEq> PartialEq for ProofLog<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}
impl<T: Eq> Eq for ProofLog<T> {}
impl<T: fmt::Debug> fmt::Debug for ProofLog<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

pub struct ProofLogIter<'a, T> {
    inner: std::iter::Rev<std::vec::IntoIter<&'a T>>,
}
impl<'a, T> Iterator for ProofLogIter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}
impl<T> DoubleEndedIterator for ProofLogIter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.inner.next_back()
    }
}
impl<T> ExactSizeIterator for ProofLogIter<'_, T> {}
impl<T> FusedIterator for ProofLogIter<'_, T> {}
impl<'a, T> IntoIterator for &'a ProofLog<T> {
    type Item = &'a T;
    type IntoIter = ProofLogIter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn branch_appends_and_clear_preserve_shared_prefix_events() {
        // Clone has no T: Clone bound, and the actual payload is the same entry.
        #[derive(Debug, PartialEq, Eq)]
        struct Event(u32);
        let mut before: ProofLog<_> = (0..3).map(Event).collect();
        let mut left = before.clone();
        let mut right = before.clone();
        assert!(Arc::ptr_eq(
            before.tail.as_ref().unwrap(),
            left.tail.as_ref().unwrap()
        ));
        left.push(Event(3));
        right.push(Event(7));
        for ((old, a), b) in before.iter().zip(left.iter()).zip(right.iter()) {
            assert!(std::ptr::eq(old, a) && std::ptr::eq(old, b));
        }
        before.clear();
        assert!(before.is_empty());
        assert_eq!(left.iter().map(|e| e.0).collect::<Vec<_>>(), [0, 1, 2, 3]);
        assert_eq!(right.iter().map(|e| e.0).collect::<Vec<_>>(), [0, 1, 2, 7]);
        assert_eq!(left.last(), Some(&Event(3)));
    }

    #[test]
    fn iteration_equality_and_debug_preserve_vector_semantics() {
        let mut log = ProofLog::new();
        log.extend_from_slice(&[1, 2]);
        log.extend([3, 4]);
        let independent = ProofLog::from(vec![1, 2, 3, 4]);
        assert_eq!(log, independent);
        assert_ne!(log, ProofLog::from(vec![1, 2, 4, 3]));
        assert_eq!(format!("{log:?}"), format!("{:?}", vec![1, 2, 3, 4]));
        let mut iter = log.iter();
        assert_eq!(iter.len(), 4);
        assert_eq!(iter.next(), Some(&1));
        assert_eq!(iter.next_back(), Some(&4));
        assert_eq!(iter.len(), 2);
        assert_eq!(iter.collect::<Vec<_>>(), [&2, &3]);
        let empty = ProofLog::<i32>::new();
        assert!(empty.last().is_none());
        assert_eq!(empty.iter().next(), None);
        assert_eq!(log.iter().rev().copied().collect::<Vec<_>>(), [4, 3, 2, 1]);
        // Shared identity must not override a payload's PartialEq semantics.
        let nan = ProofLog::from(vec![f64::NAN]);
        assert_ne!(nan, nan.clone());
    }

    #[test]
    fn cloning_and_appending_copy_no_previous_payloads_and_drop_each_once() {
        struct Event {
            clones: Arc<AtomicUsize>,
            drops: Arc<AtomicUsize>,
        }
        impl Clone for Event {
            fn clone(&self) -> Self {
                self.clones.fetch_add(1, Ordering::Relaxed);
                Self {
                    clones: self.clones.clone(),
                    drops: self.drops.clone(),
                }
            }
        }
        impl Drop for Event {
            fn drop(&mut self) {
                self.drops.fetch_add(1, Ordering::Relaxed);
            }
        }
        let clones = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let make = || Event {
            clones: clones.clone(),
            drops: drops.clone(),
        };
        let mut base = ProofLog::new();
        base.extend((0..1000).map(|_| make()));
        let branches: Vec<_> = (0..100)
            .map(|_| {
                let mut b = base.clone();
                b.push(make());
                b
            })
            .collect();
        drop(base);
        assert_eq!(clones.load(Ordering::Relaxed), 0);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        drop(branches);
        assert_eq!(drops.load(Ordering::Relaxed), 1100);
    }

    #[test]
    fn long_unique_and_shared_chains_drop_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(|| {
                let mut first: ProofLog<_> = (0..100_000).collect();
                let mut second = first.clone();
                second.extend(100_000..200_000);
                first.clear();
                assert_eq!(second.len(), 200_000);
                second.clear();
                assert!(second.is_empty());
            })
            .unwrap()
            .join()
            .unwrap();
    }
}

#[cfg(test)]
mod prefix_tests {
    use super::*;
    #[test]
    fn prefix_views_share_every_original_event_without_requiring_payload_clone() {
        #[derive(Debug, PartialEq, Eq)]
        struct Event(usize);
        let log: ProofLog<_> = (0..1000).map(Event).collect();
        for (i, prefix) in log.prefixes().into_iter().enumerate() {
            assert_eq!(prefix.len(), i + 1);
            for (a, b) in prefix.iter().zip(log.iter()) {
                assert!(std::ptr::eq(a, b));
            }
            assert!(prefix.shares_with(&log) == (i == 999));
        }
        assert!(log.shares_with(&log.clone()));
    }
}
