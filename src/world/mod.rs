//! Compile an authored HTML/CSS world into a runtime-neutral, versioned
//! css-world artifact for game-engine hosts (the separate css-bevy repository).
//!
//! The world is the subtree of one element (the world root). Each element in
//! that subtree becomes one object with its untransformed border box relative
//! to the root, its own 2D transform as an affine matrix in CSS y-down
//! coordinates, its opacity, its CSS stacking-context paint order, its lowering
//! technique (`direct-sprite`, `declaration-raster`, or `none`), and its paint.
//!
//! Everything the artifact cannot carry is returned as a [`WorldLoss`] at its
//! source location; nothing is dropped silently. Hosts own the mapping into
//! engine coordinates, simulation and presentation.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

use serde::Serialize;

use crate::{
    SceneSourceGraph, TraceSpan,
    layout::UsedBoxLayout,
    paint::{Gradient, layers, rgba},
    projection::{
        PlanarTransformOp, compose_planar_affine, parse_planar_transform_ops,
        parse_standalone_rotate, parse_standalone_scale, parse_standalone_translate,
        parse_transform_origin_2d,
    },
    resolver::{
        self, ResolvedNode,
        values::{LengthContext, value_parts},
    },
    source_graph::{ParsedKeyframesRule, is_keyframes_selector, parse_keyframes_rules},
    transition::{EASE, parse_duration_seconds, parse_easing_curve},
};

pub const SCHEMA: &str = "css-world";
pub const SCHEMA_VERSION: u32 = 3;

/// CSS properties whose meaning a v3 world object carries.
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
    "background-position",
    "background-size",
    "background-repeat",
    "border-radius",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "opacity",
    "z-index",
    "transform",
    "transform-origin",
    "translate",
    "rotate",
    "scale",
    "animation",
    "animation-name",
    "animation-duration",
    "animation-timing-function",
    "animation-delay",
    "animation-iteration-count",
    "animation-direction",
    "animation-fill-mode",
    "animation-play-state",
];

