use std::collections::VecDeque;

use dot::{Id, LabelText};
use ide_db::{
    FxIndexMap, RootDatabase,
    base_db::{
        BuiltCrateData, Crate, ExtraCrateData, SourceDatabase, all_crates, salsa::plumbing::AsId,
    },
};

// Feature: View Crate Graph
//
// Renders the currently loaded crate graph as an SVG graphic. Requires the `dot` tool, which
// is part of graphviz, to be installed.
//
// Only workspace crates are included, no crates.io dependencies or sysroot crates.
//
// | Editor  | Action Name |
// |---------|-------------|
// | VS Code | **rust-analyzer: View Crate Graph** |
pub(crate) fn view_crate_graph(db: &RootDatabase, full: bool) -> String {
    let all_crates = all_crates(db);
    let crates_to_render: FxIndexMap<Crate, (&BuiltCrateData, &ExtraCrateData)> = all_crates
        .iter()
        .copied()
        .map(|krate| (krate, (krate.data(db), krate.extra_data(db))))
        .filter(|(_, (crate_data, _))| {
            if full {
                true
            } else {
                // Only render workspace crates
                let root_id = db.file_source_root(crate_data.root_file_id).source_root_id(db);
                !db.source_root(root_id).source_root(db).is_library
            }
        })
        .collect();

    let adj: Vec<Vec<usize>> = crates_to_render
        .values()
        .map(|(crate_data, _)| {
            crate_data
                .dependencies
                .iter()
                .filter_map(|dep| crates_to_render.get_index_of(&dep.crate_id))
                .collect()
        })
        .collect();
    let edges = transitive_reduction(crates_to_render.len(), &adj)
        .into_iter()
        .map(|(from, to)| {
            (
                *crates_to_render.get_index(from).unwrap().0,
                *crates_to_render.get_index(to).unwrap().0,
            )
        })
        .collect();

    let graph = DotCrateGraph { crates_to_render, edges };

    let mut dot = Vec::new();
    dot::render(&graph, &mut dot).unwrap();
    String::from_utf8(dot).unwrap()
}

/// Computes the transitive reduction (Hasse diagram) of a directed graph while
/// deduplicating parallel edges and removing self-loops.
///
/// For DAGs, returns the unique minimal edge set with the exact same reachability
/// relation via bitset DP in leaf-first topological order. If a cycle is encountered,
/// falls back cleanly to returning all deduplicated non-self edges.
fn transitive_reduction(node_count: usize, adj: &[Vec<usize>]) -> Vec<(usize, usize)> {
    debug_assert_eq!(node_count, adj.len());

    let mut dedup_adj: Vec<Vec<usize>> = Vec::with_capacity(node_count);
    let mut seen_stamp = vec![0usize; node_count];
    for (u, neighbors) in adj.iter().enumerate() {
        let stamp = u + 1;
        let mut dedup = Vec::with_capacity(neighbors.len());
        for &v in neighbors {
            if v == u || seen_stamp[v] == stamp {
                continue;
            }
            seen_stamp[v] = stamp;
            dedup.push(v);
        }
        dedup_adj.push(dedup);
    }

    let mut rev_adj: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut out_deg = vec![0usize; node_count];
    for (u, neighbors) in dedup_adj.iter().enumerate() {
        out_deg[u] = neighbors.len();
        for &v in neighbors {
            rev_adj[v].push(u);
        }
    }

    let mut queue = VecDeque::new();
    for (u, &deg) in out_deg.iter().enumerate() {
        if deg == 0 {
            queue.push_back(u);
        }
    }

    let mut topo_order = Vec::with_capacity(node_count);
    while let Some(v) = queue.pop_front() {
        topo_order.push(v);
        for &u in &rev_adj[v] {
            out_deg[u] -= 1;
            if out_deg[u] == 0 {
                queue.push_back(u);
            }
        }
    }

    if topo_order.len() != node_count {
        let mut edges = Vec::new();
        for (u, neighbors) in dedup_adj.iter().enumerate() {
            for &v in neighbors {
                edges.push((u, v));
            }
        }
        return edges;
    }

    let words = node_count.div_ceil(64);
    let mut reach = vec![0u64; node_count * words];
    let mut indirect = vec![0u64; words];
    let mut keep: Vec<Vec<usize>> = vec![Vec::new(); node_count];

    for &u in &topo_order {
        let neighbors = &dedup_adj[u];
        if neighbors.is_empty() {
            continue;
        }
        indirect.fill(0);
        for &v in neighbors {
            let v_offset = v * words;
            let v_reach = &reach[v_offset..v_offset + words];
            for (dst, &src) in indirect.iter_mut().zip(v_reach) {
                *dst |= src;
            }
        }

        let u_offset = u * words;
        let u_reach = &mut reach[u_offset..u_offset + words];
        u_reach.copy_from_slice(&indirect);

        for &v in neighbors {
            let word = v / 64;
            let bit = 1u64 << (v % 64);
            u_reach[word] |= bit;
            if indirect[word] & bit == 0 {
                keep[u].push(v);
            }
        }
    }

    let mut edges = Vec::new();
    for (u, neighbors) in keep.into_iter().enumerate() {
        for v in neighbors {
            edges.push((u, v));
        }
    }
    edges
}

