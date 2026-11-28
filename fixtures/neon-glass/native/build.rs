use std::{env, fs, path::PathBuf};

use css_gpui::{
    HtmlNode, SceneSourceGraph, diagnostics, extractor,
    ir::{Color, IrNode, NodeKind, Position, SceneIr},
    layout, resolver,
    target::gpui::GpuiTarget,
};
use serde_json::Value;

#[path = "build_support/fonts.rs"]
mod fonts;
#[path = "build_support/footer.rs"]
mod footer;

const PEN: &str = include_str!("../source.html");

fn main() {
    println!("cargo:rerun-if-env-changed=NEON_GLASS_ASSETS");
    println!("cargo:rerun-if-changed=../source.html");
    let assets = PathBuf::from(
        env::var_os("NEON_GLASS_ASSETS")
            .expect("set NEON_GLASS_ASSETS to the verified asset directory"),
    );
    let css_path = assets.join("linked.css");
    println!("cargo:rerun-if-changed={}", css_path.display());
    let linked = fs::read_to_string(css_path).expect("read linked authored stylesheets");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let live = env::var_os("CARGO_FEATURE_INTERACTIVE").is_some();
    let fonts = fonts::Fonts::load(&assets, &output);
    if live {
        fs::write(output.join("linked.css"), &linked).unwrap();
        for file in ["abstract-light.jpg", "noise-base.png"] {
            let source = assets.join(file);
            println!("cargo:rerun-if-changed={}", source.display());
            fs::copy(source, output.join(file)).expect("missing verified image asset");
        }
    }
    for (width, height) in [(1100, 760), (390, 844)] {
        let compile = || {
            let graph = SceneSourceGraph::from_strings_at_viewport_size(
                "neon-glass",
                PEN,
                &linked,
                width as f32,
                height as f32,
            )
            .unwrap();
            let losses = diagnostics::analyze(&graph);
            assert!(
                losses
                    .iter()
                    .any(|loss| loss.property.as_deref() == Some("backdrop-filter")
                        && graph.css_rules[loss.rule_id].document_id == graph.html.id)
            );
            let resolved =
                resolver::resolve_scene_at_viewport(&graph, width as f32, height as f32).unwrap();
            let scene = extractor::extract_ir(&layout::compute_layout(&resolved), &graph).unwrap();
            (scene, graph, resolved)
        };

        let (scene, graph, resolved) = compile();
        fs::write(
            output.join(format!("scene-{width}.json")),
            scene.to_json().unwrap(),
        )
        .unwrap();
        let target = GpuiTarget;
        let mut rust = target.emit_with_debug_bounds(&scene).artifact;
        assert_eq!(rust, target.emit_with_debug_bounds(&compile().0).artifact);
        assert_eq!(
            scene
                .nodes
                .iter()
                .filter(|node| matches!(node.kind, css_gpui::ir::NodeKind::Svg(_)))
                .count(),
            8
        );
        let menu = graph
            .html_nodes
            .iter()
            .find(|node| attr(node, "id") == Some("menu"))
            .unwrap();
        let descendants: Vec<_> = graph
            .html_nodes
            .iter()
            .filter(|node| {
                node.dom_path
                    .strip_prefix(&menu.dom_path)
                    .is_some_and(|suffix| suffix.starts_with('/'))
            })
            .collect();
        let by_class = |name| {
            descendants
                .iter()
                .copied()
                .find(|node| {
                    attr(node, "class").is_some_and(|classes| {
                        classes.split_ascii_whitespace().any(|class| class == name)
                    })
                })
                .unwrap()
        };
        let by_tag = |tag| {
            descendants
                .iter()
                .copied()
                .filter(move |node| node.name.as_deref() == Some(tag))
        };
        let footer = graph
            .html_nodes
            .iter()
            .find(|node| node.name.as_deref() == Some("footer"))
            .unwrap();
        let app = graph
            .html_nodes
            .iter()
            .find(|node| attr(node, "id") == Some("app"))
            .unwrap();
        let ir = |node: &HtmlNode| find_ir(&scene, node);
        let bounds = layout::measure_flow(
            &scene,
            &resolved,
            &graph,
            &[&ir(menu).id, &ir(app).id],
            [width as f32, height as f32],
            |style, italic, text| fonts.measure(style, italic, text),
        )
        .unwrap();
        let boxes = [
            ("menu", menu),
            ("content", by_class("inner")),
            ("search", by_class("search")),
            ("searchInput", by_tag("input").next().unwrap()),
            ("firstRow", by_tag("li").next().unwrap()),
            ("lastRow", by_tag("li").last().unwrap()),
            ("separator", by_tag("hr").next().unwrap()),
            ("footer", footer),
        ];
        let rows = by_tag("li")
            .map(|node| {
                let row = ir(node);
                let label = scene
                    .nodes
                    .iter()
                    .find(|node| {
                        node.parent_id.as_deref() == Some(row.id.as_str())
                            && node.kind == NodeKind::Text
                    })
                    .and_then(|node| node.text_content.as_deref())
                    .unwrap();
                serde_json::json!({ "label": label, "bounds": bounds[&row.id] })
            })
            .collect::<Vec<_>>();
        let geometry = serde_json::json!({
            "width": width,
            "height": height,
            "boxes": boxes.iter().map(|(name, node)| (*name, bounds[&ir(node).id])).collect::<std::collections::BTreeMap<_, _>>(),
            "rows": rows,
            "footer": footer::describe(ir(footer), &scene, &resolved, &bounds),
        });
        fs::write(
            output.join(format!("source-bounds-{width}.json")),
            serde_json::to_vec_pretty(&geometry).unwrap(),
        )
        .unwrap();
        rust.push_str(&format!(
            "
const VIEWPORT: (f32, f32) = ({width}.0, {height}.0);
"
        ));
        rust.push_str(
            "const SOURCE_BOUNDS: &[(&str, &str, [f32; 4])] = &[
",
        );
        for (name, node) in boxes.into_iter().filter(|(name, _)| *name != "footer") {
            let id = &ir(node).id;
            let bounds = bounds[id];
            rust.push_str(&format!(
                "    ({name:?}, {id:?}, {bounds:?}),
"
            ));
        }
        rust.push_str(
            "];
",
        );
        fs::write(output.join(format!("viewport-{width}.rs")), rust).unwrap();
        if live {
            build_live(&output, width, height, &scene, &graph, &geometry, menu);
        }
    }
}