/// Properties that only affect inherited text, which v3 worlds do not draw.
const TEXT_ONLY: &[&str] = &["font-family", "font-size", "line-height", "color"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldArtifact {
    pub schema: &'static str,
    pub schema_version: u32,
    pub compiler: &'static str,
    pub world_root: String,
    /// The root's border box size in CSS pixels (the world artboard).
    pub artboard: [f64; 2],
    /// Confined local image assets referenced by `ObjectPaint::Sprite`.
    pub assets: Vec<WorldAsset>,
    /// Objects ordered parent-before-child and sorted by CSS paint order when
    /// tree hierarchy permits; `paint_order` always gives the exact back-to-front
    /// CSS stacking order. Index 0 is the root.
    pub objects: Vec<WorldObject>,
    pub losses: Vec<WorldLoss>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorldAsset {
    /// Normalized world-relative path inside the asset root (e.g. `"assets/palm.png"`).
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PaintTechnique {
    None,
    DirectSprite,
    DeclarationRaster,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldObject {
    /// HTML `id`, the stable identity hosts and bindings attach behavior to.
    pub id: Option<String>,
    pub tag: String,
    pub dom_path: String,
    pub source: SourceLocation,
    /// Index of the parent object, absent for the root. Always precedes this object.
    pub parent: Option<usize>,
    /// Resolved CSS `z-index` (`None` when `auto`).
    pub z_index: Option<i32>,
    /// Back-to-front CSS paint rank (`0..objects.len()`).
    pub paint_order: usize,
    /// Untransformed border box relative to the world root's border origin.
    pub border_box: BoxGeometry,
    /// Border origin relative to the parent's border origin.
    pub local_offset: [f64; 2],
    /// The element's own transform, `[a, b, c, d, e, f]` in CSS `matrix()`
    /// order, mapping border-box-local y-down coordinates (origin at the
    /// border box's top-left) into the same frame. Identity when untransformed.
    pub transform: [f64; 6],
    /// Resolved CSS `transform-origin` in border-box-local CSS pixels.
    pub transform_origin: [f64; 2],
    /// Uncomposed static transform layers when the object carries transform animations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_transform: Option<StaticTransform>,
    pub opacity: f64,
    pub technique: PaintTechnique,
    pub paint: ObjectPaint,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animations: Vec<WorldAnimation>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StaticTransform {
    pub translate: [f64; 2],
    pub rotate_rad: f64,
    pub scale: [f64; 2],
    pub transform: Vec<TransformOp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnimationIterationCount {
    Finite { count: f64 },
    Infinite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationDirection {
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationFillMode {
    None,
    Forwards,
    Backwards,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationPlayState {
    Running,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TransformOp {
    Translate { value: [f64; 2] },
    Rotate { angle_rad: f64 },
    Scale { value: [f64; 2] },
    Matrix { matrix: [f64; 6] },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TransformKeyframe {
    pub offset: f64,
    pub easing: [f64; 4],
    pub ops: Vec<TransformOp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Vec2Keyframe {
    pub offset: f64,
    pub easing: [f64; 4],
    pub value: [f64; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ScalarKeyframe {
    pub offset: f64,
    pub easing: [f64; 4],
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldAnimation {
    pub name: String,
    pub duration_s: f64,
    pub delay_s: f64,
    pub iteration_count: AnimationIterationCount,
    pub direction: AnimationDirection,
    pub fill_mode: AnimationFillMode,
    pub play_state: AnimationPlayState,
    pub default_timing: [f64; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform: Option<Vec<TransformKeyframe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate: Option<Vec<Vec2Keyframe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotate: Option<Vec<ScalarKeyframe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Vec<Vec2Keyframe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<Vec<ScalarKeyframe>>,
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
    Solid { rgba: [u8; 4] },
    /// Draw a confined local image asset directly across the border box.
    Sprite { asset: usize },
    /// A declaration-driven texture covering the border box, rasterized at
    /// one texel per CSS pixel with rounded corners and layered paint applied.
    Raster { texture: usize },
}

/// Unpremultiplied sRGB texels, row-major from the top-left.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldTexture {
    pub object: usize,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<[u8; 4]>,
}

/// Decoded local image pixels and content hash supplied by the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldImageData {
    pub width: u32,
    pub height: u32,
    /// Unpremultiplied sRGB RGBA texels, row-major from top-left.
    pub rgba: Vec<[u8; 4]>,
    pub sha256: String,
}

/// Host callback for loading validated, asset-root-confined image files
/// without putting filesystem or PNG decoder dependencies in `css-gpui`.
pub trait WorldAssetLoader {
    fn load_image(&mut self, confined_relative_path: &str) -> Result<WorldImageData, String>;
}

struct NoAssets;

impl WorldAssetLoader for NoAssets {
    fn load_image(&mut self, confined_relative_path: &str) -> Result<WorldImageData, String> {
        Err(format!("no asset loader configured for {confined_relative_path}"))
    }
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

/// Validate and normalize a local image URL so it stays confined inside
/// `asset_root` (relative to the world directory, e.g. `"assets"`).
pub fn confine_asset_path(raw_url: &str, asset_root: &str) -> Result<String, String> {
    let url = raw_url.trim();
    if url.is_empty() {
        return Err("empty image URL".into());
    }
    if url.contains('\\') || url.contains('?') || url.contains('#') {
        return Err(format!("unsupported characters in local asset path {url:?}"));
    }
    if url.contains(':') {
        return Err(format!("external or scheme image URLs are not carried: {url:?}"));
    }
    if url.starts_with('/') {
        return Err(format!("absolute image path escapes world asset root: {url:?}"));
    }
    let url_segments = normalize_relative_segments(url)
        .ok_or_else(|| format!("asset path {url:?} escapes world asset root"))?;
    if url_segments.is_empty() {
        return Err(format!("invalid empty asset path {url:?}"));
    }
    let root_trimmed = asset_root.trim().trim_matches('/');
    let root_segments = if root_trimmed.is_empty() || root_trimmed == "." {
        Vec::new()
    } else {
        if root_trimmed.contains('\\') || root_trimmed.contains(':') {
            return Err(format!("invalid asset root {asset_root:?}"));
        }
        normalize_relative_segments(root_trimmed)
            .ok_or_else(|| format!("asset root {asset_root:?} escapes world directory"))?
    };
    if !root_segments.is_empty()
        && (!url_segments.starts_with(&root_segments) || url_segments.len() == root_segments.len())
    {
        return Err(format!(
            "asset path {url:?} is outside the world's asset root {asset_root:?}"
        ));
    }
    Ok(url_segments.join("/"))
}

fn normalize_relative_segments(path: &str) -> Option<Vec<&str>> {
    let mut out = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {
                if path.contains("//") || path.ends_with('/') {
                    return None;
                }
            }
            ".." => return None,
            part => out.push(part),
        }
    }
    Some(out)
}

/// Compile the subtree of `root_id` at a fixed viewport without external image assets.
pub fn compile_world(
    graph: &SceneSourceGraph,
    root_id: &str,
    viewport: [f64; 2],
) -> Result<(WorldArtifact, Vec<WorldTexture>), WorldError> {
    let mut none = NoAssets;
    compile_world_with_assets(graph, root_id, viewport, "assets", &mut none)
}

/// Compile the subtree of `root_id` at a fixed viewport, loading local
/// transparent image assets confined to `asset_root` via `loader`.
pub fn compile_world_with_assets(
    graph: &SceneSourceGraph,
    root_id: &str,
    viewport: [f64; 2],
    asset_root: &str,
    loader: &mut dyn WorldAssetLoader,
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
        .root_border_box(root)
        .map_err(|error| {
            WorldError::RootGeometry(format!(
                "{error}; css-world requires a positioned or sized world root with explicit width and height"
            ))
        })?
        .ok_or_else(|| WorldError::RootGeometry("the root is not displayed".into()))?;

    let html_file = graph.html.path.display().to_string();
    let css_file = graph.css.path.display().to_string();
    let mut losses = rule_losses(graph);
    let keyframes_table = compile_keyframes_table(
        graph,
        &html_file,
        &css_file,
        root_font_size,
        viewport,
        &mut losses,
    );
    let mut referenced_keyframes: BTreeSet<String> = BTreeSet::new();
    let mut assets = AssetCache::new(asset_root, loader);
    let mut raw_objects: Vec<RawObject> = Vec::new();
    let mut raw_textures: Vec<RawTexture> = Vec::new();
    let mut raw_of: HashMap<usize, usize> = HashMap::new();

    for node in resolved
        .nodes
        .iter()
        .filter(|node| node.node.id == root || descends_from(node.node.id, root, &by_node))
    {
        let element = node.node.id;
        let html_loc = node_location(graph, node, &html_file);
        let prop_loc = |property: &str| property_location(graph, node, property, &html_file, &html_loc);
        let parent_raw = node
            .node
            .parent_id
            .and_then(|id| raw_of.get(&id).copied());
        if element != root && parent_raw.is_none() {
            continue;
        }
        if element != root && node.style.position != "absolute" {
            losses.push(WorldLoss {
                source: html_loc.key(),
                property: Some("position".into()),
                value: Some(node.style.position.clone()),
                message: "world objects must be absolutely positioned; skipped with its subtree"
                    .into(),
            });
            continue;
        }

        let is_img = node.node.name.as_deref() == Some("img");
        let img_asset = if is_img {
            match attr(node, "src") {
                None | Some("") => {
                    losses.push(WorldLoss {
                        source: html_loc.key(),
                        property: Some("src".into()),
                        value: None,
                        message: "img element is missing a src attribute; drawn without paint"
                            .into(),
                    });
                    None
                }
                Some(raw_src) => match assets.resolve(raw_src) {
                    Ok(id) => Some(id),
                    Err(reason) => {
                        losses.push(WorldLoss {
                            source: html_loc.key(),
                            property: Some("src".into()),
                            value: Some(raw_src.to_owned()),
                            message: format!("image asset not carried ({reason})"),
                        });
                        None
                    }
                },
            }
        } else {
            None
        };

        let used_opt = if element == root {
            layout.root_border_box(element)
        } else if let Some(asset_id) = img_asset {
            let intrinsic = assets.intrinsic(asset_id);
            layout.replaced_absolute_border_box(element, intrinsic)
        } else {
            layout.border_box(element, None)
        };
        let used = match used_opt {
            Ok(Some(used)) => used,
            Ok(None) => continue,
            Err(error) => {
                losses.push(WorldLoss {
                    source: html_loc.key(),
                    property: None,
                    value: None,
                    message: format!("no supported used box ({error}); skipped with its subtree"),
                });
                continue;
            }
        };

        let css = &node.style.projection_properties;
        let z_index = match css.get("z-index").map(String::as_str) {
            None | Some("auto") => None,
            Some(raw) => match raw.trim().parse::<i32>() {
                Ok(z) => Some(z),
                Err(_) => {
                    losses.push(WorldLoss {
                        source: prop_loc("z-index"),
                        property: Some("z-index".into()),
                        value: Some(raw.to_owned()),
                        message: "z-index must be an integer or auto; treated as auto".into(),
                    });
                    None
                }
            },
        };
        if node.style.border_width > 0.0 {
            losses.push(WorldLoss {
                source: html_loc.key(),
                property: Some("border-width".into()),
                value: None,
                message: "borders are not carried by css-world v3".into(),
            });
        }
        let lengths = LengthContext {
            em: node.style.used_box_style.font_size(),
            rem: root_font_size,
            viewport: Some((viewport[0] as f32, viewport[1] as f32)),
            percent: None,
        };
        let origin_raw = css.get("transform-origin").map_or("50% 50%", String::as_str);
        let transform_origin = match parse_transform_origin_2d(origin_raw, used.size, lengths) {
            Some(origin) => origin,
            None => {
                losses.push(WorldLoss {
                    source: prop_loc("transform-origin"),
                    property: Some("transform-origin".into()),
                    value: Some(origin_raw.to_owned()),
                    message: "unsupported transform-origin value; using 50% 50%".into(),
                });
                [used.size[0] * 0.5, used.size[1] * 0.5]
            }
        };
        let static_translate = match css.get("translate") {
            None => [0.0, 0.0],
            Some(raw) => match parse_standalone_translate(raw, used.size, lengths) {
                Some(val) => val,
                None => {
                    losses.push(WorldLoss {
                        source: prop_loc("translate"),
                        property: Some("translate".into()),
                        value: Some(raw.clone()),
                        message: "only 2D translate values are carried; treated as none".into(),
                    });
                    [0.0, 0.0]
                }
            },
        };
        let static_rotate = match css.get("rotate") {
            None => 0.0,
            Some(raw) => match parse_standalone_rotate(raw) {
                Some(val) => val,
                None => {
                    losses.push(WorldLoss {
                        source: prop_loc("rotate"),
                        property: Some("rotate".into()),
                        value: Some(raw.clone()),
                        message: "only 2D rotate values are carried; treated as none".into(),
                    });
                    0.0
                }
            },
        };
        let static_scale = match css.get("scale") {
            None => [1.0, 1.0],
            Some(raw) => match parse_standalone_scale(raw) {
                Some(val) => val,
                None => {
                    losses.push(WorldLoss {
                        source: prop_loc("scale"),
                        property: Some("scale".into()),
                        value: Some(raw.clone()),
                        message: "only 2D scale values are carried; treated as none".into(),
                    });
                    [1.0, 1.0]
                }
            },
        };
        let static_planar_ops = match css.get("transform") {
            None => Vec::new(),
            Some(raw) => match parse_planar_transform_ops(raw, used.size, lengths) {
                Some(ops) => ops,
                None => {
                    losses.push(WorldLoss {
                        source: prop_loc("transform"),
                        property: Some("transform".into()),
                        value: Some(raw.clone()),
                        message: "only 2D translate, rotate, scale and matrix transforms are carried; drawn untransformed".into(),
                    });
                    Vec::new()
                }
            },
        };
        let transform = compose_planar_affine(
            transform_origin,
            static_translate,
            static_rotate,
            static_scale,
            &static_planar_ops,
        );
        let static_transform_ops: Vec<TransformOp> = static_planar_ops
            .iter()
            .copied()
            .map(TransformOp::from_planar)
            .collect();
        let has_transform = css.get("transform").is_some_and(|v| v.trim() != "none")
            || css.get("translate").is_some_and(|v| v.trim() != "none")
            || css.get("rotate").is_some_and(|v| v.trim() != "none")
            || css.get("scale").is_some_and(|v| v.trim() != "none");
        let opacity = match node.style.paint_effects.get("opacity") {
            None => 1.0,
            Some(value) => match parse_opacity(value) {
                Some(opacity) => opacity,
                None => {
                    losses.push(WorldLoss {
                        source: prop_loc("opacity"),
                        property: Some("opacity".into()),
                        value: Some(value.to_owned()),
                        message: "unsupported opacity value; drawn opaque".into(),
                    });
                    1.0
                }
            },
        };
        let animations = build_object_animations(
            css,
            &prop_loc,
            &keyframes_table,
            &mut referenced_keyframes,
            used.size,
            lengths,
            static_translate,
            static_rotate,
            static_scale,
            &static_transform_ops,
            opacity,
            &mut losses,
        );
        let has_animated_transform = animations.iter().any(|a| {
            a.transform.is_some()
                || a.translate.is_some()
                || a.rotate.is_some()
                || a.scale.is_some()
        });
        let has_animated_sc =
            has_animated_transform || animations.iter().any(|a| a.opacity.is_some());
        let static_transform = has_animated_transform.then(|| StaticTransform {
            translate: static_translate,
            rotate_rad: static_rotate,
            scale: static_scale,
            transform: static_transform_ops,
        });
        let corners = parse_corner_radii(
            css,
            used.size.map(|v| v as f32),
            lengths,
            &mut |property, value, msg| {
                losses.push(WorldLoss {
                    source: prop_loc(property),
                    property: Some(property.to_owned()),
                    value: Some(value.to_owned()),
                    message: msg.to_owned(),
                });
            },
        );

        let raw_index = raw_objects.len();
        let (technique, object_paint) = build_object_paint(
            node,
            &prop_loc,
            used.size,
            lengths,
            corners,
            img_asset,
            &mut assets,
            &mut raw_textures,
            raw_index,
            &mut losses,
        );

        let origin = [
            used.origin[0] - root_box.origin[0],
            used.origin[1] - root_box.origin[1],
        ];
        let local_offset = match parent_raw {
            Some(parent) => {
                let parent_origin = raw_objects[parent].border_box.origin;
                [origin[0] - parent_origin[0], origin[1] - parent_origin[1]]
            }
            None => [0.0, 0.0],
        };
        let establishes_sc = z_index.is_some() || opacity < 1.0 || has_transform || has_animated_sc;
        raw_of.insert(element, raw_index);
        if let Some(parent) = parent_raw {
            raw_objects[parent].children.push(raw_index);
        }
        raw_objects.push(RawObject {
            id: html_id(node).map(str::to_owned),
            tag: node.node.name.clone().unwrap_or_default(),
            dom_path: node.node.dom_path.clone(),
            source: html_loc,
            parent_raw,
            children: Vec::new(),
            z_index,
            establishes_sc,
            border_box: BoxGeometry {
                origin,
                size: used.size,
            },
            local_offset,
            transform,
            transform_origin,
            static_transform,
            opacity,
            technique,
            paint: object_paint,
            animations,
        });
    }

    validate_unreferenced_keyframes(
        &keyframes_table,
        &referenced_keyframes,
        root_font_size,
        viewport,
        &mut losses,
    );

    let (objects, textures) = finalize_order(raw_objects, raw_textures);
    losses.sort();
    losses.dedup();
    Ok((
        WorldArtifact {
            schema: SCHEMA,
            schema_version: SCHEMA_VERSION,
            compiler: concat!("css-gpui ", env!("CARGO_PKG_VERSION")),
            world_root: root_id.to_owned(),
            artboard: root_box.size,
            assets: assets.into_manifest(),
            objects,
            losses,
        },
        textures,
    ))
}

struct RawObject {
    id: Option<String>,
    tag: String,
    dom_path: String,
    source: SourceLocation,
    parent_raw: Option<usize>,
    children: Vec<usize>,
    z_index: Option<i32>,
    establishes_sc: bool,
    border_box: BoxGeometry,
    local_offset: [f64; 2],
    transform: [f64; 6],
    transform_origin: [f64; 2],
    static_transform: Option<StaticTransform>,
    opacity: f64,
    technique: PaintTechnique,
    paint: ObjectPaint,
    animations: Vec<WorldAnimation>,
}

struct RawTexture {
    raw_object: usize,
    width: u32,
    height: u32,
    rgba: Vec<[u8; 4]>,
}

fn finalize_order(
    raw_objects: Vec<RawObject>,
    raw_textures: Vec<RawTexture>,
) -> (Vec<WorldObject>, Vec<WorldTexture>) {
    let count = raw_objects.len();
    if count == 0 {
        return (Vec::new(), Vec::new());
    }
    let mut paint_seq = Vec::with_capacity(count);
    emit_stacking_context(0, true, &raw_objects, &mut paint_seq);
    debug_assert_eq!(paint_seq.len(), count);
    let mut paint_rank = vec![0usize; count];
    for (rank, &raw_idx) in paint_seq.iter().enumerate() {
        paint_rank[raw_idx] = rank;
    }

    // Topological sort (parent before child) keyed by CSS paint rank so
    // `objects` matches exact paint order whenever hierarchy allows and
    // `parent < index` holds unconditionally.
    let mut heap = BinaryHeap::new();
    heap.push(Reverse((paint_rank[0], 0usize)));
    let mut final_order = Vec::with_capacity(count);
    while let Some(Reverse((_, raw_idx))) = heap.pop() {
        final_order.push(raw_idx);
        for &child in &raw_objects[raw_idx].children {
            heap.push(Reverse((paint_rank[child], child)));
        }
    }

    let mut raw_to_final = vec![0usize; count];
    for (final_idx, &raw_idx) in final_order.iter().enumerate() {
        raw_to_final[raw_idx] = final_idx;
    }

    let mut textures = Vec::with_capacity(raw_textures.len());
    let mut raw_tex_to_final = vec![0usize; raw_textures.len()];
    for (i, tex) in raw_textures.into_iter().enumerate() {
        raw_tex_to_final[i] = textures.len();
        textures.push(WorldTexture {
            object: raw_to_final[tex.raw_object],
            width: tex.width,
            height: tex.height,
            rgba: tex.rgba,
        });
    }

    let mut raw_slots: Vec<Option<RawObject>> = raw_objects.into_iter().map(Some).collect();
    let objects = final_order
        .into_iter()
        .map(|raw_idx| {
            let obj = raw_slots[raw_idx].take().unwrap();
            let paint = match obj.paint {
                ObjectPaint::Raster { texture } => ObjectPaint::Raster {
                    texture: raw_tex_to_final[texture],
                },
                other => other,
            };
            WorldObject {
                id: obj.id,
                tag: obj.tag,
                dom_path: obj.dom_path,
                source: obj.source,
                parent: obj.parent_raw.map(|p| raw_to_final[p]),
                z_index: obj.z_index,
                paint_order: paint_rank[raw_idx],
                border_box: obj.border_box,
                local_offset: obj.local_offset,
                transform: obj.transform,
                transform_origin: obj.transform_origin,
                static_transform: obj.static_transform,
                opacity: obj.opacity,
                technique: obj.technique,
                paint,
                animations: obj.animations,
            }
        })
        .collect();

    (objects, textures)
}

fn emit_stacking_context(
    sc_root: usize,
    is_world_root: bool,
    raw: &[RawObject],
    paint_seq: &mut Vec<usize>,
) {
    let mut neg: Vec<(i32, usize)> = Vec::new();
    let mut zero: Vec<(usize, bool)> = Vec::new();
    let mut pos: Vec<(i32, usize)> = Vec::new();
    collect_sc_participants(sc_root, raw, &mut neg, &mut zero, &mut pos);
    neg.sort_by_key(|(z, _)| *z);
    pos.sort_by_key(|(z, _)| *z);

    let root_paints_behind_neg = is_world_root
        && !raw[sc_root].establishes_sc
        && !matches!(raw[sc_root].paint, ObjectPaint::None);
    if !root_paints_behind_neg {
        paint_seq.push(sc_root);
    }
    for (_, child) in neg {
        emit_stacking_context(child, false, raw, paint_seq);
    }
    if root_paints_behind_neg {
        paint_seq.push(sc_root);
    }
    for (node, is_sc) in zero {
        if is_sc {
            emit_stacking_context(node, false, raw, paint_seq);
        } else {
            paint_seq.push(node);
        }
    }
    for (_, child) in pos {
        emit_stacking_context(child, false, raw, paint_seq);
    }
}

fn collect_sc_participants(
    node: usize,
    raw: &[RawObject],
    neg: &mut Vec<(i32, usize)>,
    zero: &mut Vec<(usize, bool)>,
    pos: &mut Vec<(i32, usize)>,
) {
    for &child in &raw[node].children {
        if raw[child].establishes_sc {
            let z = raw[child].z_index.unwrap_or(0);
            if z < 0 {
                neg.push((z, child));
            } else if z > 0 {
                pos.push((z, child));
            } else {
                zero.push((child, true));
            }
        } else {
            zero.push((child, false));
            collect_sc_participants(child, raw, neg, zero, pos);
        }
    }
}

struct AssetCache<'a> {
    asset_root: &'a str,
    loader: &'a mut dyn WorldAssetLoader,
    by_path: BTreeMap<String, Result<usize, String>>,
    records: Vec<(WorldAsset, WorldImageData)>,
}

impl<'a> AssetCache<'a> {
    fn new(asset_root: &'a str, loader: &'a mut dyn WorldAssetLoader) -> Self {
        Self {
            asset_root,
            loader,
            by_path: BTreeMap::new(),
            records: Vec::new(),
        }
    }

    fn resolve(&mut self, raw_url: &str) -> Result<usize, String> {
        let confined = confine_asset_path(raw_url, self.asset_root)?;
        if let Some(cached) = self.by_path.get(&confined) {
            return cached.clone();
        }
        let result = self.loader.load_image(&confined).and_then(|data| {
            if data.width == 0
                || data.height == 0
                || (data.width as usize).checked_mul(data.height as usize) != Some(data.rgba.len())
            {
                return Err(format!("invalid decoded image dimensions for {confined}"));
            }
            let id = self.records.len();
            let asset = WorldAsset {
                path: confined.clone(),
                width: data.width,
                height: data.height,
                sha256: data.sha256.clone(),
            };
            self.records.push((asset, data));
            Ok(id)
        });
        self.by_path.insert(confined, result.clone());
        result
    }

    fn intrinsic(&self, asset: usize) -> [f64; 2] {
        let meta = &self.records[asset].0;
        [f64::from(meta.width), f64::from(meta.height)]
    }

    fn pixels(&self, asset: usize) -> &WorldImageData {
        &self.records[asset].1
    }

    fn into_manifest(self) -> Vec<WorldAsset> {
        self.records.into_iter().map(|(asset, _)| asset).collect()
    }
}

#[allow(clippy::too_many_arguments)]
fn build_object_paint(
    node: &ResolvedNode,
    prop_loc: &dyn Fn(&str) -> SourceLocationKey,
    box_size: [f64; 2],
    lengths: LengthContext,
    corners: CornerRadii,
    img_asset: Option<usize>,
    assets: &mut AssetCache<'_>,
    textures: &mut Vec<RawTexture>,
    raw_index: usize,
    losses: &mut Vec<WorldLoss>,
) -> (PaintTechnique, ObjectPaint) {
    let style = &node.style;
    let css = &style.projection_properties;
    let effects = &style.paint_effects;

    let mut base_rgba = if let Some(raw_bg) = css.get("background-color") {
        match rgba(raw_bg) {
            Some(c) => c,
            None => {
                losses.push(WorldLoss {
                    source: prop_loc("background-color"),
                    property: Some("background-color".into()),
                    value: Some(raw_bg.clone()),
                    message: "unsupported background-color value; drawn transparent".into(),
                });
                [0, 0, 0, 0]
            }
        }
    } else if let Some(hex) = &style.background_color {
        rgba(hex).unwrap_or([0, 0, 0, 0])
    } else {
        [0, 0, 0, 0]
    };

    let area = [box_size[0] as f32, box_size[1] as f32];
    let mut parsed_layers: Vec<ParsedBgLayer> = Vec::new();
    let has_bg_image_longhand = effects.contains_key("background-image");
    if let Some(bg_image) = effects.get("background-image") {
        if bg_image != "none" {
            for item in layers(bg_image) {
                if item == "none" || item.is_empty() {
                    continue;
                }
                match parse_layer_source(item, prop_loc("background-image"), assets, losses) {
                    Some(src) => parsed_layers.push(ParsedBgLayer {
                        source: src,
                        position: None,
                        size: None,
                        repeat: None,
                    }),
                    None => {}
                }
            }
        }
    } else if let Some(bg_shorthand) = effects.get("background") {
        let shorthand_layers: Vec<_> = layers(bg_shorthand).collect();
        let last_idx = shorthand_layers.len().saturating_sub(1);
        for (idx, layer_str) in shorthand_layers.into_iter().enumerate() {
            if layer_str.is_empty() || layer_str == "none" {
                continue;
            }
            if let Some(parsed) = parse_background_shorthand_layer(
                layer_str,
                idx == last_idx,
                prop_loc("background"),
                &mut base_rgba,
                assets,
                losses,
            ) {
                parsed_layers.push(parsed);
            }
        }
    }

    let size_list: Option<Vec<&str>> = effects
        .get("background-size")
        .map(|s| layers(s).collect());
    let pos_list: Option<Vec<&str>> = effects
        .get("background-position")
        .map(|s| layers(s).collect());
    let repeat_list: Option<Vec<&str>> = effects
        .get("background-repeat")
        .map(|s| layers(s).collect());

    let mut placed_layers = Vec::with_capacity(parsed_layers.len());
    for (idx, layer) in parsed_layers.into_iter().enumerate() {
        let size_str = size_list
            .as_ref()
            .filter(|l| !l.is_empty())
            .map(|l| l[idx % l.len()])
            .or(layer.size)
            .unwrap_or("auto");
        let pos_str = pos_list
            .as_ref()
            .filter(|l| !l.is_empty())
            .map(|l| l[idx % l.len()])
            .or(layer.position)
            .unwrap_or("0% 0%");
        let repeat_str = repeat_list
            .as_ref()
            .filter(|l| !l.is_empty())
            .map(|l| l[idx % l.len()])
            .or(layer.repeat)
            .unwrap_or("repeat");

        let intrinsic = match &layer.source {
            LayerSource::Image(asset_id) => Some(assets.intrinsic(*asset_id).map(|v| v as f32)),
            LayerSource::Gradient(_) => None,
        };
        let Some(tile_size) = resolve_bg_size(size_str, area, intrinsic, lengths) else {
            let prop = if has_bg_image_longhand || size_list.is_some() {
                "background-size"
            } else {
                "background"
            };
            losses.push(WorldLoss {
                source: prop_loc(prop),
                property: Some(prop.into()),
                value: Some(size_str.to_owned()),
                message: "unsupported background-size value; layer skipped".into(),
            });
            continue;
        };
        if tile_size[0] <= 0.0 || tile_size[1] <= 0.0 {
            continue;
        }
        let room = [area[0] - tile_size[0], area[1] - tile_size[1]];
        let Some(tile_origin) = resolve_bg_position(pos_str, room, lengths) else {
            let prop = if has_bg_image_longhand || pos_list.is_some() {
                "background-position"
            } else {
                "background"
            };
            losses.push(WorldLoss {
                source: prop_loc(prop),
                property: Some(prop.into()),
                value: Some(pos_str.to_owned()),
                message: "unsupported background-position value; layer skipped".into(),
            });
            continue;
        };
        let Some(tile_repeat) = parse_bg_repeat(repeat_str) else {
            let prop = if has_bg_image_longhand || repeat_list.is_some() {
                "background-repeat"
            } else {
                "background"
            };
            losses.push(WorldLoss {
                source: prop_loc(prop),
                property: Some(prop.into()),
                value: Some(repeat_str.to_owned()),
                message: "unsupported background-repeat value; layer skipped".into(),
            });
            continue;
        };
        let source = match layer.source {
            LayerSource::Gradient(gradient) => {
                PlacedSource::Gradient(gradient.prepare(tile_size[0], tile_size[1]))
            }
            LayerSource::Image(asset_id) => PlacedSource::Image(asset_id),
        };
        placed_layers.push(PlacedLayer {
            source,
            origin: tile_origin,
            size: tile_size,
            repeat: tile_repeat,
        });
    }

    let is_rounded = corners.is_nonzero();

    if let Some(asset_id) = img_asset {
        if !is_rounded && base_rgba[3] == 0 && placed_layers.is_empty() {
            return (
                PaintTechnique::DirectSprite,
                ObjectPaint::Sprite { asset: asset_id },
            );
        }
        // `<img>` paints its stretched content on top of any CSS background,
        // then clips all of it to `border-radius`.
        let img_layer = PlacedLayer {
            source: PlacedSource::Image(asset_id),
            origin: [0.0, 0.0],
            size: area,
            repeat: [false, false],
        };
        let mut all_layers = Vec::with_capacity(placed_layers.len() + 1);
        all_layers.push(img_layer);
        all_layers.extend(placed_layers);
        let tex = rasterize_object(box_size, base_rgba, &all_layers, corners, assets);
        textures.push(RawTexture {
            raw_object: raw_index,
            width: tex.0,
            height: tex.1,
            rgba: tex.2,
        });
        return (
            PaintTechnique::DeclarationRaster,
            ObjectPaint::Raster {
                texture: textures.len() - 1,
            },
        );
    }

    if placed_layers.is_empty() && !is_rounded {
        return if base_rgba[3] > 0 {
            (
                PaintTechnique::DirectSprite,
                ObjectPaint::Solid { rgba: base_rgba },
            )
        } else {
            (PaintTechnique::None, ObjectPaint::None)
        };
    }

    if placed_layers.len() == 1
        && !is_rounded
        && base_rgba[3] == 0
        && let PlacedLayer {
            source: PlacedSource::Image(asset_id),
            origin,
            size,
            ..
        } = &placed_layers[0]
        && origin[0].abs() < 1e-3
        && origin[1].abs() < 1e-3
        && (size[0] - area[0]).abs() < 1e-3
        && (size[1] - area[1]).abs() < 1e-3
    {
        return (
            PaintTechnique::DirectSprite,
            ObjectPaint::Sprite { asset: *asset_id },
        );
    }

    let tex = rasterize_object(box_size, base_rgba, &placed_layers, corners, assets);
    textures.push(RawTexture {
        raw_object: raw_index,
        width: tex.0,
        height: tex.1,
        rgba: tex.2,
    });
    (
        PaintTechnique::DeclarationRaster,
        ObjectPaint::Raster {
            texture: textures.len() - 1,
        },
    )
}

enum LayerSource {
    Gradient(Gradient),
    Image(usize),
}

struct ParsedBgLayer<'a> {
    source: LayerSource,
    position: Option<&'a str>,
    size: Option<&'a str>,
    repeat: Option<&'a str>,
}

enum PlacedSource {
    Gradient(Gradient),
    Image(usize),
}

struct PlacedLayer {
    source: PlacedSource,
    origin: [f32; 2],
    size: [f32; 2],
    repeat: [bool; 2],
}

fn image_url(value: &str) -> Option<&str> {
    let path = value.trim().strip_prefix("url(")?.strip_suffix(')')?.trim();
    Some(path.trim_matches(['"', '\'']))
}

fn parse_layer_source(
    layer: &str,
    source_loc: SourceLocationKey,
    assets: &mut AssetCache<'_>,
    losses: &mut Vec<WorldLoss>,
) -> Option<LayerSource> {
    if let Some(url) = image_url(layer) {
        match assets.resolve(url) {
            Ok(id) => Some(LayerSource::Image(id)),
            Err(reason) => {
                losses.push(WorldLoss {
                    source: source_loc,
                    property: Some("background-image".into()),
                    value: Some(layer.to_owned()),
                    message: format!("background image not carried ({reason})"),
                });
                None
            }
        }
    } else if let Some(gradient) = Gradient::parse(layer) {
        Some(LayerSource::Gradient(gradient))
    } else {
        losses.push(WorldLoss {
            source: source_loc,
            property: Some("background-image".into()),
            value: Some(layer.to_owned()),
            message: format!("unsupported background layer {layer}"),
        });
        None
    }
}

fn parse_background_shorthand_layer<'a>(
    layer: &'a str,
    allow_color: bool,
    source_loc: SourceLocationKey,
    base_rgba: &mut [u8; 4],
    assets: &mut AssetCache<'_>,
    losses: &mut Vec<WorldLoss>,
) -> Option<ParsedBgLayer<'a>> {
    // Fast path for a pure gradient or pure url() without trailing shorthand tokens.
    if let Some(gradient) = Gradient::parse(layer) {
        return Some(ParsedBgLayer {
            source: LayerSource::Gradient(gradient),
            position: None,
            size: None,
            repeat: None,
        });
    }
    if let Some(url) = image_url(layer) {
        return match assets.resolve(url) {
            Ok(id) => Some(ParsedBgLayer {
                source: LayerSource::Image(id),
                position: None,
                size: None,
                repeat: None,
            }),
            Err(reason) => {
                losses.push(WorldLoss {
                    source: source_loc,
                    property: Some("background".into()),
                    value: Some(layer.to_owned()),
                    message: format!("background image not carried ({reason})"),
                });
                None
            }
        };
    }

    let mut parts: Vec<&str> = Vec::new();
    for raw_part in value_parts(layer) {
        if raw_part.contains('/') && !raw_part.contains('(') {
            let mut rest = raw_part;
            while let Some((before, after)) = rest.split_once('/') {
                if !before.is_empty() {
                    parts.push(before);
                }
                let slash_idx = before.len();
                parts.push(&rest[slash_idx..slash_idx + 1]);
                rest = after;
            }
            if !rest.is_empty() {
                parts.push(rest);
            }
        } else {
            parts.push(raw_part);
        }
    }
    let mut source: Option<LayerSource> = None;
    let mut repeat: Option<&str> = None;
    let mut pos_tokens: Vec<&str> = Vec::new();
    let mut size_tokens: Vec<&str> = Vec::new();
    let mut after_slash = false;
    let mut saw_none = false;
    let mut matched_color = false;

    for token in parts {
        if token == "/" {
            if after_slash || pos_tokens.is_empty() {
                losses.push(WorldLoss {
                    source: source_loc,
                    property: Some("background".into()),
                    value: Some(layer.to_owned()),
                    message: "invalid '/' placement in background shorthand".into(),
                });
                return None;
            }
            after_slash = true;
            continue;
        }
        if !after_slash {
            if token == "none" && source.is_none() && !saw_none {
                saw_none = true;
                continue;
            }
            if source.is_none()
                && !saw_none
                && (token.starts_with("url(") || token.contains("-gradient("))
            {
                source = parse_layer_source(token, source_loc.clone(), assets, losses);
                if source.is_none() {
                    return None;
                }
                continue;
            }
            if repeat.is_none() && matches!(token, "repeat" | "no-repeat" | "repeat-x" | "repeat-y")
            {
                repeat = Some(token);
                continue;
            }
            if allow_color && let Some(color) = rgba(token) {
                *base_rgba = color;
                matched_color = true;
                continue;
            }
            pos_tokens.push(token);
        } else {
            if repeat.is_none() && matches!(token, "repeat" | "no-repeat" | "repeat-x" | "repeat-y")
            {
                repeat = Some(token);
                after_slash = false;
                continue;
            }
            if allow_color && let Some(color) = rgba(token) {
                *base_rgba = color;
                matched_color = true;
                after_slash = false;
                continue;
            }
            size_tokens.push(token);
        }
    }

    if after_slash && size_tokens.is_empty() {
        losses.push(WorldLoss {
            source: source_loc,
            property: Some("background".into()),
            value: Some(layer.to_owned()),
            message: "expected background-size after '/'".into(),
        });
        return None;
    }

    if source.is_none()
        && !saw_none
        && (!matched_color || !pos_tokens.is_empty() || !size_tokens.is_empty() || repeat.is_some())
    {
        losses.push(WorldLoss {
            source: source_loc,
            property: Some("background".into()),
            value: Some(layer.to_owned()),
            message: format!("unsupported background layer {layer}"),
        });
        return None;
    }

    let pos_str = if pos_tokens.is_empty() {
        None
    } else {
        // Store slice inside `layer` when contiguous; otherwise validate with leaked/owned?
        // Actually we can return `Cow` or simply reconstruct via subslice range in `layer`!
        let start = pos_tokens.first().unwrap().as_ptr() as usize - layer.as_ptr() as usize;
        let last = pos_tokens.last().unwrap();
        let end = last.as_ptr() as usize - layer.as_ptr() as usize + last.len();
        Some(&layer[start..end])
    };
    let size_str = if size_tokens.is_empty() {
        None
    } else {
        let start = size_tokens.first().unwrap().as_ptr() as usize - layer.as_ptr() as usize;
        let last = size_tokens.last().unwrap();
        let end = last.as_ptr() as usize - layer.as_ptr() as usize + last.len();
        Some(&layer[start..end])
    };

    source.map(|src| ParsedBgLayer {
        source: src,
        position: pos_str,
        size: size_str,
        repeat,
    })
}

fn resolve_bg_size(
    value: &str,
    area: [f32; 2],
    intrinsic: Option<[f32; 2]>,
    lengths: LengthContext,
) -> Option<[f32; 2]> {
    let value = value.trim();
    match value {
        "cover" => {
            let Some([iw, ih]) = intrinsic else {
                return Some(area);
            };
            let s = (area[0] / iw).max(area[1] / ih);
            Some([iw * s, ih * s])
        }
        "contain" => {
            let Some([iw, ih]) = intrinsic else {
                return Some(area);
            };
            let s = (area[0] / iw).min(area[1] / ih);
            Some([iw * s, ih * s])
        }
        _ => {
            let mut parts = value_parts(value);
            let w_tok = parts.next()?;
            let h_tok = parts.next().unwrap_or("auto");
            if parts.next().is_some() {
                return None;
            }
            let resolve_dim = |tok: &str, axis: usize| -> Option<Option<f32>> {
                if tok == "auto" {
                    Some(None)
                } else {
                    LengthContext {
                        percent: Some(area[axis]),
                        ..lengths
                    }
                    .pixels(tok)
                    .filter(|v| *v >= 0.0)
                    .map(Some)
                }
            };
            let w = resolve_dim(w_tok, 0)?;
            let h = resolve_dim(h_tok, 1)?;
            Some(match (w, h, intrinsic) {
                (Some(w), Some(h), _) => [w, h],
                (Some(w), None, Some([iw, ih])) if iw > 0.0 => [w, w * ih / iw],
                (None, Some(h), Some([iw, ih])) if ih > 0.0 => [h * iw / ih, h],
                (None, None, Some(intr)) => intr,
                (Some(w), None, None) => [w, area[1]],
                (None, Some(h), None) => [area[0], h],
                (None, None, None) => area,
                _ => area,
            })
        }
    }
}

fn resolve_bg_position(value: &str, room: [f32; 2], lengths: LengthContext) -> Option<[f32; 2]> {
    let mut parts = value_parts(value.trim());
    let first = parts.next()?;
    let vertical = |part| matches!(part, "top" | "bottom");
    let horizontal = |part| matches!(part, "left" | "right");
    let (x, y) = match parts.next() {
        None if vertical(first) => ("center", first),
        None => (first, "center"),
        Some(second)
            if (vertical(first) && (horizontal(second) || second == "center"))
                || (first == "center" && horizontal(second)) =>
        {
            (second, first)
        }
        Some(second) => (first, second),
    };
    if parts.next().is_some() {
        return None;
    }
    let resolve_axis = |axis: usize, token: &str| match (axis, token) {
        (0, "left") | (1, "top") => Some(0.0),
        (0, "right") | (1, "bottom") => Some(room[axis]),
        (_, "center") => Some(room[axis] * 0.5),
        _ => LengthContext {
            percent: Some(room[axis]),
            ..lengths
        }
        .pixels(token),
    };
    Some([resolve_axis(0, x)?, resolve_axis(1, y)?])
}

fn parse_bg_repeat(value: &str) -> Option<[bool; 2]> {
    match value.trim() {
        "repeat-x" => Some([true, false]),
        "repeat-y" => Some([false, true]),
        other => {
            let mut parts = value_parts(other);
            let first = parts.next()?;
            let second = parts.next().unwrap_or(first);
            if parts.next().is_some() {
                return None;
            }
            let axis = |tok| match tok {
                "repeat" => Some(true),
                "no-repeat" => Some(false),
                _ => None,
            };
            Some([axis(first)?, axis(second)?])
        }
    }
}

fn rasterize_object(
    box_size: [f64; 2],
    base_rgba: [u8; 4],
    layers: &[PlacedLayer],
    corners: CornerRadii,
    assets: &AssetCache<'_>,
) -> (u32, u32, Vec<[u8; 4]>) {
    let width = box_size[0].ceil().max(1.0) as u32;
    let height = box_size[1].ceil().max(1.0) as u32;
    let (bw, bh) = (box_size[0] as f32, box_size[1] as f32);
    let base = base_rgba.map(|c| f32::from(c) / 255.0);
    let is_rounded = corners.is_nonzero();

    let mut pixels = vec![[0u8; 4]; width as usize * height as usize];
    for y in 0..height {
        let fy = y as f32 + 0.5;
        for x in 0..width {
            let fx = x as f32 + 0.5;
            let mut color = base;
            for layer in layers.iter().rev() {
                let lx = wrap_or_clip(fx - layer.origin[0], layer.size[0], layer.repeat[0]);
                let ly = wrap_or_clip(fy - layer.origin[1], layer.size[1], layer.repeat[1]);
                let (Some(lx), Some(ly)) = (lx, ly) else {
                    continue;
                };
                let src = match &layer.source {
                    PlacedSource::Gradient(g) => g.sample(lx, ly, layer.size[0], layer.size[1]),
                    PlacedSource::Image(asset_id) => sample_image_premul(
                        assets.pixels(*asset_id),
                        lx,
                        ly,
                        layer.size,
                        layer.repeat,
                    ),
                };
                color = blend_over_srgb(src, color);
            }
            if is_rounded {
                color[3] *= elliptical_rounded_coverage(fx, fy, bw, bh, corners);
            }
            pixels[y as usize * width as usize + x as usize] = if color[3] <= 0.0 {
                [0, 0, 0, 0]
            } else {
                color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
            };
        }
    }
    (width, height, pixels)
}

fn wrap_or_clip(coord: f32, size: f32, repeat: bool) -> Option<f32> {
    if size <= 0.0 {
        return None;
    }
    if repeat {
        Some(coord.rem_euclid(size))
    } else if coord >= 0.0 && coord < size {
        Some(coord)
    } else {
        None
    }
}

fn sample_image_premul(
    image: &WorldImageData,
    lx: f32,
    ly: f32,
    tile_size: [f32; 2],
    repeat: [bool; 2],
) -> [f32; 4] {
    let sample_axis = |pos: f32, tsize: f32, img_len: u32, rep: bool| -> (u32, u32, f32) {
        let u = (pos / tsize) * img_len as f32 - 0.5;
        if rep {
            let fl = u.floor();
            let lo = (fl as i64).rem_euclid(i64::from(img_len)) as u32;
            let hi = (lo + 1) % img_len;
            (lo, hi, u - fl)
        } else {
            let clamped = u.clamp(0.0, (img_len - 1) as f32);
            let lo = clamped.floor() as u32;
            let hi = (lo + 1).min(img_len - 1);
            (lo, hi, clamped.fract())
        }
    };
    let (x0, x1, tx) = sample_axis(lx, tile_size[0], image.width, repeat[0]);
    let (y0, y1, ty) = sample_axis(ly, tile_size[1], image.height, repeat[1]);
    let premul = |x: u32, y: u32| -> [f32; 4] {
        let px = image.rgba[(y * image.width + x) as usize];
        let a = f32::from(px[3]) / 255.0;
        [
            f32::from(px[0]) / 255.0 * a,
            f32::from(px[1]) / 255.0 * a,
            f32::from(px[2]) / 255.0 * a,
            a,
        ]
    };
    let (nw, ne, sw, se) = (
        premul(x0, y0),
        premul(x1, y0),
        premul(x0, y1),
        premul(x1, y1),
    );
    let interp: [f32; 4] = std::array::from_fn(|i| {
        (nw[i] * (1.0 - tx) + ne[i] * tx) * (1.0 - ty)
            + (sw[i] * (1.0 - tx) + se[i] * tx) * ty
    });
    let a = interp[3];
    if a <= 1e-6 {
        [0.0; 4]
    } else {
        [
            (interp[0] / a).clamp(0.0, 1.0),
            (interp[1] / a).clamp(0.0, 1.0),
            (interp[2] / a).clamp(0.0, 1.0),
            a.clamp(0.0, 1.0),
        ]
    }
}

fn blend_over_srgb(front: [f32; 4], back: [f32; 4]) -> [f32; 4] {
    if front[3] >= 1.0 {
        return front;
    }
    if front[3] <= 0.0 {
        return back;
    }
    let alpha = front[3] + back[3] * (1.0 - front[3]);
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    [
        (front[0] * front[3] + back[0] * back[3] * (1.0 - front[3])) / alpha,
        (front[1] * front[3] + back[1] * back[3] * (1.0 - front[3])) / alpha,
        (front[2] * front[3] + back[2] * back[3] * (1.0 - front[3])) / alpha,
        alpha,
    ]
}

#[derive(Clone, Copy, Default)]
struct CornerRadii {
    // [TL, TR, BR, BL], each [rx, ry] in CSS px.
    radii: [[f32; 2]; 4],
}

impl CornerRadii {
    fn is_nonzero(self) -> bool {
        self.radii.iter().any(|[rx, ry]| *rx > 0.0 && *ry > 0.0)
    }
}

fn parse_corner_radii(
    css: &BTreeMap<String, String>,
    size: [f32; 2],
    lengths: LengthContext,
    report_loss: &mut impl FnMut(&str, &str, &str),
) -> CornerRadii {
    let mut radii = [[0.0f32; 2]; 4];
    let resolve_axis = |tok: &str, axis: usize| -> Option<f32> {
        LengthContext {
            percent: Some(size[axis]),
            ..lengths
        }
        .pixels(tok)
        .filter(|v| *v >= 0.0)
    };
    fn expand4<'a>(vals: &[&'a str]) -> Option<[&'a str; 4]> {
        match vals {
            [a] => Some([a, a, a, a]),
            [a, b] => Some([a, b, a, b]),
            [a, b, c] => Some([a, b, c, b]),
            [a, b, c, d] => Some([a, b, c, d]),
            _ => None,
        }
    }

    if let Some(shorthand) = css.get("border-radius") {
        let mut sides = shorthand.split('/');
        let h_str = sides.next().unwrap_or("");
        let v_str = sides.next();
        if sides.next().is_some() {
            report_loss("border-radius", shorthand, "unsupported border-radius syntax");
        } else {
            let h_toks: Vec<_> = value_parts(h_str).collect();
            let v_toks: Vec<_> = v_str
                .map(|s| value_parts(s).collect())
                .unwrap_or_else(|| h_toks.clone());
            if let (Some(hs), Some(vs)) = (expand4(&h_toks), expand4(&v_toks)) {
                let mut valid = true;
                let mut parsed = [[0.0f32; 2]; 4];
                for i in 0..4 {
                    if let (Some(rx), Some(ry)) = (resolve_axis(hs[i], 0), resolve_axis(vs[i], 1))
                    {
                        parsed[i] = [rx, ry];
                    } else {
                        valid = false;
                        break;
                    }
                }
                if valid {
                    radii = parsed;
                } else {
                    report_loss("border-radius", shorthand, "unsupported border-radius length");
                }
            } else {
                report_loss("border-radius", shorthand, "unsupported border-radius syntax");
            }
        }
    }

    for (idx, prop) in [
        (0, "border-top-left-radius"),
        (1, "border-top-right-radius"),
        (2, "border-bottom-right-radius"),
        (3, "border-bottom-left-radius"),
    ] {
        if let Some(val) = css.get(prop) {
            let toks: Vec<_> = value_parts(val).collect();
            let pair = match toks.as_slice() {
                [a] => Some((*a, *a)),
                [a, b] => Some((*a, *b)),
                _ => None,
            };
            if let Some((rx_tok, ry_tok)) = pair
                && let (Some(rx), Some(ry)) = (resolve_axis(rx_tok, 0), resolve_axis(ry_tok, 1))
            {
                radii[idx] = [rx, ry];
            } else {
                report_loss(prop, val, "unsupported corner border-radius value");
            }
        }
    }

    // CSS Backgrounds & Borders Level 3 proportional corner clamping.
    let (w, h) = (size[0], size[1]);
    let mut factor = 1.0f32;
    for (sum, limit) in [
        (radii[0][0] + radii[1][0], w),
        (radii[3][0] + radii[2][0], w),
        (radii[0][1] + radii[3][1], h),
        (radii[1][1] + radii[2][1], h),
    ] {
        if sum > 0.0 && limit >= 0.0 {
            factor = factor.min(limit / sum);
        }
    }
    if factor < 1.0 {
        for corner in &mut radii {
            corner[0] *= factor;
            corner[1] *= factor;
        }
    }
    CornerRadii { radii }
}

fn elliptical_rounded_coverage(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    corners: CornerRadii,
) -> f32 {
    if width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let [tl, tr, br, bl] = corners.radii;
    let zone = if x < tl[0] && y < tl[1] && tl[0] > 0.0 && tl[1] > 0.0 {
        Some((tl[0] - x, tl[1] - y, tl[0], tl[1]))
    } else if x > width - tr[0] && y < tr[1] && tr[0] > 0.0 && tr[1] > 0.0 {
        Some((x - (width - tr[0]), tr[1] - y, tr[0], tr[1]))
    } else if x > width - br[0] && y > height - br[1] && br[0] > 0.0 && br[1] > 0.0 {
        Some((x - (width - br[0]), y - (height - br[1]), br[0], br[1]))
    } else if x < bl[0] && y > height - bl[1] && bl[0] > 0.0 && bl[1] > 0.0 {
        Some((bl[0] - x, y - (height - bl[1]), bl[0], bl[1]))
    } else {
        None
    };

    let distance = if let Some((dx, dy, rx, ry)) = zone {
        if (rx - ry).abs() < 1e-4 {
            dx.hypot(dy) - rx
        } else {
            let k = (dx / rx).hypot(dy / ry);
            let grad = (dx / (rx * rx)).hypot(dy / (ry * ry));
            if grad > 1e-9 {
                (k - 1.0) * k / grad
            } else {
                -rx.min(ry)
            }
        }
    } else {
        (-x).max(x - width).max(-y).max(y - height)
    };
    (0.5 - distance).clamp(0.0, 1.0)
}

fn attr<'a>(node: &'a ResolvedNode, name: &str) -> Option<&'a str> {
    node.node
        .attributes
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn html_id(node: &ResolvedNode) -> Option<&str> {
    attr(node, "id")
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

fn property_location(
    graph: &SceneSourceGraph,
    node: &ResolvedNode,
    property: &str,
    html_file: &str,
    fallback: &SourceLocation,
) -> SourceLocationKey {
    if let Some(&(rule_id, decl_id)) = node.style.declaration_origins.get(property)
        && let Some(rule) = graph.css_rules.get(rule_id)
        && let Some(decl) = rule.declarations.get(decl_id)
    {
        let file = if rule.document_id == graph.html.id {
            html_file.to_owned()
        } else {
            graph.css.path.display().to_string()
        };
        return SourceLocationKey {
            file,
            line: decl.span.line,
            column: decl.span.column,
        };
    }
    fallback.key()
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
    let html_file = graph.html.path.display().to_string();
    let css_file = graph.css.path.display().to_string();
    let mut losses = Vec::new();
    for rule in &graph.css_rules {
        let file = if rule.document_id == graph.html.id {
            html_file.as_str()
        } else {
            css_file.as_str()
        };
        if let Some(first) = rule.selectors.first()
            && first.starts_with('@')
        {
            if !first.starts_with("@property ") && !is_keyframes_selector(first) {
                losses.push(WorldLoss {
                    source: SourceLocationKey {
                        file: file.to_owned(),
                        line: rule.span.line,
                        column: rule.span.column,
                    },
                    property: None,
                    value: Some(first.clone()),
                    message: "at-rule is not carried by css-world v3".to_owned(),
                });
            }
            continue;
        }
        for declaration in &rule.declarations {
            let property = declaration.property.as_str();
            if !(CARRIED.contains(&property)
                || TEXT_ONLY.contains(&property)
                || property.starts_with("--")
                || property.starts_with("margin")
                || property.starts_with("padding"))
            {
                losses.push(WorldLoss {
                    source: SourceLocationKey {
                        file: file.to_owned(),
                        line: declaration.span.line,
                        column: declaration.span.column,
                    },
                    property: Some(declaration.property.clone()),
                    value: Some(declaration.value.clone()),
                    message: "not carried by css-world v3".to_owned(),
                });
            }
        }
    }
    losses
}

impl TransformOp {
    fn from_planar(op: PlanarTransformOp) -> Self {
        match op {
            PlanarTransformOp::Translate(value) => Self::Translate { value },
            PlanarTransformOp::Rotate(angle_rad) => Self::Rotate { angle_rad },
            PlanarTransformOp::Scale(value) => Self::Scale { value },
            PlanarTransformOp::Matrix(matrix) => Self::Matrix { matrix },
        }
    }
}

#[derive(Default, Clone)]
struct ParsedKeyframeOffset {
    offset: f64,
    easing: Option<[f64; 4]>,
    transform: Option<(String, SourceLocationKey)>,
    translate: Option<(String, SourceLocationKey)>,
    rotate: Option<f64>,
    scale: Option<[f64; 2]>,
    opacity: Option<f64>,
}

struct ParsedKeyframes {
    offsets: BTreeMap<u64, ParsedKeyframeOffset>,
}

fn span_loc(file: &str, span: &TraceSpan) -> SourceLocationKey {
    SourceLocationKey {
        file: file.to_owned(),
        line: span.line,
        column: span.column,
    }
}

fn parse_keyframe_selector_offset(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("from") {
        return Some(0.0);
    }
    if trimmed.eq_ignore_ascii_case("to") {
        return Some(1.0);
    }
    let pct_str = trimmed.strip_suffix('%')?;
    let pct: f64 = pct_str.trim().parse().ok()?;
    (pct.is_finite() && (0.0..=100.0).contains(&pct)).then_some(pct / 100.0)
}

fn compile_keyframes_table(
    graph: &SceneSourceGraph,
    html_file: &str,
    css_file: &str,
    _root_font_size: f32,
    _viewport: [f64; 2],
    losses: &mut Vec<WorldLoss>,
) -> BTreeMap<String, ParsedKeyframes> {
    let mut table = BTreeMap::new();
    for rule in parse_keyframes_rules(graph) {
        compile_one_keyframes_rule(rule, graph.html.id, html_file, css_file, &mut table, losses);
    }
    table
}

fn compile_one_keyframes_rule(
    rule: ParsedKeyframesRule,
    html_doc_id: usize,
    html_file: &str,
    css_file: &str,
    table: &mut BTreeMap<String, ParsedKeyframes>,
    losses: &mut Vec<WorldLoss>,
) {
    let file = if rule.document_id == html_doc_id {
        html_file
    } else {
        css_file
    };
    for (span, msg) in &rule.issues {
        losses.push(WorldLoss {
            source: span_loc(file, span),
            property: None,
            value: None,
            message: msg.clone(),
        });
    }
    let Some(name) = rule.name else {
        return;
    };
    let mut offsets: BTreeMap<u64, ParsedKeyframeOffset> = BTreeMap::new();
    for block in &rule.blocks {
        let mut valid_offsets = Vec::new();
        for selector in &block.selectors {
            if let Some(offset) = parse_keyframe_selector_offset(selector) {
                valid_offsets.push(offset);
            } else {
                losses.push(WorldLoss {
                    source: span_loc(file, &block.selector_span),
                    property: None,
                    value: Some(selector.clone()),
                    message: "unsupported @keyframes selector; expected from, to, or 0%..100%"
                        .into(),
                });
            }
        }
        for decl in &block.declarations {
            let loc = span_loc(file, &decl.span);
            if decl
                .value
                .rsplit_once('!')
                .is_some_and(|(_, ann)| ann.trim().eq_ignore_ascii_case("important"))
            {
                losses.push(WorldLoss {
                    source: loc,
                    property: Some(decl.property.clone()),
                    value: Some(decl.value.clone()),
                    message: "!important is not supported inside @keyframes".into(),
                });
                continue;
            }
            enum ParsedProp {
                Timing([f64; 4]),
                Transform(String, SourceLocationKey),
                Translate(String, SourceLocationKey),
                Rotate(f64),
                Scale([f64; 2]),
                Opacity(f64),
            }
            let parsed = match decl.property.as_str() {
                "animation-timing-function" => match parse_easing_curve(&decl.value) {
                    Some(curve) => Some(ParsedProp::Timing(curve)),
                    None => {
                        losses.push(WorldLoss {
                            source: loc,
                            property: Some(decl.property.clone()),
                            value: Some(decl.value.clone()),
                            message: "unsupported keyframe timing function".into(),
                        });
                        None
                    }
                },
                "transform" => Some(ParsedProp::Transform(decl.value.clone(), loc)),
                "translate" => Some(ParsedProp::Translate(decl.value.clone(), loc)),
                "rotate" => match parse_standalone_rotate(&decl.value) {
                    Some(rad) => Some(ParsedProp::Rotate(rad)),
                    None => {
                        losses.push(WorldLoss {
                            source: loc,
                            property: Some(decl.property.clone()),
                            value: Some(decl.value.clone()),
                            message: "only 2D rotate values are carried in @keyframes".into(),
                        });
                        None
                    }
                },
                "scale" => match parse_standalone_scale(&decl.value) {
                    Some(s) => Some(ParsedProp::Scale(s)),
                    None => {
                        losses.push(WorldLoss {
                            source: loc,
                            property: Some(decl.property.clone()),
                            value: Some(decl.value.clone()),
                            message: "only 2D scale values are carried in @keyframes".into(),
                        });
                        None
                    }
                },
                "opacity" => match parse_opacity(&decl.value) {
                    Some(op) => Some(ParsedProp::Opacity(op)),
                    None => {
                        losses.push(WorldLoss {
                            source: loc,
                            property: Some(decl.property.clone()),
                            value: Some(decl.value.clone()),
                            message: "unsupported opacity value in @keyframes".into(),
                        });
                        None
                    }
                },
                _ => {
                    losses.push(WorldLoss {
                        source: loc,
                        property: Some(decl.property.clone()),
                        value: Some(decl.value.clone()),
                        message: "property is not carried inside @keyframes by css-world v3".into(),
                    });
                    None
                }
            };
            let Some(prop) = parsed else {
                continue;
            };
            for &offset in &valid_offsets {
                let key = (offset * 1_000_000.0).round() as u64;
                let entry = offsets
                    .entry(key)
                    .or_insert_with(|| ParsedKeyframeOffset {
                        offset,
                        ..Default::default()
                    });
                match &prop {
                    ParsedProp::Timing(curve) => entry.easing = Some(*curve),
                    ParsedProp::Transform(raw, loc) => {
                        entry.transform = Some((raw.clone(), loc.clone()));
                    }
                    ParsedProp::Translate(raw, loc) => {
                        entry.translate = Some((raw.clone(), loc.clone()));
                    }
                    ParsedProp::Rotate(rad) => entry.rotate = Some(*rad),
                    ParsedProp::Scale(s) => entry.scale = Some(*s),
                    ParsedProp::Opacity(op) => entry.opacity = Some(*op),
                }
            }
        }
    }
    table.insert(name, ParsedKeyframes { offsets });
}

fn validate_unreferenced_keyframes(
    table: &BTreeMap<String, ParsedKeyframes>,
    referenced: &BTreeSet<String>,
    root_font_size: f32,
    viewport: [f64; 2],
    losses: &mut Vec<WorldLoss>,
) {
    let neutral_lengths = LengthContext {
        em: root_font_size,
        rem: root_font_size,
        viewport: Some((viewport[0] as f32, viewport[1] as f32)),
        percent: None,
    };
    let neutral_size = [100.0, 100.0];
    for (name, kf) in table {
        if referenced.contains(name) {
            continue;
        }
        for entry in kf.offsets.values() {
            if let Some((raw, loc)) = &entry.transform
                && parse_planar_transform_ops(raw, neutral_size, neutral_lengths).is_none()
            {
                losses.push(WorldLoss {
                    source: loc.clone(),
                    property: Some("transform".into()),
                    value: Some(raw.clone()),
                    message: "only 2D translate, rotate, scale and matrix transforms are carried in @keyframes".into(),
                });
            }
            if let Some((raw, loc)) = &entry.translate
                && parse_standalone_translate(raw, neutral_size, neutral_lengths).is_none()
            {
                losses.push(WorldLoss {
                    source: loc.clone(),
                    property: Some("translate".into()),
                    value: Some(raw.clone()),
                    message: "only 2D translate values are carried in @keyframes".into(),
                });
            }
        }
    }
}

#[derive(Clone)]
struct ShorthandAnim {
    name: Option<String>,
    duration_s: f64,
    delay_s: f64,
    timing: [f64; 4],
    iteration_count: AnimationIterationCount,
    direction: AnimationDirection,
    fill_mode: AnimationFillMode,
    play_state: AnimationPlayState,
}

impl Default for ShorthandAnim {
    fn default() -> Self {
        Self {
            name: None,
            duration_s: 0.0,
            delay_s: 0.0,
            timing: EASE,
            iteration_count: AnimationIterationCount::Finite { count: 1.0 },
            direction: AnimationDirection::Normal,
            fill_mode: AnimationFillMode::None,
            play_state: AnimationPlayState::Running,
        }
    }
}

fn parse_animation_name_token(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty animation-name".into());
    }
    if ((trimmed.starts_with('"') && trimmed.ends_with('"'))
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
        && trimmed.len() >= 2
    {
        let inner = &trimmed[1..trimmed.len() - 1];
        if inner.is_empty() {
            return Err("empty quoted animation-name".into());
        }
        return Ok(Some(inner.to_owned()));
    }
    if trimmed.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    if matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "initial" | "inherit" | "unset" | "default" | "revert" | "revert-layer"
    ) || trimmed.chars().any(|ch| ch.is_ascii_whitespace())
        || trimmed.contains('(')
    {
        return Err(format!("unsupported animation-name {trimmed:?}"));
    }
    Ok(Some(trimmed.to_owned()))
}

fn parse_iteration_count(raw: &str) -> Option<AnimationIterationCount> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("infinite") {
        return Some(AnimationIterationCount::Infinite);
    }
    let count: f64 = trimmed.parse().ok()?;
    (count.is_finite() && count >= 0.0).then_some(AnimationIterationCount::Finite { count })
}

fn parse_direction(raw: &str) -> Option<AnimationDirection> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "normal" => Some(AnimationDirection::Normal),
        "reverse" => Some(AnimationDirection::Reverse),
        "alternate" => Some(AnimationDirection::Alternate),
        "alternate-reverse" => Some(AnimationDirection::AlternateReverse),
        _ => None,
    }
}

fn parse_fill_mode(raw: &str) -> Option<AnimationFillMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Some(AnimationFillMode::None),
        "forwards" => Some(AnimationFillMode::Forwards),
        "backwards" => Some(AnimationFillMode::Backwards),
        "both" => Some(AnimationFillMode::Both),
        _ => None,
    }
}

fn parse_play_state(raw: &str) -> Option<AnimationPlayState> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "running" => Some(AnimationPlayState::Running),
        "paused" => Some(AnimationPlayState::Paused),
        _ => None,
    }
}