struct DotCrateGraph<'db> {
    crates_to_render: FxIndexMap<Crate, (&'db BuiltCrateData, &'db ExtraCrateData)>,
    edges: Vec<(Crate, Crate)>,
}

type Edge = (Crate, Crate);

impl<'a> dot::GraphWalk<'a, Crate, Edge> for DotCrateGraph<'_> {
    fn nodes(&'a self) -> dot::Nodes<'a, Crate> {
        self.crates_to_render.keys().copied().collect()
    }

    fn edges(&'a self) -> dot::Edges<'a, Edge> {
        self.edges.as_slice().into()
    }

    fn source(&'a self, edge: &Edge) -> Crate {
        edge.0
    }

    fn target(&'a self, edge: &Edge) -> Crate {
        edge.1
    }
}

impl<'a> dot::Labeller<'a, Crate, Edge> for DotCrateGraph<'_> {
    fn graph_id(&'a self) -> Id<'a> {
        Id::new("rust_analyzer_crate_graph").unwrap()
    }

    fn node_id(&'a self, n: &Crate) -> Id<'a> {
        let id = n.as_id().index();
        Id::new(format!("_{id:?}")).unwrap()
    }

    fn node_shape(&'a self, _node: &Crate) -> Option<LabelText<'a>> {
        Some(LabelText::LabelStr("box".into()))
    }

    fn node_label(&'a self, n: &Crate) -> LabelText<'a> {
        let name = self.crates_to_render[n]
            .1
            .display_name
            .as_ref()
            .map_or("(unnamed crate)", |name| name.as_str());
        LabelText::LabelStr(name.into())
    }
}

#[cfg(test)]
mod tests {
    use ide_db::{FxHashMap, FxHashSet};

    use crate::fixture;

    use super::transitive_reduction;

    fn parse_dot_edges(dot: &str) -> FxHashSet<(String, String)> {
        let mut labels: FxHashMap<String, String> = FxHashMap::default();
        let mut edges = FxHashSet::default();
        for line in dot.lines() {
            let line = line.trim();
            if let Some((from, to)) = line.split_once(" -> ") {
                let to = to.split_once('[').map_or(to, |(id, _)| id).trim_end_matches(';');
                if let (Some(from_label), Some(to_label)) = (labels.get(from), labels.get(to)) {
                    edges.insert((from_label.clone(), to_label.clone()));
                }
            } else if let Some((id, rest)) = line.split_once("[label=\"")
                && let Some((label, _)) = rest.split_once('"')
            {
                labels.insert(id.to_owned(), label.to_owned());
            }
        }
        edges
    }

    fn compute_reachability(node_count: usize, edges: &[(usize, usize)]) -> Vec<Vec<bool>> {
        let mut adj = vec![Vec::new(); node_count];
        for &(u, v) in edges {
            adj[u].push(v);
        }
        let mut reach = vec![vec![false; node_count]; node_count];
        for start in 0..node_count {
            let mut stack = adj[start].clone();
            while let Some(cur) = stack.pop() {
                if !reach[start][cur] {
                    reach[start][cur] = true;
                    stack.extend_from_slice(&adj[cur]);
                }
            }
        }
        reach
    }

    #[test]
    fn diamond_removes_transitive_edge() {
        let (analysis, _) = fixture::file(
            r#"
//- /a/lib.rs crate:a deps:b,c
//- /b/lib.rs crate:b deps:c
//- /c/lib.rs crate:c
"#,
        );
        let dot = analysis.view_crate_graph(false).unwrap();
        let edges = parse_dot_edges(&dot);
        let expected: FxHashSet<(String, String)> =
            [("a".to_owned(), "b".to_owned()), ("b".to_owned(), "c".to_owned())]
                .into_iter()
                .collect();
        assert_eq!(edges, expected, "unexpected dot:\n{dot}");
    }

    #[test]
    fn full_flag_includes_library_crates() {
        let (analysis, _) = fixture::file(
            r#"
//- /app/lib.rs crate:app deps:mid,lib_dep
//- /mid/lib.rs crate:mid deps:lib_dep
//- /lib_dep/lib.rs crate:lib_dep new_source_root:library
"#,
        );
        let workspace_dot = analysis.view_crate_graph(false).unwrap();
        let workspace_edges = parse_dot_edges(&workspace_dot);
        assert_eq!(
            workspace_edges,
            [("app".to_owned(), "mid".to_owned())].into_iter().collect(),
            "unexpected workspace dot:\n{workspace_dot}"
        );

        let full_dot = analysis.view_crate_graph(true).unwrap();
        let full_edges = parse_dot_edges(&full_dot);
        assert_eq!(
            full_edges,
            [("app".to_owned(), "mid".to_owned()), ("mid".to_owned(), "lib_dep".to_owned())]
                .into_iter()
                .collect(),
            "unexpected full dot:\n{full_dot}"
        );
    }

    #[test]
    fn transitive_reduction_deep_chain() {
        let n = 150;
        let adj: Vec<Vec<usize>> = (0..n).map(|i| ((i + 1)..n).collect()).collect();
        let reduced = transitive_reduction(n, &adj);
        let expected: Vec<(usize, usize)> = (0..(n - 1)).map(|i| (i, i + 1)).collect();
        assert_eq!(reduced, expected);
    }

    #[test]
    fn transitive_reduction_deduplicates_parallel_and_self_edges() {
        let adj = vec![vec![0, 1, 1, 2, 2], vec![1, 2, 2], vec![2]];
        let reduced = transitive_reduction(3, &adj);
        assert_eq!(reduced, vec![(0, 1), (1, 2)]);
    }

    #[test]
    fn transitive_reduction_preserves_bipartite_zero_redundancy() {
        let left = 40;
        let right = 40;
        let mut adj = vec![Vec::new(); left + right];
        for row in adj.iter_mut().take(left) {
            row.extend(left..(left + right));
        }
        let reduced = transitive_reduction(left + right, &adj);
        assert_eq!(reduced.len(), left * right);
    }

    #[test]
    fn transitive_reduction_preserves_exact_reachability_and_minimality() {
        let mut seed: u64 = 0x5f37_59df_1234_5678;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            seed >> 33
        };

        for case in 0..8 {
            let n = 16 + (case % 5) * 8;
            let mut adj = vec![Vec::new(); n];
            let mut orig_edges = Vec::new();
            for (u, neighbors) in adj.iter_mut().enumerate() {
                for v in (u + 1)..n {
                    if next() % 100 < 35 {
                        neighbors.push(v);
                        orig_edges.push((u, v));
                    }
                }
            }

            let orig_reach = compute_reachability(n, &orig_edges);
            let reduced = transitive_reduction(n, &adj);
            let reduced_reach = compute_reachability(n, &reduced);
            assert_eq!(reduced_reach, orig_reach, "reachability mismatch in case {case}");

            // Every remaining edge must be essential: removing any single edge breaks reachability.
            for skip in 0..reduced.len() {
                let without: Vec<(usize, usize)> = reduced
                    .iter()
                    .copied()
                    .enumerate()
                    .filter_map(|(i, e)| (i != skip).then_some(e))
                    .collect();
                let reach_without = compute_reachability(n, &without);
                assert_ne!(
                    reach_without, orig_reach,
                    "edge {:?} was redundant in case {case}",
                    reduced[skip]
                );
            }
        }
    }

    #[test]
    fn transitive_reduction_cycle_fallback_keeps_dedup_edges() {
        let adj = vec![vec![0, 1, 1], vec![2, 2], vec![0]];
        let reduced = transitive_reduction(3, &adj);
        assert_eq!(reduced, vec![(0, 1), (1, 2), (2, 0)]);
    }
}