fn find_ir<'a>(scene: &'a SceneIr, node: &HtmlNode) -> &'a IrNode {
    scene
        .nodes
        .iter()
        .find(|ir| ir.source.dom_path == node.dom_path)
        .unwrap()
}

fn attr<'a>(node: &'a HtmlNode, name: &str) -> Option<&'a str> {
    node.attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn build_live(
    output: &std::path::Path,
    width: u64,
    height: u64,
    scene: &SceneIr,
    graph: &SceneSourceGraph,
    case: &Value,
    menu: &HtmlNode,
) {
    let node = scene
        .nodes
        .iter()
        .find(|node| node.source.dom_path == menu.dom_path)
        .unwrap();
    let inside = |path: &str| {
        path == menu.dom_path
            || path
                .strip_prefix(&menu.dom_path)
                .is_some_and(|part| part.starts_with('/'))
    };
    let mut stage = scene.clone();
    stage.nodes.retain(|node| !inside(&node.source.dom_path));
    let app = graph
        .html_nodes
        .iter()
        .find(|node| attr(node, "id") == Some("app"))
        .unwrap();
    let app_layout = &mut stage
        .nodes
        .iter_mut()
        .find(|node| node.source.dom_path == app.dom_path)
        .unwrap()
        .layout;
    // The standalone stage is compiled for this viewport. GPUI's grid adds
    // padding to stretched auto rows when only a minimum height is supplied.
    app_layout.height = app_layout.height.or(app_layout.min_height);
    // GPUI 0.2.2's DirectWrite lookup asks for normal stretch. The stage's
    // condensed face has a condensed width class and cannot satisfy that lookup.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for node in &mut stage.nodes {
            if let Some(typography) = &mut node.typography {
                for family in &mut typography.font_family {
                    if family == "Asap Condensed" {
                        "Asap".clone_into(family);
                    }
                }
            }
        }
    }
    let mut overlay = scene.clone();
    overlay.nodes.retain(|node| inside(&node.source.dom_path));
    let panel = overlay.nodes.first_mut().unwrap();
    panel.layout.position = Position::Static;
    panel.layout.top = None;
    panel.layout.left = None;
    if let Some(border) = &mut panel.paint.border {
        border.color = Color("#0000".to_owned());
    }

    let mut row_ids = Vec::new();
    let mut hover_colors = Vec::new();
    let rows: Vec<_> = graph
        .html_nodes
        .iter()
        .filter(|node| node.name.as_deref() == Some("li") && inside(&node.dom_path))
        .collect();
    assert_eq!(rows.len(), case["rows"].as_array().unwrap().len());
    let initial_selection = rows.iter().position(|row| {
        attr(row, "class").is_some_and(|class| {
            class
                .split_ascii_whitespace()
                .any(|class| class == "selected")
        })
    });
    for row in rows {
        let mut hovered = graph.clone();
        for rule in &mut hovered.css_rules {
            for selector in &mut rule.selectors {
                *selector = selector.replace(":hover", ".neon-native-hover");
            }
        }
        let attributes = &mut hovered.html_nodes[row.id].attributes;
        if let Some((_, classes)) = attributes.iter_mut().find(|(name, _)| name == "class") {
            classes.push_str(" neon-native-hover");
        } else {
            attributes.push(("class".to_owned(), "neon-native-hover".to_owned()));
        }
        let resolved =
            resolver::resolve_scene_at_viewport(&hovered, width as f32, height as f32).unwrap();
        let hovered = extractor::extract_ir(&layout::compute_layout(&resolved), &hovered).unwrap();
        let hovered = hovered
            .nodes
            .iter()
            .find(|node| node.source.dom_path == row.dom_path)
            .unwrap();
        let id = scene
            .nodes
            .iter()
            .find(|node| node.source.dom_path == row.dom_path)
            .unwrap()
            .id
            .clone();
        let color = hovered.typography.as_ref().unwrap().color.clone();
        hover_colors.push((id.clone(), color));
        row_ids.push(id);
    }

    let target = GpuiTarget;
    let footer = graph
        .html_nodes
        .iter()
        .find(|node| node.name.as_deref() == Some("footer"))
        .unwrap();
    let footer_id = &stage
        .nodes
        .iter()
        .find(|node| node.source.dom_path == footer.dom_path)
        .unwrap()
        .id
        .clone();
    // Native input binds the footer controls to the palette. Their border
    // boxes are resolved by the same source layout pass as the overlay.
    stage.nodes.retain(|node| {
        let path = &node.source.dom_path;
        path != &footer.dom_path
            && !path
                .strip_prefix(&footer.dom_path)
                .is_some_and(|part| part.starts_with('/'))
    });
    let main_styles = graph
        .css_rules
        .iter()
        .flat_map(|rule| rule.declarations.iter().map(move |decl| (rule, decl)));
    let property = |name| {
        main_styles
            .clone()
            .find(|(rule, declaration)| rule.selectors == ["#menu"] && declaration.property == name)
            .map(|(_, value)| value.value.as_str())
            .unwrap()
    };
    let properties: Vec<_> = property("transition-property")
        .split(',')
        .map(str::trim)
        .collect();
    let ms = |name, index| {
        let value = property(name).split(',').nth(index).unwrap().trim();
        if let Some(value) = value.strip_suffix("ms") {
            value.parse::<f64>().unwrap()
        } else {
            value.strip_suffix('s').unwrap().parse::<f64>().unwrap() * 1000.0
        }
    };
    let fade = ms(
        "transition-duration",
        properties
            .iter()
            .position(|property| *property == "opacity")
            .unwrap(),
    );
    let hide = ms(
        "transition-delay",
        properties
            .iter()
            .position(|property| *property == "visibility")
            .unwrap(),
    );
    let ease = graph
        .css_rules
        .iter()
        .flat_map(|rule| &rule.declarations)
        .find(|decl| decl.property == "--ease")
        .unwrap()
        .value
        .strip_prefix("cubic-bezier(")
        .unwrap()
        .strip_suffix(')')
        .unwrap()
        .split(',')
        .map(|part| part.trim().parse::<f32>().unwrap())
        .collect::<Vec<_>>();
    let metadata = serde_json::json!({
        "geometry": case,
        "menuId": node.id,
        "footerId": footer_id,
        "rowIds": row_ids,
        "initialSelection": initial_selection,
        "fadeMs": fade,
        "hideMs": hide,
        "ease": ease,
    });
    fs::write(
        output.join(format!("live-{width}.json")),
        serde_json::to_vec(&metadata).unwrap(),
    )
    .unwrap();
    fs::write(
        output.join(format!("stage-{width}.rs")),
        target.emit_with_debug_bounds(&stage).artifact,
    )
    .unwrap();
    fs::write(
        output.join(format!("overlay-{width}.rs")),
        target
            .emit_with_hover_colors(&overlay, &hover_colors)
            .artifact,
    )
    .unwrap();
}
