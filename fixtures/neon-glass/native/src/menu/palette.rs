use std::sync::LazyLock;

use css_gpui::{SceneSourceGraph, extractor, ir::SceneIr, layout, paint, resolver};
use gpui::Rgba;

use crate::effects::{GlassComposer, PAINT_WORKERS};

use super::rows::{Paints, Style};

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
    pub(super) rows: [Vec<Paints>; 2],
}

struct PaletteSource {
    graph: SceneSourceGraph,
    override_rule: usize,
    ranges: [usize; 2],
    rows: Vec<usize>,
}

const VIEWPORTS: [(f32, f32); 2] = [(1100.0, 760.0), (390.0, 844.0)];

static SOURCES: LazyLock<[PaletteSource; 2]> = LazyLock::new(|| {
    VIEWPORTS.map(|(width, height)| {
        let mut graph =
            SceneSourceGraph::from_strings_at_viewport_size("neon-glass", PEN, CSS, width, height)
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
            if node.name.as_deref() == Some("li") {
                rows.push(node.id);
                // The host maintains the initial selection and updates it on click.
                if let Some((_, classes)) =
                    node.attributes.iter_mut().find(|(key, _)| key == "class")
                {
                    *classes = classes
                        .split_ascii_whitespace()
                        .filter(|class| *class != "selected")
                        .collect::<Vec<_>>()
                        .join(" ");
                }
            }
        }
        PaletteSource {
            graph,
            override_rule,
            ranges: ranges.try_into().expect("two authored ranges"),
            rows,
        }
    })
});

pub(super) fn resolve(hues: [i32; 2]) -> (SceneIr, [Rgba; 2], [Vec<[Style; 2]>; 2]) {
    let (wide, narrow) = PAINT_WORKERS.install(|| {
        rayon::join(
            || resolve_at(hues, &SOURCES[0], VIEWPORTS[0]),
            || resolve_at(hues, &SOURCES[1], VIEWPORTS[1]),
        )
    });
    (wide.0, wide.1, [wide.2, narrow.2])
}

fn resolve_at(
    hues: [i32; 2],
    source: &PaletteSource,
    (width, height): (f32, f32),
) -> (SceneIr, [Rgba; 2], Vec<[Style; 2]>) {
    let mut graph = source.graph.clone();
    let rule = &mut graph.css_rules[source.override_rule];
    for (decl, hue) in rule.declarations.iter_mut().zip(hues) {
        decl.value = hue.to_string();
    }
    // Evaluate the same body custom-property overrides as the authored input
    // handlers. Cascade, HSL and paint interpretation remain in css-gpui.
    let snapshot = |graph: &SceneSourceGraph| {
        let resolved = resolver::resolve_scene_at_viewport(graph, width, height).unwrap();
        let scene = extractor::extract_ir(&layout::compute_layout(&resolved), graph).unwrap();
        let find = |id| {
            let node: &css_gpui::HtmlNode = &graph.html_nodes[id];
            scene
                .nodes
                .iter()
                .find(|resolved| resolved.source.dom_path == node.dom_path)
                .unwrap()
        };
        let color = |id| paint::rgba(&find(id).typography.as_ref().unwrap().color.0).unwrap();
        let accents = source
            .ranges
            .map(|id| gpui::rgba(u32::from_be_bytes(color(id))));
        let rows = source
            .rows
            .iter()
            .map(|&id| {
                let style = &resolved
                    .nodes
                    .iter()
                    .find(|node| node.node.id == id)
                    .unwrap()
                    .style;
                Style {
                    color: color(id),
                    fill: find(id).paint.clone(),
                    timing: Style::timings(
                        &style.projection_properties,
                        style.decoration_projection_properties.get("after"),
                    ),
                }
            })
            .collect::<Vec<_>>();
        (scene, accents, rows)
    };
    let (scene, accents, base) = snapshot(&graph);
    for &id in &source.rows {
        let attributes = &mut graph.html_nodes[id].attributes;
        if let Some((_, classes)) = attributes.iter_mut().find(|(key, _)| key == "class") {
            classes.push_str(" neon-native-hover");
        } else {
            attributes.push(("class".to_owned(), "neon-native-hover".to_owned()));
        }
    }
    let (_, _, active) = snapshot(&graph);
    let rows = base
        .into_iter()
        .zip(active)
        .map(|(base, active)| [base, active])
        .collect();
    (scene, accents, rows)
}