fn parse_animation_shorthand_item(item: &str) -> Result<ShorthandAnim, String> {
    let mut out = ShorthandAnim::default();
    let mut times_seen = 0usize;
    let mut has_timing = false;
    let mut has_iter = false;
    let mut has_dir = false;
    let mut has_fill = false;
    let mut has_play = false;
    let mut has_name = false;
    let mut saw_none = false;

    for part in value_parts(item.trim()) {
        if let Some(secs) = parse_duration_seconds(part) {
            if times_seen == 0 {
                if secs < 0.0 {
                    return Err(format!("negative animation duration {part:?}"));
                }
                out.duration_s = secs;
                times_seen = 1;
            } else if times_seen == 1 {
                out.delay_s = secs;
                times_seen = 2;
            } else {
                return Err(format!("unexpected extra time {part:?} in animation shorthand"));
            }
            continue;
        }
        if ((part.starts_with('"') && part.ends_with('"'))
            || (part.starts_with('\'') && part.ends_with('\'')))
            && part.len() >= 2
        {
            if has_name {
                return Err(format!("duplicate animation name {part:?}"));
            }
            out.name = Some(part[1..part.len() - 1].to_owned());
            has_name = true;
            continue;
        }
        if !has_timing && let Some(curve) = parse_easing_curve(part) {
            out.timing = curve;
            has_timing = true;
            continue;
        }
        if !has_iter && let Some(iter) = parse_iteration_count(part) {
            out.iteration_count = iter;
            has_iter = true;
            continue;
        }
        if !has_dir && let Some(dir) = parse_direction(part) {
            out.direction = dir;
            has_dir = true;
            continue;
        }
        if part.eq_ignore_ascii_case("none") && !saw_none && !(has_fill && has_name) {
            saw_none = true;
            continue;
        }
        if part.eq_ignore_ascii_case("none") {
            return Err(format!("unexpected 'none' in animation shorthand {item:?}"));
        }
        if !has_fill && let Some(fill) = parse_fill_mode(part) {
            out.fill_mode = fill;
            has_fill = true;
            continue;
        }
        if !has_play && let Some(play) = parse_play_state(part) {
            out.play_state = play;
            has_play = true;
            continue;
        }
        if part.contains('(') || part.starts_with('-') && part[1..].chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(format!("unsupported animation token {part:?}"));
        }
        if !has_name {
            match parse_animation_name_token(part) {
                Ok(name) => {
                    out.name = name;
                    has_name = true;
                }
                Err(msg) => return Err(msg),
            }
            continue;
        }
        return Err(format!("unexpected token {part:?} in animation shorthand"));
    }
    if saw_none && has_name && !has_fill {
        out.fill_mode = AnimationFillMode::None;
    }
    Ok(out)
}

