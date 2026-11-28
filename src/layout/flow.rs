//! Used bounds for horizontal block, flex and grid scenes with text.
//!
//! The cascade and scene IR supply the style. The caller supplies intrinsic
//! font measurements, so layout can run at build time on any backend.

use std::{collections::HashMap, fmt};

use taffy::{Point, Rect, TaffyError, prelude::*, util::MaybeResolve};

use crate::{
    SceneSourceGraph,
    ir::{self, IrNode, NodeKind, SceneIr, Typography},
    resolver::{ComputedStyle, ResolvedScene, values::LengthContext},
};

/// Border bounds in viewport CSS pixels, followed by width and height.
pub type FlowBounds = [f32; 4];

/// Shaped advance and positive font extents for a single line of text.
#[derive(Clone, Copy, Debug)]
pub struct TextMetrics {
    pub advance: f32,
    pub ascent: f32,
    pub descent: f32,
}

#[derive(Debug)]
pub struct FlowLayoutError(String);

impl fmt::Display for FlowLayoutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for FlowLayoutError {}

impl From<TaffyError> for FlowLayoutError {
    fn from(error: TaffyError) -> Self {
        Self(error.to_string())
    }
}

/// Compute boxes for the selected scene roots and their flow descendants.
/// Preserves fractional CSS pixels. Fixed roots use the viewport containing
/// block. Out-of-flow descendants are omitted. Inline formatting is bounded
/// to text runs and inline flex children with text, using normal HTML space
/// collapsing, line breaks at spaces and baseline alignment.
pub fn measure_flow(
    scene: &SceneIr,
    resolved: &ResolvedScene,
    source: &SceneSourceGraph,
    roots: &[&str],
    viewport: [f32; 2],
    measure: impl Fn(&Typography, bool, &str) -> TextMetrics,
) -> Result<HashMap<String, FlowBounds>, FlowLayoutError> {
    let mut flow = Flow {
        tree: TaffyTree::new(),
        styles: resolved
            .nodes
            .iter()
            .map(|node| {
                (
                    node.node.dom_path.as_str(),
                    (&node.style, node.node.name.as_deref()),
                )
            })
            .collect(),
        nodes: scene
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect(),
        source_text: source
            .html_nodes
            .iter()
            .filter_map(|node| {
                Some((
                    node.dom_path.as_str(),
                    source.html.contents.get(node.text_range.clone()?)?,
                ))
            })
            .collect(),
        children: HashMap::new(),
        mapped: HashMap::new(),
        measure: &measure,
        lengths: LengthContext {
            viewport: Some((viewport[0], viewport[1])),
            rem: resolved
                .nodes
                .iter()
                .find(|node| node.node.name.as_deref() == Some("html"))
                .and_then(|node| node.style.font_size)
                .unwrap_or(16.0),
            ..LengthContext::default()
        },
    };
    flow.tree.disable_rounding();
    for node in &scene.nodes {
        if let Some(parent) = node.parent_id.as_deref() {
            flow.children.entry(parent).or_default().push(node);
        }
    }
    let viewport_size = Size {
        width: viewport[0],
        height: viewport[1],
    };
    let mut bounds = HashMap::new();
    for root in roots {
        let node = flow
            .nodes
            .get(root)
            .copied()
            .ok_or_else(|| FlowLayoutError(format!("missing layout root {root}")))?;
        let id = flow.build(node)?;
        let wrapper = flow.tree.new_with_children(
            Style {
                display: Display::Block,
                size: viewport_size.map(length),
                ..Style::default()
            },
            &[id],
        )?;
        let mut style = flow.tree.style(id)?.clone();
        let needs_stretched_auto_rows = style.display == Display::Grid
            && style.size.height == auto()
            && style.min_size.height != auto();
        if needs_stretched_auto_rows {
            // Taffy distributes a definite minimum to auto tracks before
            // subtracting border-box insets. Determine the natural grid size,
            // then lay out the tracks with the actual used border-box height.
            let minimum = style.min_size.height;
            style.min_size.height = auto();
            flow.tree.set_style(id, style.clone())?;
            flow.compute(wrapper, viewport_size)?;
            let natural = flow.tree.layout(id)?.size.height;
            let layout = flow.tree.layout(id)?;
            let insets = if style.box_sizing == BoxSizing::ContentBox {
                layout.padding.top
                    + layout.padding.bottom
                    + layout.border.top
                    + layout.border.bottom
            } else {
                0.0
            };
            if let Some(minimum) = minimum.maybe_resolve(Some(viewport_size.height), |_, _| 0.0) {
                style.size.height = length((natural - insets).max(minimum));
            }
            style.min_size.height = minimum;
            flow.tree.set_style(id, style)?;
        }
        flow.compute(wrapper, viewport_size)?;
        flow.collect(id, Point::ZERO, &mut bounds)?;
    }
    Ok(bounds)
}

