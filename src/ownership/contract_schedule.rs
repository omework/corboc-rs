//! Dependency ordering for local callable validation. Graph edges refer to
//! saved concrete callable identities; this does not inspect or retype syntax.
use super::*;
use crate::body_typer::BodyKey;
use std::collections::{BTreeSet, HashMap};

pub(super) fn dependency_groups(table: &EffectTable, keys: &[BodyKey]) -> Vec<Vec<BodyKey>> {
    let edges = dependency_edges(table, keys);
    components(&edges)
        .into_iter()
        .map(|group| group.into_iter().map(|i| keys[i].clone()).collect())
        .collect()
}

fn dependency_edges(table: &EffectTable, keys: &[BodyKey]) -> Vec<Vec<usize>> {
    let indices: HashMap<_, _> = keys.iter().enumerate().map(|(i, k)| (k, i)).collect();
    let cleanup: Vec<_> = table
        .cleanups
        .values()
        .filter_map(|k| indices.get(k).copied())
        .collect();
    let edges: Vec<Vec<usize>> = keys
        .iter()
        .map(|key| {
            let mut dependencies: BTreeSet<_> = cleanup.iter().copied().collect();
            for block in &table.entries[key].graph.blocks {
                for located in &block.instructions {
                    if let FlowInstruction::Invoke { callee, .. } = &located.instruction {
                        if let Some(&i) = indices.get(callee) {
                            dependencies.insert(i);
                        }
                    }
                }
            }
            dependencies.into_iter().collect()
        })
        .collect();
    edges
}

/// Iterative SCC decomposition in dependency-first order. Ordering is stable
/// even when the source table's hash-map iteration order differs.
fn components(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; edges.len()];
    let mut order = vec![];
    for root in 0..edges.len() {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut pending = vec![(root, 0)];
        while let Some((node, next)) = pending.last_mut() {
            if let Some(&child) = edges[*node].get(*next) {
                *next += 1;
                if !seen[child] {
                    seen[child] = true;
                    pending.push((child, 0));
                }
            } else {
                order.push(*node);
                pending.pop();
            }
        }
    }
    let mut reverse = vec![vec![]; edges.len()];
    for (node, children) in edges.iter().enumerate() {
        for &child in children {
            reverse[child].push(node);
        }
    }
    seen.fill(false);
    let mut groups = vec![];
    for root in order.into_iter().rev() {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut pending = vec![root];
        let mut group = vec![];
        while let Some(node) = pending.pop() {
            group.push(node);
            for &child in &reverse[node] {
                if !seen[child] {
                    seen[child] = true;
                    pending.push(child);
                }
            }
        }
        group.sort_unstable();
        groups.push(group);
    }
    groups.reverse();
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orders_diamond_dependencies_once_and_keeps_recursive_hypotheses_together() {
        assert_eq!(
            components(&[vec![1, 2], vec![3], vec![3], vec![]]),
            vec![vec![3], vec![1], vec![2], vec![0]]
        );
        assert_eq!(
            components(&[vec![1], vec![2], vec![1, 3], vec![]]),
            vec![vec![3], vec![1, 2], vec![0]]
        );
    }
    #[test]
    fn dependency_depth_does_not_use_the_native_call_stack() {
        let edges = (0..4096)
            .map(|i| if i + 1 < 4096 { vec![i + 1] } else { vec![] })
            .collect::<Vec<_>>();
        let groups = components(&edges);
        assert_eq!(groups.len(), 4096);
        assert_eq!(groups.first(), Some(&vec![4095]));
        assert_eq!(groups.last(), Some(&vec![0]));
    }
}
