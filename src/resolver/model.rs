use std::collections::BTreeMap;

use crate::ir::{
    FlexWrap, LetterSpacing, TextAlign,
    paint::{Color, Decoration, InteractionPaint, StatePaint},
};

/// Cascaded physical sizing and positioning values for the bounded box layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsedBoxStyle {
    pub(crate) properties: BTreeMap<String, String>,
    pub(crate) font_size: Option<f32>,
    pub(crate) inset: Option<Box<super::inset::Cascade>>,
    pub(crate) ratio_origin: Option<(usize, usize)>,
    pub(crate) ratio_loss: Option<&'static str>,
}

impl UsedBoxStyle {
    pub fn font_size(&self) -> f32 {
        self.font_size.unwrap_or(16.0)
    }
}

/// Source-resolved presentation of a native range control's thumb.
#[derive(Debug, Clone, PartialEq)]
pub struct RangeThumb {
    pub width: Option<f32>,
    pub background_color: Option<Color>,
}

/// Fully resolved CSS properties for a single HTML element node in the v0.1 subset.
///
/// All lengths are in CSS pixels (`f32`). Colors are normalized lowercase hex strings.
/// Inherited properties that were not explicitly set carry the parent's resolved value.
/// `None` for optional properties means the property was neither declared nor inherited.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    // --- Position / layout ---
    /// CSS `position`. Initial value: `"static"`.
    pub position: String,
    /// CSS `display`. Initial value: `"block"`.
    pub display: String,
    /// CSS `box-sizing`. Initial value: `"content-box"`.
    pub box_sizing: String,
    /// CSS `top` in pixels. Present only when `position` is `"absolute"`.
    pub top: Option<f32>,
    /// CSS `right` in pixels.
    pub right: Option<f32>,
    /// CSS `bottom` in pixels.
    pub bottom: Option<f32>,
    /// CSS `left` in pixels. Present only when `position` is `"absolute"`.
    pub left: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
    /// Preferred width-to-height ratio for the supported native layout subset.
    pub aspect_ratio: Option<f64>,

    // --- Box model edges ---
    pub margin_top: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub padding_top: f32,
    pub padding_right: f32,
    pub padding_bottom: f32,
    pub padding_left: f32,

    // --- Flex ---
    pub flex_direction: Option<String>,
    pub flex_wrap: Option<FlexWrap>,
    pub align_items: Option<String>,
    pub justify_content: Option<String>,
    pub align_self: Option<String>,
    pub gap: Option<f32>,
    /// Single-cell grid items can share a cell and align independently.
    pub grid_template: Option<String>,
    pub grid_area: Option<String>,

    // --- Paint ---
    pub background_color: Option<String>,
    pub border_width: f32,
    pub border_color: Option<String>,
    pub border_radius: f32,
    pub cursor: Option<String>,
    pub paint_effects: BTreeMap<String, String>,
    pub paint_placement: BTreeMap<String, String>,
    /// Cascaded CSS values consumed by the bounded 3D compiler projection.
    pub projection_properties: BTreeMap<String, String>,
    /// Winning `(rule_id, declaration_index)` for each cascaded property.
    pub(crate) declaration_origins: BTreeMap<String, (usize, usize)>,
    /// Cascaded projection properties of generated pseudo-elements.
    pub decoration_projection_properties: BTreeMap<String, BTreeMap<String, String>>,
    pub used_box_style: UsedBoxStyle,
    pub decoration_box_styles: BTreeMap<String, UsedBoxStyle>,
    pub decorations: Vec<Decoration>,
    pub interaction: Option<InteractionPaint>,
    pub checked_paint: StatePaint,
    /// Source node ID and background while that radio is selected.
    pub(crate) radio_background: Option<(usize, Color)>,
    pub appearance_none: bool,
    pub range_thumb: Option<RangeThumb>,

    // --- Typography — inheritable ---
    pub color: Option<String>,
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub font_style: Option<String>,
    pub font_weight: Option<u16>,
    /// Raw CSS `line-height` value, e.g. `"normal"` or `"24px"`.
    pub line_height: Option<String>,
    pub text_align: Option<TextAlign>,
    pub letter_spacing: Option<LetterSpacing>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            position: "static".to_owned(),
            display: "block".to_owned(),
            box_sizing: "content-box".to_owned(),
            top: None,
            right: None,
            bottom: None,
            left: None,
            width: None,
            height: None,
            min_width: None,
            min_height: None,
            aspect_ratio: None,
            margin_top: 0.0,
            margin_right: 0.0,
            margin_bottom: 0.0,
            margin_left: 0.0,
            padding_top: 0.0,
            padding_right: 0.0,
            padding_bottom: 0.0,
            padding_left: 0.0,
            flex_direction: None,
            flex_wrap: None,
            align_items: None,
            justify_content: None,
            align_self: None,
            gap: None,
            grid_template: None,
            grid_area: None,
            background_color: None,
            border_width: 0.0,
            border_color: None,
            border_radius: 0.0,
            cursor: None,
            paint_effects: BTreeMap::new(),
            paint_placement: BTreeMap::new(),
            projection_properties: BTreeMap::new(),
            declaration_origins: BTreeMap::new(),
            decoration_projection_properties: BTreeMap::new(),
            used_box_style: UsedBoxStyle::default(),
            decoration_box_styles: BTreeMap::new(),
            decorations: Vec::new(),
            interaction: None,
            checked_paint: StatePaint::default(),
            radio_background: None,
            appearance_none: false,
            range_thumb: None,
            color: None,
            font_family: None,
            font_size: None,
            font_style: None,
            font_weight: None,
            line_height: None,
            text_align: None,
            letter_spacing: None,
        }
    }
}