type Measure<'a> = dyn Fn(&Typography, bool, &str) -> TextMetrics + 'a;

struct Flow<'a> {
    tree: TaffyTree<Inline>,
    styles: HashMap<&'a str, (&'a ComputedStyle, Option<&'a str>)>,
    nodes: HashMap<&'a str, &'a IrNode>,
    source_text: HashMap<&'a str, &'a str>,
    children: HashMap<&'a str, Vec<&'a IrNode>>,
    mapped: HashMap<NodeId, &'a str>,
    measure: &'a Measure<'a>,
    lengths: LengthContext,
}

impl Flow<'_> {
    fn compute(&mut self, wrapper: NodeId, viewport: Size<f32>) -> Result<(), TaffyError> {
        self.tree.compute_layout_with_measure(
            wrapper,
            viewport.map(AvailableSpace::Definite),
            |known, available, _, content, _| {
                let width = known
                    .width
                    .or_else(|| available.width.into_option())
                    .unwrap_or(f32::INFINITY);
                let size = content.map_or(Size::ZERO, |content| content.layout(width).0);
                Size {
                    width: known.width.unwrap_or(size.width),
                    height: known.height.unwrap_or(size.height),
                }
            },
        )
    }

    fn build(&mut self, node: &IrNode) -> Result<NodeId, FlowLayoutError> {
        let children = self
            .children
            .get(node.id.as_str())
            .cloned()
            .unwrap_or_default();
        let style = self.style(node);
        let id = if matches!(node.kind, NodeKind::Text) {
            self.tree.new_leaf_with_context(
                style,
                Inline {
                    atoms: self.words(node, false),
                    strut: self.strut(node),
                },
            )?
        } else if node.layout.display == ir::Display::Block
            && children
                .iter()
                .any(|child| matches!(child.kind, NodeKind::Text))
            && children.iter().all(|child| {
                matches!(child.kind, NodeKind::Text)
                    || child.layout.display == ir::Display::InlineFlex
            })
        {
            let mut atoms = Vec::new();
            for child in children {
                if child.kind == NodeKind::Text {
                    atoms.extend(self.words(child, true));
                } else {
                    atoms.push(self.inline_flex(child)?);
                }
            }
            self.tree.new_leaf_with_context(
                style,
                Inline {
                    atoms,
                    strut: self.strut(node),
                },
            )?
        } else {
            let ids = children
                .into_iter()
                .filter(|child| {
                    !matches!(
                        child.layout.position,
                        ir::Position::Absolute | ir::Position::Fixed
                    )
                })
                .map(|child| self.build(child))
                .collect::<Result<Vec<_>, _>>()?;
            self.tree.new_with_children(style, &ids)?
        };
        self.mapped
            .insert(id, self.nodes[node.id.as_str()].id.as_str());
        Ok(id)
    }

    fn strut(&self, node: &IrNode) -> [f32; 2] {
        node.typography.as_ref().map_or([0.0; 2], |typography| {
            let metrics = (self.measure)(typography, self.italic(node), "");
            line_extents(typography, metrics)
        })
    }

    fn italic(&self, node: &IrNode) -> bool {
        self.computed(node)
            .and_then(|style| style.font_style.as_deref())
            .is_some_and(|style| matches!(style, "italic" | "oblique"))
    }

    fn computed(&self, node: &IrNode) -> Option<&ComputedStyle> {
        // Individual text nodes inherit typography from their owner.
        let owner = if node.kind == NodeKind::Text {
            node.parent_id
                .as_deref()
                .and_then(|id| self.nodes.get(id).copied())
                .unwrap_or(node)
        } else {
            node
        };
        self.styles
            .get(owner.source.dom_path.as_str())
            .map(|(style, _)| *style)
    }

    fn words(&self, node: &IrNode, record_bounds: bool) -> Vec<Atom> {
        let (Some(content), Some(typography)) = (&node.text_content, &node.typography) else {
            return Vec::new();
        };
        let italic = self.italic(node);
        let metrics = (self.measure)(typography, italic, "");
        let [above, below] = line_extents(typography, metrics);
        let mut atoms = Vec::new();
        let mut add = |text: &str, space: bool| {
            atoms.push(Atom {
                id: record_bounds.then(|| node.id.clone()),
                width: (self.measure)(typography, italic, text).advance,
                above,
                below,
                paint_above: metrics.ascent,
                height: metrics.ascent + metrics.descent,
                margin: [0.0; 2],
                space,
            });
        };
        let content = self
            .source_text
            .get(node.source.dom_path.as_str())
            .copied()
            .unwrap_or(content);
        if record_bounds
            && content
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_whitespace)
        {
            add(" ", true);
        }
        for (index, word) in content.split_ascii_whitespace().enumerate() {
            if index > 0 {
                add(" ", true);
            }
            add(word, false);
        }
        if record_bounds
            && content
                .as_bytes()
                .last()
                .is_some_and(u8::is_ascii_whitespace)
        {
            add(" ", true);
        }
        atoms
    }

    fn inline_flex(&self, node: &IrNode) -> Result<Atom, FlowLayoutError> {
        let children = self
            .children
            .get(node.id.as_str())
            .map_or(&[][..], Vec::as_slice);
        let [child] = children else {
            return Err(FlowLayoutError(format!(
                "inline flex {} needs one text child",
                node.id
            )));
        };
        if child.kind != NodeKind::Text {
            return Err(FlowLayoutError(format!(
                "inline flex {} needs a text child",
                node.id
            )));
        }
        let (Some(text), Some(typography)) = (&child.text_content, &node.typography) else {
            return Err(FlowLayoutError(format!(
                "inline flex {} missing text or typography",
                node.id
            )));
        };
        let metrics = (self.measure)(typography, self.italic(node), text);
        let [above, below] = line_extents(typography, metrics);
        let layout = &node.layout;
        let border = node
            .paint
            .border
            .as_ref()
            .map_or(0.0, |border| border.width);
        let top = layout.padding.top + border;
        let bottom = layout.padding.bottom + border;
        let horizontal = layout.padding.left + layout.padding.right + 2.0 * border;
        let specified = |value: Option<f32>, inset, natural| {
            value.map_or(natural + inset, |value| {
                if layout.box_sizing == ir::BoxSizing::ContentBox {
                    value + inset
                } else {
                    value.max(inset)
                }
            })
        };
        let width = specified(layout.width, horizontal, metrics.advance);
        let height = specified(layout.height, top + bottom, above + below);
        let baseline = top + above + (height - top - bottom - above - below) / 2.0;
        Ok(Atom {
            id: Some(node.id.clone()),
            width,
            above: baseline + layout.margin.top,
            below: height - baseline + layout.margin.bottom,
            paint_above: baseline,
            height,
            margin: [layout.margin.left, layout.margin.right],
            space: false,
        })
    }

    fn style(&self, node: &IrNode) -> Style {
        let layout = &node.layout;
        let style = self.computed(node);
        let lengths = LengthContext {
            em: style.map_or(16.0, |style| style.used_box_style.font_size()),
            ..self.lengths
        };
        let raw = |name| {
            style
                .and_then(|style| style.used_box_style.properties.get(name))
                .map(String::as_str)
        };
        let dimension = |name, fallback: Option<f32>| {
            raw(name)
                .and_then(|value| {
                    if let Ok(ratio) = value.strip_suffix('%')?.trim().parse::<f32>() {
                        return Some(percent(ratio / 100.0));
                    }
                    None
                })
                .or_else(|| {
                    raw(name)
                        .and_then(|value| lengths.pixels(value))
                        .map(length)
                })
                .or_else(|| fallback.map(length))
                .unwrap_or(auto())
        };
        let margin = |name, fallback| match raw(name) {
            Some("auto") => auto(),
            _ => length(fallback),
        };
        let grid = layout.grid.as_ref();
        let track = |value: Option<&str>| {
            value
                .and_then(|value| value.strip_suffix("fr")?.parse::<f32>().ok())
                .map(fr)
        };
        let tracks = |count: Option<u16>, authored| {
            if let Some(count) = count {
                vec![fr(1.0); usize::from(count)]
            } else {
                track(authored).into_iter().collect()
            }
        };
        let border = node
            .paint
            .border
            .as_ref()
            .map_or(0.0, |border| border.width);
        let default_block_margin = self
            .styles
            .get(node.source.dom_path.as_str())
            .and_then(|(_, tag)| match tag.as_deref() {
                Some("h1") => Some(0.67),
                Some("h2") => Some(0.83),
                Some("h3") => Some(1.0),
                Some("h4" | "p" | "ul" | "ol") => Some(1.0),
                _ => None,
            })
            .unwrap_or_default()
            * lengths.em;
        let block_margin = |name, fallback| {
            margin(
                name,
                if raw(name).is_none() {
                    default_block_margin
                } else {
                    fallback
                },
            )
        };
        let gap = layout.gap.unwrap_or_default();
        Style {
            display: match layout.display {
                ir::Display::Block => Display::Block,
                ir::Display::Flex | ir::Display::InlineFlex => Display::Flex,
                ir::Display::Grid => Display::Grid,
            },
            position: match layout.position {
                ir::Position::Absolute | ir::Position::Fixed => Position::Absolute,
                _ => Position::Relative,
            },
            inset: Rect {
                left: layout.left.map_or(auto(), length),
                right: layout.right.map_or(auto(), length),
                top: layout.top.map_or(auto(), length),
                bottom: layout.bottom.map_or(auto(), length),
            },
            box_sizing: match layout.box_sizing {
                ir::BoxSizing::BorderBox => BoxSizing::BorderBox,
                ir::BoxSizing::ContentBox => BoxSizing::ContentBox,
            },
            size: Size {
                width: dimension("width", layout.width),
                height: dimension("height", layout.height),
            },
            min_size: Size {
                width: dimension("min-width", layout.min_width),
                height: dimension("min-height", layout.min_height),
            },
            max_size: Size {
                width: dimension("max-width", None),
                height: dimension("max-height", None),
            },
            aspect_ratio: layout.aspect_ratio.map(|ratio| ratio as f32),
            padding: edges(&layout.padding),
            border: Rect {
                top: border,
                right: border,
                bottom: border,
                left: border,
            }
            .map(length),
            margin: Rect {
                left: margin("margin-left", layout.margin.left),
                right: margin("margin-right", layout.margin.right),
                top: block_margin("margin-top", layout.margin.top),
                bottom: block_margin("margin-bottom", layout.margin.bottom),
            },
            flex_direction: match layout.flex_direction {
                Some(ir::FlexDirection::Column) => FlexDirection::Column,
                _ => FlexDirection::Row,
            },
            flex_wrap: match layout.flex_wrap {
                Some(ir::FlexWrap::Wrap) => FlexWrap::Wrap,
                Some(ir::FlexWrap::WrapReverse) => FlexWrap::WrapReverse,
                _ => FlexWrap::NoWrap,
            },
            align_items: layout.align_items.as_ref().map(|_| AlignItems::Center),
            align_self: match layout.align_self {
                Some(ir::AlignSelf::Center) => Some(AlignSelf::Center),
                Some(ir::AlignSelf::FlexStart) => Some(AlignSelf::FlexStart),
                Some(ir::AlignSelf::End) => Some(AlignSelf::End),
                _ => None,
            },
            justify_content: match layout.justify_content {
                Some(ir::JustifyContent::Center) => Some(JustifyContent::Center),
                Some(ir::JustifyContent::SpaceBetween) => Some(JustifyContent::SpaceBetween),
                _ => None,
            },
            gap: Size {
                width: length(
                    raw("column-gap")
                        .and_then(|value| lengths.pixels(value))
                        .unwrap_or(gap),
                ),
                height: length(
                    raw("row-gap")
                        .and_then(|value| lengths.pixels(value))
                        .unwrap_or(gap),
                ),
            },
            grid_template_columns: tracks(
                grid.and_then(|grid| grid.columns),
                raw("grid-template-columns"),
            ),
            grid_template_rows: tracks(grid.and_then(|grid| grid.rows), raw("grid-template-rows")),
            grid_row: grid.and_then(|grid| grid.row_start).map_or(auto(), line),
            grid_column: grid.and_then(|grid| grid.column_start).map_or(auto(), line),
            ..Style::default()
        }
    }

    fn collect(
        &self,
        id: NodeId,
        offset: Point<f32>,
        bounds: &mut HashMap<String, FlowBounds>,
    ) -> Result<(), FlowLayoutError> {
        let layout = self.tree.layout(id)?;
        let origin = offset + layout.location;
        bounds.insert(
            self.mapped[&id].to_owned(),
            [origin.x, origin.y, layout.size.width, layout.size.height],
        );
        if let Some(content) = self.tree.get_node_context(id) {
            let dx = origin.x + layout.padding.left + layout.border.left;
            let dy = origin.y + layout.padding.top + layout.border.top;
            let width =
                layout.size.width - (dx - origin.x) - layout.padding.right - layout.border.right;
            for (id, [x, y, width, height]) in content.layout(width).1 {
                bounds.insert(id, [dx + x, dy + y, width, height]);
            }
        }
        for child in self.tree.children(id)? {
            self.collect(child, origin, bounds)?;
        }
        Ok(())
    }
}

