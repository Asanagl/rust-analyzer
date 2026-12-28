use ide_db::{
    FxIndexMap, RootDatabase,
    base_db::{SourceDatabase, all_crates, salsa::plumbing::AsId},
};
use stdx::format_to;

// Graphviz's default layered `dot` layout can block for tens of seconds on large,
// densely connected workspaces (such as Bevy). Switch to Graphviz's multilevel
// `sfdp` layout once a graph reaches this many edges.
const LARGE_GRAPH_EDGE_THRESHOLD: usize = 1_000;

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
    let crates_to_render: FxIndexMap<_, _> = all_crates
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

    let nodes = crates_to_render.iter().map(|(&krate, (_, extra_data))| {
        let name = extra_data.display_name.as_ref().map_or("(unnamed crate)", |name| name.as_str());
        (krate.as_id().index(), name)
    });
    let edges: Vec<_> = crates_to_render
        .iter()
        .flat_map(|(&krate, (crate_data, _))| {
            crate_data
                .dependencies
                .iter()
                .filter(|dep| crates_to_render.contains_key(&dep.crate_id))
                .map(move |dep| (krate.as_id().index(), dep.crate_id.as_id().index()))
        })
        .collect();

    render_dot(nodes, &edges)
}

fn render_dot<'a>(nodes: impl IntoIterator<Item = (u32, &'a str)>, edges: &[(u32, u32)]) -> String {
    let mut dot = String::from("digraph rust_analyzer_crate_graph {\n");
    if edges.len() >= LARGE_GRAPH_EDGE_THRESHOLD {
        dot.push_str(
            "    graph [layout=sfdp, overlap=scale, repulsiveforce=3, outputorder=edgesfirst];\n",
        );
    }

    for (id, name) in nodes {
        format_to!(dot, "    _{id}[label=\"");
        write_escaped_dot_label(&mut dot, name);
        dot.push_str("\"][shape=\"box\"];\n");
    }
    for &(src, dst) in edges {
        format_to!(dot, "    _{src} -> _{dst};\n");
    }

    dot.push_str("}\n");
    dot
}

fn write_escaped_dot_label(out: &mut String, label: &str) {
    for ch in label.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::fixture;

    use super::render_dot;

    fn node_id<'a>(dot: &'a str, label: &str) -> &'a str {
        let suffix = format!("[label=\"{label}\"][shape=\"box\"];");
        dot.lines()
            .find_map(|line| line.trim().strip_suffix(&suffix))
            .unwrap_or_else(|| panic!("missing node `{label}` in:\n{dot}"))
    }

    #[test]
    fn small_crate_graph_uses_default_layout() {
        let (analysis, _) = fixture::file(
            r#"
//- /a/lib.rs crate:a deps:b
//- /b/lib.rs crate:b
"#,
        );
        let dot = analysis.view_crate_graph(false).unwrap();
        assert!(dot.starts_with("digraph rust_analyzer_crate_graph {\n"));
        assert!(dot.ends_with("}\n"));
        assert!(!dot.contains("layout=sfdp"));
        let a = node_id(&dot, "a");
        let b = node_id(&dot, "b");
        assert!(dot.contains(&format!("    {a} -> {b};\n")));
        assert_eq!(dot.matches(" -> ").count(), 1);
    }

    #[test]
    fn full_flag_includes_library_crates() {
        let (analysis, _) = fixture::file(
            r#"
//- /a/lib.rs crate:a deps:dep
//- /dep/lib.rs crate:dep new_source_root:library
"#,
        );
        let workspace_dot = analysis.view_crate_graph(false).unwrap();
        let _ = node_id(&workspace_dot, "a");
        assert!(!workspace_dot.contains("[label=\"dep\"]"));
        assert_eq!(workspace_dot.matches(" -> ").count(), 0);

        let full_dot = analysis.view_crate_graph(true).unwrap();
        let a = node_id(&full_dot, "a");
        let dep = node_id(&full_dot, "dep");
        assert!(full_dot.contains(&format!("    {a} -> {dep};\n")));
        assert_eq!(full_dot.matches(" -> ").count(), 1);
    }

    #[test]
    fn large_graph_switches_to_sfdp_layout() {
        const SFDP_ATTRS: &str =
            "    graph [layout=sfdp, overlap=scale, repulsiveforce=3, outputorder=edgesfirst];\n";
        let make_edges = |count: u32| (0..count).map(|i| (10 + i / 10, i % 10)).collect::<Vec<_>>();

        let below = make_edges(999);
        let small_dot = render_dot([(0, "a"), (1, "b")], &below);
        assert!(small_dot.ends_with("}\n"));
        assert!(!small_dot.contains("layout=sfdp"));
        assert!(small_dot.contains("    _10 -> _0;\n"));
        assert_eq!(small_dot.matches(" -> ").count(), 999);

        for count in [1_000, 1_001] {
            let edges = make_edges(count);
            let large_dot = render_dot([(0, "a"), (1, "b")], &edges);
            assert!(large_dot.ends_with("}\n"));
            assert!(large_dot.contains(SFDP_ATTRS));
            assert!(large_dot.contains("    _10 -> _0;\n"));
            assert_eq!(large_dot.matches(" -> ").count(), count as usize);
        }
    }

    #[test]
    fn escapes_special_characters_in_labels() {
        let dot = render_dot([(0, "a\"b\\c\nd\re")], &[]);
        assert!(dot.contains(r#"    _0[label="a\"b\\c\nd\re"][shape="box"];"#));
        assert!(dot.ends_with("}\n"));
    }
}
