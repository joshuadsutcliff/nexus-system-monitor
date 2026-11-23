//! Process tree logic (UX plan step 7c).
//!
//! Pure functions. They take `(pid, ppid)` pairs in the order the table sorted them
//! and return the tree order with depth. Sort order inside one parent follows the input
//! order, so the table sort applies within siblings.

use std::collections::HashMap;

/// One row of the flattened tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeRow {
    /// Index into the input slice.
    pub index: usize,
    /// Nesting level. Roots are 0.
    pub depth: u32,
    /// Direct children of this node.
    pub child_count: usize,
    /// True when this node has children and they are hidden.
    pub collapsed: bool,
}

/// Parent index for each entry. `None` means the entry is a root:
/// no parent in the set, a self-parent, or a parent of 0 or less.
/// If a PID appears twice, the first entry owns it.
fn parent_indices(entries: &[(i32, i32)]) -> Vec<Option<usize>> {
    let mut by_pid: HashMap<i32, usize> = HashMap::with_capacity(entries.len());
    for (i, &(pid, _)) in entries.iter().enumerate() {
        by_pid.entry(pid).or_insert(i);
    }
    entries
        .iter()
        .enumerate()
        .map(|(i, &(pid, ppid))| {
            if ppid <= 0 || ppid == pid {
                return None;
            }
            by_pid.get(&ppid).copied().filter(|&p| p != i)
        })
        .collect()
}

/// Children lists and roots, both in input order. A PID cycle has no natural root:
/// the first member in input order becomes a root and the cycle opens there.
fn build_children(entries: &[(i32, i32)]) -> (Vec<Vec<usize>>, Vec<usize>) {
    let parent = parent_indices(entries);
    let n = entries.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots = Vec::new();
    for (i, p) in parent.iter().enumerate() {
        match p {
            Some(p) => children[*p].push(i),
            None => roots.push(i),
        }
    }
    // Break cycles: find nodes that no root reaches.
    let mut seen = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut mark = |from: usize, seen: &mut Vec<bool>, children: &Vec<Vec<usize>>| {
        stack.push(from);
        while let Some(i) = stack.pop() {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            stack.extend(children[i].iter().copied());
        }
    };
    for &r in &roots {
        mark(r, &mut seen, &children);
    }
    for i in 0..n {
        if !seen[i] {
            // Cut the link from this node to its parent so the node starts a new root.
            if let Some(p) = parent[i] {
                children[p].retain(|&c| c != i);
            }
            roots.push(i);
            mark(i, &mut seen, &children);
        }
    }
    roots.sort_unstable();
    (children, roots)
}

/// Flattens the tree to display order. `is_collapsed(index)` says if a node hides its children.
/// Nodes inside a collapsed subtree do not appear.
pub fn flatten_tree(entries: &[(i32, i32)], is_collapsed: &dyn Fn(usize) -> bool) -> Vec<TreeRow> {
    let (children, roots) = build_children(entries);
    let mut out = Vec::with_capacity(entries.len());
    // Explicit stack. Deep chains cannot overflow the call stack.
    let mut stack: Vec<(usize, u32)> = roots.iter().rev().map(|&r| (r, 0)).collect();
    while let Some((i, depth)) = stack.pop() {
        let child_count = children[i].len();
        let collapsed = child_count > 0 && is_collapsed(i);
        out.push(TreeRow {
            index: i,
            depth,
            child_count,
            collapsed,
        });
        if !collapsed {
            stack.extend(children[i].iter().rev().map(|&c| (c, depth + 1)));
        }
    }
    out
}

