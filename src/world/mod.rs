//! Compile an authored HTML/CSS world into a runtime-neutral, versioned
//! css-world artifact for game-engine hosts (the separate css-bevy repository).
//!
//! The world is the subtree of one element (the world root). Each element in
//! that subtree becomes one object, in CSS paint order, with its untransformed
//! border box relative to the root, its own 2D transform as an affine matrix
//! in CSS y-down coordinates, its opacity and its paint. Paint is either a
//! direct solid fill or a per-object raster produced by the shared paint
//! sampler (a declaration-driven texture cache that keeps object identity).
//!
//! The bounded v1 subset is absolutely positioned boxes with explicit
//! geometry inside an absolutely positioned root, in a single stacking context with
//! `z-index: auto`. Everything the artifact cannot carry is returned as a
//! [`WorldLoss`] at its source location; nothing is dropped silently. Hosts
//! own the mapping into engine coordinates, simulation and presentation.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::{
    SceneSourceGraph, TraceSpan,
    layout::UsedBoxLayout,
    paint::{Background, rgba, rounded_coverage},
    resolver::{self, ResolvedNode},
};

pub const SCHEMA: &str = "css-world";
pub const SCHEMA_VERSION: u32 = 1;

/// CSS properties whose meaning a v1 world object carries.
const CARRIED: &[&str] = &[
    "position",
    "display",
    "box-sizing",
    "left",
    "top",
    "right",
    "bottom",
    "inset",
    "width",
    "height",
    "aspect-ratio",
    "background",
    "background-color",
    "background-image",
    "border-radius",
    "opacity",
    "transform",
    "transform-origin",
];

