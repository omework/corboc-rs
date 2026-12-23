//! Read-only interval index over saved proof memberships. A query visits only
//! intervals covering its point; it stores no per-instruction environment/map.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry<V> {
    start: usize,
    end: usize,
    value: V,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Node<V> {
    center: usize,
    crossing: Vec<Entry<V>>,
    by_end: Vec<usize>,
    left: Option<Box<Node<V>>>,
    right: Option<Box<Node<V>>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MembershipIndex<V> {
    root: Option<Box<Node<V>>>,
}
impl<V: Copy + Ord> MembershipIndex<V> {
    pub fn new(entries: impl IntoIterator<Item = (std::ops::Range<usize>, V)>) -> Self {
        let mut entries: Vec<_> = entries
            .into_iter()
            .map(|(range, value)| {
                assert!(
                    range.start < range.end,
                    "proof membership spans are nonempty"
                );
                Entry {
                    start: range.start,
                    end: range.end,
                    value,
                }
            })
            .collect();
        entries.sort_by_key(|e| (e.start, e.end, e.value));
        fn build<V: Copy + Ord>(entries: Vec<Entry<V>>) -> Option<Box<Node<V>>> {
            if entries.is_empty() {
                return None;
            }
            // Choosing a start, not an exclusive end, guarantees progress.
            let center = entries[entries.len() / 2].start;
            let mut left = vec![];
            let mut right = vec![];
            let mut crossing = vec![];
            for entry in entries {
                if entry.end <= center {
                    left.push(entry);
                } else if entry.start > center {
                    right.push(entry);
                } else {
                    crossing.push(entry);
                }
            }
            let mut by_end: Vec<_> = (0..crossing.len()).collect();
            by_end.sort_by_key(|&i| std::cmp::Reverse(crossing[i].end));
            Some(Box::new(Node {
                center,
                crossing,
                by_end,
                left: build(left),
                right: build(right),
            }))
        }
        Self {
            root: build(entries),
        }
    }
    pub fn at(&self, point: usize) -> Vec<V> {
        let mut found = vec![];
        let mut current = self.root.as_deref();
        while let Some(node) = current {
            if point < node.center {
                for entry in node.crossing.iter().take_while(|e| e.start <= point) {
                    found.push(entry.value);
                }
                current = node.left.as_deref();
            } else {
                for &index in node
                    .by_end
                    .iter()
                    .take_while(|&&i| node.crossing[i].end > point)
                {
                    found.push(node.crossing[index].value);
                }
                current = node.right.as_deref();
            }
        }
        found.sort();
        found.dedup();
        found
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interval_queries_match_a_dense_oracle_with_holes_nested_spans_and_reused_values() {
        let spans: Vec<_> = (0..100)
            .flat_map(|value| {
                let start = (value * 19) % 200;
                [
                    (start..start + 1 + value % 23, value),
                    (start + 40..start + 43, value),
                ]
            })
            .collect();
        let index = MembershipIndex::new(spans.clone());
        for point in 0..300 {
            let expected: std::collections::BTreeSet<_> = spans
                .iter()
                .filter(|(range, _)| range.contains(&point))
                .map(|(_, value)| *value)
                .collect();
            assert_eq!(index.at(point), expected.into_iter().collect::<Vec<_>>());
        }
    }
    #[test]
    fn single_point_and_equal_start_spans_keep_exclusive_endpoints() {
        let index = MembershipIndex::new([(5..6, 1), (5..100, 2), (5..6, 3)]);
        assert_eq!(index.at(4), vec![]);
        assert_eq!(index.at(5), vec![1, 2, 3]);
        assert_eq!(index.at(6), vec![2]);
        assert_eq!(index.at(100), vec![]);
    }
}
