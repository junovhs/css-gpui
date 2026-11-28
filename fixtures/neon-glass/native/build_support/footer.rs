use std::collections::HashMap;

use css_gpui::{
    HtmlNode,
    ir::{IrNode, LineHeight, NodeKind, SceneIr},
    layout::FlowBounds,
    paint,
    resolver::{ResolvedNode, ResolvedScene},
};
use serde_json::{Value, json};

pub fn describe(
    footer: &IrNode,
    scene: &SceneIr,
    resolved: &ResolvedScene,
    bounds: &HashMap<String, FlowBounds>,
) -> Value {
    let html = |node: &IrNode| {
        resolved
            .nodes
            .iter()
            .find(|source| source.node.dom_path == node.source.dom_path)
            .unwrap()
    };
    let heading = children(scene, footer)
        .find(|node| html(node).node.name.as_deref() == Some("h2"))
        .unwrap();
    let label = children(scene, heading)
        .find(|node| node.kind == NodeKind::Text)
        .unwrap();
    let button = children(scene, heading)
        .find(|node| {
            node.kind == NodeKind::Control && html(node).node.name.as_deref() == Some("button")
        })
        .unwrap();
    let button_source = html(button);
    let label_info = |node: &IrNode, text: &IrNode, source: &ResolvedNode| {
        let typography = node.typography.as_ref().unwrap();
        json!({
            "text": text.text_content.as_deref().unwrap(),
            "bounds": bounds[&node.id],
            "typography": {
                "font": typography.font_family[0],
                "size": typography.font_size,
                "weight": typography.font_weight,
                "italic": matches!(source.style.font_style.as_deref(), Some("italic" | "oblique")),
                "lineHeight": match typography.line_height {
                    LineHeight::Length { value } => value,
                    _ => typography.font_size,
                },
                "color": color(&typography.color.0),
            },
        })
    };
    let mut button_info = label_info(
        button,
        children(scene, button).next().unwrap(),
        button_source,
    );
    button_info["background"] = json!(color(&button.paint.background_color.as_ref().unwrap().0));
    let focus = button
        .paint
        .interaction
        .as_ref()
        .and_then(|interaction| interaction.focus.border_color.as_ref())
        .or_else(|| button.paint.border.as_ref().map(|border| &border.color));
    button_info["focusColor"] = json!(focus.map_or([0; 4], |color_value| color(&color_value.0)));
    button_info["radius"] = json!(button_source.style.border_radius);
    button_info["borderWidth"] = json!(button_source.style.border_width);

    let ranges: Vec<_> = children(scene, footer).filter_map(|node| {
        let source = html(node);
        let thumb = source.style.range_thumb.as_ref()?;
        let number = |name, default| attr(&source.node, name).map_or(default, |value| value.parse::<i32>().unwrap());
        let min = number("min", 0);
        let max = number("max", 100);
        Some(json!({
            "bounds": bounds[&node.id],
            "min": min,
            "max": max,
            "step": number("step", 1),
            "value": number("value", (min + max) / 2),
            "padding": [node.layout.padding.left, node.layout.padding.right],
            "thumb": thumb.width.expect("authored range thumb width"),
            "thumbColor": color(&thumb.background_color.as_ref().expect("authored thumb paint").0),
            "trackColor": color(&node.paint.background_color.as_ref().unwrap().0),
        }))
    }).collect();
    assert_eq!(ranges.len(), 2, "Neon's palette binds two authored ranges");

    json!({
        "label": label_info(label, label, html(heading)),
        "button": button_info,
        "ranges": ranges,
    })
}

fn children<'a>(scene: &'a SceneIr, parent: &'a IrNode) -> impl Iterator<Item = &'a IrNode> {
    scene
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == Some(parent.id.as_str()))
}

fn color(value: &str) -> [u8; 4] {
    paint::rgba(value).unwrap_or_else(|| panic!("unsupported footer color {value}"))
}

fn attr<'a>(node: &'a HtmlNode, name: &str) -> Option<&'a str> {
    node.attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}