/// Properties that only affect inherited text, which v1 worlds do not draw.
const TEXT_ONLY: &[&str] = &["font-family", "font-size", "line-height", "color"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldArtifact {
    pub schema: &'static str,
    pub schema_version: u32,
    pub compiler: &'static str,
    pub world_root: String,
    /// The root's border box size in CSS pixels (the world artboard).
    pub artboard: [f64; 2],
    /// Objects in CSS paint order (back to front). Index 0 is the root.
    pub objects: Vec<WorldObject>,
    pub losses: Vec<WorldLoss>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldObject {
    /// HTML `id`, the stable identity hosts and bindings attach behavior to.
    pub id: Option<String>,
    pub tag: String,
    pub dom_path: String,
    pub source: SourceLocation,
    /// Index of the parent object, absent for the root.
    pub parent: Option<usize>,
    /// Untransformed border box relative to the world root's border origin.
    pub border_box: BoxGeometry,
    /// Border origin relative to the parent's border origin.
    pub local_offset: [f64; 2],
    /// The element's own transform, `[a, b, c, d, e, f]` in CSS `matrix()`
    /// order, mapping border-box-local y-down coordinates (origin at the
    /// border box's top-left) into the same frame. Identity when untransformed.
    pub transform: [f64; 6],
    pub opacity: f64,
    pub paint: ObjectPaint,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BoxGeometry {
    pub origin: [f64; 2],
    pub size: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SourceLocation {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ObjectPaint {
    None,
    /// Fill the whole border box with one unpremultiplied sRGB color.
    Solid {
        rgba: [u8; 4],
    },
    /// A texture covering the border box, rasterized at one texel per CSS
    /// pixel by the shared paint sampler, with rounded corners applied.
    Raster {
        texture: usize,
        technique: &'static str,
    },
}

/// Unpremultiplied sRGB texels, row-major from the top-left.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldTexture {
    pub object: usize,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<[u8; 4]>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct WorldLoss {
    pub source: SourceLocationKey,
    pub property: Option<String>,
    pub value: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct SourceLocationKey {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug)]
pub enum WorldError {
    Resolve(String),
    MissingRoot(String),
    DuplicateId(String),
    RootGeometry(String),
}

impl std::fmt::Display for WorldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Resolve(detail) => write!(f, "style resolution failed: {detail}"),
            Self::MissingRoot(id) => write!(f, "no element has id {id:?} for the world root"),
            Self::DuplicateId(id) => write!(f, "id {id:?} is used by more than one element"),
            Self::RootGeometry(detail) => write!(f, "world root geometry: {detail}"),
        }
    }
}

impl std::error::Error for WorldError {}

/// Compile the subtree of `root_id` at a fixed viewport into a world
/// artifact and its object textures.
pub fn compile_world(
    graph: &SceneSourceGraph,
    root_id: &str,
    viewport: [f64; 2],
) -> Result<(WorldArtifact, Vec<WorldTexture>), WorldError> {
    let resolved =
        resolver::resolve_scene_at_viewport(graph, viewport[0] as f32, viewport[1] as f32)
            .map_err(|error| WorldError::Resolve(format!("{error:?}")))?;
    let by_node: HashMap<usize, &ResolvedNode> = resolved
        .nodes
        .iter()
        .map(|node| (node.node.id, node))
        .collect();

    let mut seen = BTreeMap::new();
    for node in &resolved.nodes {
        if let Some(id) = html_id(node)
            && seen.insert(id.to_owned(), node.node.id).is_some()
        {
            return Err(WorldError::DuplicateId(id.to_owned()));
        }
    }
    let root = *seen
        .get(root_id)
        .ok_or_else(|| WorldError::MissingRoot(root_id.to_owned()))?;

    let mut layout = UsedBoxLayout::new(&resolved, viewport);
    let root_font_size = layout.root_font_size();
    let root_box = layout
        .border_box(root, None)
        .map_err(|error| {
            WorldError::RootGeometry(format!(
                "{error}; css-world v1 needs an absolutely positioned root with explicit insets and size"
            ))
        })?
        .ok_or_else(|| WorldError::RootGeometry("the root is not displayed".into()))?;

    let html_file = graph.html.path.display().to_string();
    let mut losses = rule_losses(graph);
    let mut objects: Vec<WorldObject> = Vec::new();
    let mut textures = Vec::new();
    let mut object_of: HashMap<usize, usize> = HashMap::new();

    // Document order is paint order for positioned boxes with z-index: auto
    // in one stacking context, which is the v1 subset.
    for node in resolved
        .nodes
        .iter()
        .filter(|node| node.node.id == root || descends_from(node.node.id, root, &by_node))
    {
        let element = node.node.id;
        let location = node_location(graph, node, &html_file);
        let loss = |message: &str, property: Option<&str>, value: Option<&str>| WorldLoss {
            source: location.key(),
            property: property.map(str::to_owned),
            value: value.map(str::to_owned),
            message: message.to_owned(),
        };
        let parent = node
            .node
            .parent_id
            .and_then(|id| object_of.get(&id).copied());
        if element != root && parent.is_none() {
            // An ancestor was skipped, so this subtree has no carrier.
            continue;
        }
        if element != root && node.style.position != "absolute" {
            losses.push(loss(
                "world objects must be absolutely positioned; skipped with its subtree",
                Some("position"),
                Some(&node.style.position),
            ));
            continue;
        }
        let used = match layout.border_box(element, None) {
            Ok(Some(used)) => used,
            Ok(None) => continue,
            Err(error) => {
                losses.push(loss(
                    &format!("no supported used box ({error}); skipped with its subtree"),
                    None,
                    None,
                ));
                continue;
            }
        };
        let css = &node.style.projection_properties;
        if let Some(z) = css.get("z-index").filter(|z| z.as_str() != "auto") {
            losses.push(loss(
                "z-index stacking is not carried by css-world v1; painted in document order",
                Some("z-index"),
                Some(z),
            ));
        }
        if node.style.border_width > 0.0 {
            losses.push(loss(
                "borders are not carried by css-world v1",
                Some("border-width"),
                None,
            ));
        }
        let transform = match crate::projection::local_affine_2d(
            css,
            used.size,
            node.style.used_box_style.font_size(),
            root_font_size,
            viewport,
        ) {
            Ok(matrix) => matrix,
            Err((property, value)) => {
                losses.push(loss(
                    "only 2D translate, rotate and scale transforms are carried; drawn untransformed",
                    Some(property),
                    Some(&value),
                ));
                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
            }
        };
        let opacity = match node.style.paint_effects.get("opacity") {
            None => 1.0,
            Some(value) => match parse_opacity(value) {
                Some(opacity) => opacity,
                None => {
                    losses.push(loss(
                        "unsupported opacity value; drawn opaque",
                        Some("opacity"),
                        Some(value),
                    ));
                    1.0
                }
            },
        };

        let index = objects.len();
        let paint = crate::extractor::map::to_paint(&node.style);
        let has_layers = ["background-image", "background"].iter().any(|property| {
            paint
                .effects
                .get(*property)
                .is_some_and(|value| value != "none")
        });
        let radius = paint.border_radius.unwrap_or(0.0);
        let object_paint = if !has_layers && radius == 0.0 {
            match paint
                .background_color
                .as_ref()
                .and_then(|color| rgba(&color.0))
            {
                Some(color) if color[3] > 0 => ObjectPaint::Solid { rgba: color },
                _ => ObjectPaint::None,
            }
        } else {
            match Background::new(&paint, |_| None, (0.0, 0.0)) {
                Ok(background) => {
                    let width = used.size[0].ceil().max(1.0) as u32;
                    let height = used.size[1].ceil().max(1.0) as u32;
                    let mut texels = background.rasterize(width, height);
                    if radius > 0.0 {
                        let (w, h) = (used.size[0] as f32, used.size[1] as f32);
                        for (i, texel) in texels.iter_mut().enumerate() {
                            let x = (i as u32 % width) as f32 + 0.5;
                            let y = (i as u32 / width) as f32 + 0.5;
                            let coverage = rounded_coverage(x, y, w, h, radius);
                            texel[3] = (f32::from(texel[3]) * coverage).round() as u8;
                        }
                    }
                    textures.push(WorldTexture {
                        object: index,
                        width,
                        height,
                        rgba: texels,
                    });
                    ObjectPaint::Raster {
                        texture: textures.len() - 1,
                        technique: "declaration-raster",
                    }
                }
                Err(detail) => {
                    losses.push(loss(
                        &format!("background not carried ({detail}); drawn without paint"),
                        Some("background-image"),
                        paint.effects.get("background-image").map(String::as_str),
                    ));
                    ObjectPaint::None
                }
            }
        };

        let origin = [
            used.origin[0] - root_box.origin[0],
            used.origin[1] - root_box.origin[1],
        ];
        let local_offset = match parent {
            Some(parent) => {
                let parent = objects[parent].border_box.origin;
                [origin[0] - parent[0], origin[1] - parent[1]]
            }
            None => [0.0, 0.0],
        };
        object_of.insert(element, index);
        objects.push(WorldObject {
            id: html_id(node).map(str::to_owned),
            tag: node.node.name.clone().unwrap_or_default(),
            dom_path: node.node.dom_path.clone(),
            source: location,
            parent,
            border_box: BoxGeometry {
                origin,
                size: used.size,
            },
            local_offset,
            transform,
            opacity,
            paint: object_paint,
        });
    }
    losses.sort();
    losses.dedup();
    Ok((
        WorldArtifact {
            schema: SCHEMA,
            schema_version: SCHEMA_VERSION,
            compiler: concat!("css-gpui ", env!("CARGO_PKG_VERSION")),
            world_root: root_id.to_owned(),
            artboard: root_box.size,
            objects,
            losses,
        },
        textures,
    ))
}

fn html_id(node: &ResolvedNode) -> Option<&str> {
    node.node
        .attributes
        .iter()
        .find(|(name, _)| name == "id")
        .map(|(_, value)| value.as_str())
}

fn descends_from(mut id: usize, ancestor: usize, nodes: &HashMap<usize, &ResolvedNode>) -> bool {
    while let Some(parent) = nodes.get(&id).and_then(|node| node.node.parent_id) {
        if parent == ancestor {
            return true;
        }
        id = parent;
    }
    false
}

fn node_location(graph: &SceneSourceGraph, node: &ResolvedNode, file: &str) -> SourceLocation {
    let (line, column) = node
        .node
        .start_tag_range
        .as_ref()
        .map(|range| {
            let span = TraceSpan::from_offsets(&graph.html.contents, range.start, range.end);
            (span.line, span.column)
        })
        .unwrap_or((0, 0));
    SourceLocation {
        file: file.to_owned(),
        line,
        column,
    }
}

impl SourceLocation {
    fn key(&self) -> SourceLocationKey {
        SourceLocationKey {
            file: self.file.clone(),
            line: self.line,
            column: self.column,
        }
    }
}

/// Every authored declaration outside the carried subset is a source loss
/// at its own span, whether or not it matches a world element.
fn rule_losses(graph: &SceneSourceGraph) -> Vec<WorldLoss> {
    let file = graph.css.path.display().to_string();
    graph
        .css_rules
        .iter()
        .flat_map(|rule| rule.declarations.iter())
        .filter(|declaration| {
            let property = declaration.property.as_str();
            !(CARRIED.contains(&property)
                || TEXT_ONLY.contains(&property)
                || property.starts_with("--")
                || property.starts_with("margin")
                || property.starts_with("padding"))
        })
        .map(|declaration| WorldLoss {
            source: SourceLocationKey {
                file: file.clone(),
                line: declaration.span.line,
                column: declaration.span.column,
            },
            property: Some(declaration.property.clone()),
            value: Some(declaration.value.clone()),
            message: "not carried by css-world v1".to_owned(),
        })
        .collect()
}

fn parse_opacity(value: &str) -> Option<f64> {
    let value = value.trim();
    let number = match value.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f64>().ok()? / 100.0,
        None => value.parse::<f64>().ok()?,
    };
    number.is_finite().then(|| number.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests;