fn parse_longhand_list<T>(
    css: &BTreeMap<String, String>,
    property: &str,
    prop_loc: &dyn Fn(&str) -> SourceLocationKey,
    losses: &mut Vec<WorldLoss>,
    mut parse_one: impl FnMut(&str) -> Option<T>,
) -> Option<Vec<T>> {
    let raw = css.get(property)?;
    let mut items = Vec::new();
    for item in layers(raw) {
        if item.is_empty() {
            losses.push(WorldLoss {
                source: prop_loc(property),
                property: Some(property.to_owned()),
                value: Some(raw.clone()),
                message: format!("empty entry in {property}"),
            });
            return None;
        }
        match parse_one(item) {
            Some(val) => items.push(val),
            None => {
                losses.push(WorldLoss {
                    source: prop_loc(property),
                    property: Some(property.to_owned()),
                    value: Some(raw.clone()),
                    message: format!("unsupported {property} value {item:?}"),
                });
                return None;
            }
        }
    }
    Some(items)
}

#[allow(clippy::too_many_arguments)]
fn build_object_animations(
    css: &BTreeMap<String, String>,
    prop_loc: &dyn Fn(&str) -> SourceLocationKey,
    keyframes_table: &BTreeMap<String, ParsedKeyframes>,
    referenced: &mut BTreeSet<String>,
    size: [f64; 2],
    lengths: LengthContext,
    base_translate: [f64; 2],
    base_rotate: f64,
    base_scale: [f64; 2],
    base_transform: &[TransformOp],
    base_opacity: f64,
    losses: &mut Vec<WorldLoss>,
) -> Vec<WorldAnimation> {
    let shorthand_items = if let Some(raw) = css.get("animation") {
        let mut parsed = Vec::new();
        let mut valid = true;
        for item in layers(raw) {
            if item.is_empty() {
                continue;
            }
            match parse_animation_shorthand_item(item) {
                Ok(spec) => parsed.push(spec),
                Err(msg) => {
                    losses.push(WorldLoss {
                        source: prop_loc("animation"),
                        property: Some("animation".into()),
                        value: Some(raw.clone()),
                        message: msg,
                    });
                    valid = false;
                }
            }
        }
        if valid { Some(parsed) } else { None }
    } else {
        None
    };

    let names = parse_longhand_list(css, "animation-name", prop_loc, losses, |s| {
        parse_animation_name_token(s).ok()
    });
    let durations = parse_longhand_list(css, "animation-duration", prop_loc, losses, |s| {
        parse_duration_seconds(s).filter(|&d| d >= 0.0)
    });
    let delays = parse_longhand_list(css, "animation-delay", prop_loc, losses, |s| {
        parse_duration_seconds(s)
    });
    let timings = parse_longhand_list(
        css,
        "animation-timing-function",
        prop_loc,
        losses,
        parse_easing_curve,
    );
    let iters = parse_longhand_list(
        css,
        "animation-iteration-count",
        prop_loc,
        losses,
        parse_iteration_count,
    );
    let dirs = parse_longhand_list(css, "animation-direction", prop_loc, losses, parse_direction);
    let fills = parse_longhand_list(css, "animation-fill-mode", prop_loc, losses, parse_fill_mode);
    let plays = parse_longhand_list(
        css,
        "animation-play-state",
        prop_loc,
        losses,
        parse_play_state,
    );

    let slot_names: Vec<Option<String>> = if let Some(long_names) = names {
        long_names
    } else if let Some(ref short) = shorthand_items {
        short.iter().map(|s| s.name.clone()).collect()
    } else {
        return Vec::new();
    };
    let name_prop = if css.contains_key("animation-name") {
        "animation-name"
    } else {
        "animation"
    };

    let mut out = Vec::new();
    for (idx, name_opt) in slot_names.into_iter().enumerate() {
        let Some(name) = name_opt else {
            continue;
        };
        let base_slot = shorthand_items
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| &s[idx % s.len()]);
        let pick = |list: &Option<Vec<f64>>, fallback: f64| -> f64 {
            list.as_ref()
                .filter(|v| !v.is_empty())
                .map_or(fallback, |v| v[idx % v.len()])
        };
        let duration_s = pick(&durations, base_slot.map_or(0.0, |s| s.duration_s));
        let delay_s = pick(&delays, base_slot.map_or(0.0, |s| s.delay_s));
        let default_timing = timings
            .as_ref()
            .filter(|v| !v.is_empty())
            .map_or(base_slot.map_or(EASE, |s| s.timing), |v| v[idx % v.len()]);
        let iteration_count = iters
            .as_ref()
            .filter(|v| !v.is_empty())
            .map_or(
                base_slot.map_or(AnimationIterationCount::Finite { count: 1.0 }, |s| {
                    s.iteration_count
                }),
                |v| v[idx % v.len()],
            );
        let direction = dirs.as_ref().filter(|v| !v.is_empty()).map_or(
            base_slot.map_or(AnimationDirection::Normal, |s| s.direction),
            |v| v[idx % v.len()],
        );
        let fill_mode = fills.as_ref().filter(|v| !v.is_empty()).map_or(
            base_slot.map_or(AnimationFillMode::None, |s| s.fill_mode),
            |v| v[idx % v.len()],
        );
        let play_state = plays.as_ref().filter(|v| !v.is_empty()).map_or(
            base_slot.map_or(AnimationPlayState::Running, |s| s.play_state),
            |v| v[idx % v.len()],
        );

        let Some(kf) = keyframes_table.get(&name) else {
            losses.push(WorldLoss {
                source: prop_loc(name_prop),
                property: Some(name_prop.into()),
                value: Some(name),
                message: "referenced @keyframes rule was not found".into(),
            });
            continue;
        };
        referenced.insert(name.clone());

        let transform_track = build_property_track(
            &kf.offsets,
            default_timing,
            base_transform.to_vec(),
            |entry| {
                let (raw, loc) = entry.transform.as_ref()?;
                match parse_planar_transform_ops(raw, size, lengths) {
                    Some(ops) => Some(ops.into_iter().map(TransformOp::from_planar).collect()),
                    None => {
                        losses.push(WorldLoss {
                            source: loc.clone(),
                            property: Some("transform".into()),
                            value: Some(raw.clone()),
                            message: "only 2D translate, rotate, scale and matrix transforms are carried in @keyframes".into(),
                        });
                        None
                    }
                }
            },
            |offset, easing, ops| TransformKeyframe {
                offset,
                easing,
                ops,
            },
        );
        let translate_track = build_property_track(
            &kf.offsets,
            default_timing,
            base_translate,
            |entry| {
                let (raw, loc) = entry.translate.as_ref()?;
                match parse_standalone_translate(raw, size, lengths) {
                    Some(val) => Some(val),
                    None => {
                        losses.push(WorldLoss {
                            source: loc.clone(),
                            property: Some("translate".into()),
                            value: Some(raw.clone()),
                            message: "only 2D translate values are carried in @keyframes".into(),
                        });
                        None
                    }
                }
            },
            |offset, easing, value| Vec2Keyframe {
                offset,
                easing,
                value,
            },
        );
        let rotate_track = build_property_track(
            &kf.offsets,
            default_timing,
            base_rotate,
            |entry| entry.rotate,
            |offset, easing, value| ScalarKeyframe {
                offset,
                easing,
                value,
            },
        );
        let scale_track = build_property_track(
            &kf.offsets,
            default_timing,
            base_scale,
            |entry| entry.scale,
            |offset, easing, value| Vec2Keyframe {
                offset,
                easing,
                value,
            },
        );
        let opacity_track = build_property_track(
            &kf.offsets,
            default_timing,
            base_opacity,
            |entry| entry.opacity,
            |offset, easing, value| ScalarKeyframe {
                offset,
                easing,
                value,
            },
        );

        if transform_track.is_none()
            && translate_track.is_none()
            && rotate_track.is_none()
            && scale_track.is_none()
            && opacity_track.is_none()
        {
            continue;
        }
        out.push(WorldAnimation {
            name,
            duration_s,
            delay_s,
            iteration_count,
            direction,
            fill_mode,
            play_state,
            default_timing,
            transform: transform_track,
            translate: translate_track,
            rotate: rotate_track,
            scale: scale_track,
            opacity: opacity_track,
        });
    }
    out
}

fn build_property_track<T: Clone, K>(
    offsets: &BTreeMap<u64, ParsedKeyframeOffset>,
    default_timing: [f64; 4],
    base_value: T,
    mut extract: impl FnMut(&ParsedKeyframeOffset) -> Option<T>,
    mut make: impl FnMut(f64, [f64; 4], T) -> K,
) -> Option<Vec<K>> {
    let mut entries: Vec<(f64, [f64; 4], T)> = Vec::new();
    for entry in offsets.values() {
        if let Some(val) = extract(entry) {
            entries.push((entry.offset, entry.easing.unwrap_or(default_timing), val));
        }
    }
    if entries.is_empty() {
        return None;
    }
    if entries[0].0 > 1e-9 {
        entries.insert(0, (0.0, default_timing, base_value.clone()));
    }
    if entries.last().unwrap().0 < 1.0 - 1e-9 {
        entries.push((1.0, default_timing, base_value));
    }
    Some(
        entries
            .into_iter()
            .map(|(offset, easing, val)| make(offset, easing, val))
            .collect(),
    )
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