/// Own value plus every descendant, per input index.
pub fn subtree_sums(entries: &[(i32, i32)], values: &[f64]) -> Vec<f64> {
    let (children, roots) = build_children(entries);
    let mut sums: Vec<f64> = values.to_vec();
    sums.resize(entries.len(), 0.0);
    // Post-order: collect a pre-order list, then add children into parents in reverse.
    let mut order = Vec::with_capacity(entries.len());
    let mut stack: Vec<usize> = roots;
    while let Some(i) = stack.pop() {
        order.push(i);
        stack.extend(children[i].iter().copied());
    }
    let parent = {
        let mut p = vec![None; entries.len()];
        for (i, kids) in children.iter().enumerate() {
            for &k in kids {
                p[k] = Some(i);
            }
        }
        p
    };
    for &i in order.iter().rev() {
        if let Some(p) = parent[i] {
            sums[p] += sums[i];
        }
    }
    sums
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pids(rows: &[TreeRow], e: &[(i32, i32)]) -> Vec<(i32, u32)> {
        rows.iter().map(|r| (e[r.index].0, r.depth)).collect()
    }

    #[test]
    fn nests_children_under_parents_in_input_order() {
        // Input order is the table sort order: 30 sorts before 20.
        let e = [(1, 0), (30, 1), (20, 1), (31, 30)];
        let rows = flatten_tree(&e, &|_| false);
        assert_eq!(pids(&rows, &e), vec![(1, 0), (30, 1), (31, 2), (20, 1)]);
        assert_eq!(rows[0].child_count, 2);
        assert_eq!(rows[1].child_count, 1);
        assert!(!rows[0].collapsed);
    }

    #[test]
    fn orphans_become_roots() {
        let e = [(10, 999), (11, 10), (12, -4), (13, 13)];
        let rows = flatten_tree(&e, &|_| false);
        assert_eq!(pids(&rows, &e), vec![(10, 0), (11, 1), (12, 0), (13, 0)]);
    }

    #[test]
    fn pid_cycle_terminates_and_lists_each_node_once() {
        let e = [(5, 6), (6, 7), (7, 5), (8, 7)];
        let rows = flatten_tree(&e, &|_| false);
        assert_eq!(rows.len(), 4);
        let mut seen: Vec<usize> = rows.iter().map(|r| r.index).collect();
        seen.sort_unstable();
        assert_eq!(seen, vec![0, 1, 2, 3]);
        assert_eq!(rows[0].index, 0);
        assert_eq!(rows[0].depth, 0);
        let sums = subtree_sums(&e, &[1.0, 1.0, 1.0, 1.0]);
        assert!((sums.iter().copied().fold(0.0, f64::max) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn two_cycle_and_duplicate_pid_do_not_hang() {
        let e = [(1, 2), (2, 1), (2, 2)];
        let rows = flatten_tree(&e, &|_| false);
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn collapsed_node_hides_its_whole_subtree() {
        let e = [(1, 0), (2, 1), (3, 2), (4, 1)];
        let rows = flatten_tree(&e, &|i| e[i].0 == 2);
        assert_eq!(pids(&rows, &e), vec![(1, 0), (2, 1), (4, 1)]);
        assert!(rows[1].collapsed);
        let rows = flatten_tree(&e, &|i| e[i].0 == 1);
        assert_eq!(pids(&rows, &e), vec![(1, 0)]);
        assert!(rows[0].collapsed);
    }

    #[test]
    fn a_leaf_is_never_collapsed() {
        let e = [(1, 0), (2, 1)];
        let rows = flatten_tree(&e, &|_| true);
        assert_eq!(rows.len(), 1);
        let rows = flatten_tree(&[(1, 0)], &|_| true);
        assert!(!rows[0].collapsed);
    }

    #[test]
    fn subtree_sums_add_all_descendants() {
        let e = [(1, 0), (2, 1), (3, 2), (4, 1), (9, 0)];
        let v = [1.0, 10.0, 100.0, 1000.0, 5.0];
        let s = subtree_sums(&e, &v);
        assert_eq!(s, vec![1111.0, 110.0, 100.0, 1000.0, 5.0]);
    }

    #[test]
    fn subtree_sums_tolerate_short_values() {
        let s = subtree_sums(&[(1, 0), (2, 1)], &[3.0]);
        assert_eq!(s, vec![3.0, 0.0]);
    }

    #[test]
    fn deep_chain_does_not_overflow() {
        let e: Vec<(i32, i32)> = (1..=50_000).map(|p| (p, p - 1)).collect();
        let rows = flatten_tree(&e, &|_| false);
        assert_eq!(rows.len(), 50_000);
        assert_eq!(rows[49_999].depth, 49_999);
        let s = subtree_sums(&e, &vec![1.0; 50_000]);
        assert!((s[0] - 50_000.0).abs() < 1e-6);
    }

    #[test]
    fn empty_input() {
        assert!(flatten_tree(&[], &|_| false).is_empty());
        assert!(subtree_sums(&[], &[]).is_empty());
    }
}