fn edges(inset: &ir::EdgeInset) -> Rect<LengthPercentage> {
    Rect {
        top: inset.top,
        right: inset.right,
        bottom: inset.bottom,
        left: inset.left,
    }
    .map(length)
}

fn line_extents(typography: &Typography, metrics: TextMetrics) -> [f32; 2] {
    let natural = metrics.ascent + metrics.descent;
    let height = match typography.line_height {
        ir::LineHeight::Length { value } => value,
        _ => natural,
    };
    let leading = (height - natural) / 2.0;
    [metrics.ascent + leading, metrics.descent + leading]
}

struct Inline {
    atoms: Vec<Atom>,
    strut: [f32; 2],
}

struct Atom {
    id: Option<String>,
    width: f32,
    above: f32,
    below: f32,
    paint_above: f32,
    height: f32,
    margin: [f32; 2],
    space: bool,
}

impl Atom {
    fn advance(&self) -> f32 {
        self.width + self.margin.iter().sum::<f32>()
    }
}

impl Inline {
    fn layout(&self, width: f32) -> (Size<f32>, HashMap<String, FlowBounds>) {
        let mut bounds = HashMap::new();
        let mut pending = None;
        let mut line = Vec::new();
        let mut used: f32 = 0.0;
        let mut max_width: f32 = 0.0;
        let mut top = 0.0;
        for atom in &self.atoms {
            if atom.space {
                pending = Some(atom);
                continue;
            }
            let next = atom.advance();
            let space = pending.take().filter(|_| !line.is_empty());
            if !line.is_empty()
                && used + space.map_or(0.0, Atom::advance) + next > width + 0.001
                && (space.is_some()
                    || atom.id.as_ref().is_some_and(|id| {
                        line.last()
                            .is_some_and(|last: &&Atom| last.id.as_ref() != Some(id))
                    }))
            {
                top += self.place_line(&line, top, &mut bounds);
                max_width = max_width.max(used);
                used = 0.0;
                line.clear();
            } else if let Some(space) = space {
                used += space.advance();
                line.push(space);
            }
            used += next;
            line.push(atom);
        }
        if !line.is_empty() {
            top += self.place_line(&line, top, &mut bounds);
            max_width = max_width.max(used);
        }
        (
            Size {
                width: max_width,
                height: top,
            },
            bounds,
        )
    }

    fn place_line(
        &self,
        line: &[&Atom],
        top: f32,
        bounds: &mut HashMap<String, FlowBounds>,
    ) -> f32 {
        let [above, below] = self.strut;
        let above = line.iter().fold(above, |above, atom| above.max(atom.above));
        let below = line.iter().fold(below, |below, atom| below.max(atom.below));
        let mut left = 0.0;
        for atom in line {
            if let Some(id) = &atom.id {
                let x = left + atom.margin[0];
                let y = top + above - atom.paint_above;
                bounds
                    .entry(id.clone())
                    .and_modify(|bounds| {
                        let right = (x + atom.width).max(bounds[0] + bounds[2]);
                        let bottom = (y + atom.height).max(bounds[1] + bounds[3]);
                        bounds[0] = bounds[0].min(x);
                        bounds[1] = bounds[1].min(y);
                        bounds[2] = right - bounds[0];
                        bounds[3] = bottom - bounds[1];
                    })
                    .or_insert([x, y, atom.width, atom.height]);
            }
            left += atom.advance();
        }
        above + below
    }
}
