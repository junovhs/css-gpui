use std::sync::LazyLock;

use css_gpui::{
    SceneSourceGraph, extractor,
    ir::{Paint, SceneIr},
    layout, paint, resolver,
};
use gpui::Rgba;

use crate::effects::GlassComposer;

const PEN: &str = include_str!("../../../source.html");
const CSS: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/linked.css")),
    // Project the authored focus-track tint onto a supported color field.
    // The two stops in each range's CSS share this tint.
    "\n#app > footer input[type=range] { color: var(--tint); }",
    "\nbody { --hue1: 0; --hue2: 0; }",
);

pub(super) struct Palette {
    pub(super) composer: GlassComposer,
    pub(super) accents: [Rgba; 2],
    pub(super) hover: Vec<Paint>,
}

struct PaletteSource {
    graph: SceneSourceGraph,
    override_rule: usize,
    ranges: [usize; 2],
    rows: Vec<usize>,
}

static SOURCE: LazyLock<PaletteSource> = LazyLock::new(|| {
    let mut graph = SceneSourceGraph::from_strings_at_viewport("neon-glass", PEN, CSS, 1100.0)
        .expect("parse the pinned Neon Glass source");
    let override_rule = graph
        .css_rules
        .iter()
        .position(|rule| {
            rule.selectors == ["body"]
                && rule
                    .declarations
                    .first()
                    .is_some_and(|decl| decl.property == "--hue1")
        })
        .expect("find the body hue overrides");
    for rule in &mut graph.css_rules {
        for selector in &mut rule.selectors {
            *selector = selector.replace(":hover", ".neon-native-hover");
        }
    }
    let mut ranges = Vec::new();
    let mut rows = Vec::new();
    for node in &mut graph.html_nodes {
        if node
            .attributes
            .iter()
            .any(|(name, value)| name == "type" && value == "range")
        {
            ranges.push(node.id);
        }
        // Resolve the authored hover effects for every menu row once per palette.
        if node.name.as_deref() == Some("li") {
            rows.push(node.id);
            if let Some((_, classes)) = node.attributes.iter_mut().find(|(key, _)| key == "class") {
                classes.push_str(" neon-native-hover");
            } else {
                node.attributes
                    .push(("class".to_owned(), "neon-native-hover".to_owned()));
            }
        }
    }
    PaletteSource {
        graph,
        override_rule,
        ranges: ranges.try_into().expect("two authored ranges"),
        rows,
    }
});

pub(super) fn resolve(hues: [i32; 2]) -> (SceneIr, [Rgba; 2], Vec<Paint>) {
    let mut graph = SOURCE.graph.clone();
    let rule = &mut graph.css_rules[SOURCE.override_rule];
    for (decl, hue) in rule.declarations.iter_mut().zip(hues) {
        decl.value = hue.to_string();
    }
    // Evaluate the same body custom-property overrides as the authored input
    // handlers. Cascade, HSL and paint interpretation remain in css-gpui.
    let resolved = resolver::resolve_scene_at_viewport(&graph, 1100.0, 760.0).unwrap();
    let scene = extractor::extract_ir(&layout::compute_layout(&resolved), &graph).unwrap();
    let find = |id| {
        let node: &css_gpui::HtmlNode = &graph.html_nodes[id];
        scene
            .nodes
            .iter()
            .find(|resolved| resolved.source.dom_path == node.dom_path)
            .unwrap()
    };
    let accents = SOURCE.ranges.map(|id| {
        let value = &find(id).typography.as_ref().unwrap().color.0;
        gpui::rgba(u32::from_be_bytes(paint::rgba(value).unwrap()))
    });
    let hover = SOURCE
        .rows
        .iter()
        .map(|&id| find(id).paint.clone())
        .collect();
    (scene, accents, hover)
}
