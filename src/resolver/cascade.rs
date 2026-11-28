use crate::ir::{FlexWrap, LetterSpacing, TextAlign};

use super::inset::{SIDES, pixels};
use super::model::{ComputedStyle, UsedBoxStyle};
use super::values::{LengthContext, value_parts};

pub(crate) fn split_important(value: &str) -> (&str, bool) {
    match value.rsplit_once('!') {
        Some((value, annotation)) if annotation.trim_ascii().eq_ignore_ascii_case("important") => {
            (value.trim_ascii_end(), true)
        }
        _ => (value, false),
    }
}

/// Apply a single CSS declaration to `style`, expanding shorthands in place.
///
/// Unknown or unsupported properties are silently ignored; diagnostics are
/// the responsibility of `DIA-01`. Text alignment and letter spacing defer
/// `inherit` and `unset` to the inheritance pass in `resolve_scene`.
#[cfg(test)]
pub fn apply_declaration(style: &mut ComputedStyle, property: &str, value: &str) {
    apply_with_lengths(style, property, value, LengthContext::default());
}

pub(super) fn apply_with_lengths(
    style: &mut ComputedStyle,
    property: &str,
    value: &str,
    lengths: LengthContext,
) {
    let value = value.trim();
    for (prefix, start, end) in [
        ("margin-inline", "margin-left", "margin-right"),
        ("margin-block", "margin-top", "margin-bottom"),
        ("padding-inline", "padding-left", "padding-right"),
        ("padding-block", "padding-top", "padding-bottom"),
    ] {
        if property == prefix {
            let mut parts = value_parts(value);
            if let Some(first) = parts.next() {
                let second = parts.next().unwrap_or(first);
                if parts.next().is_none() {
                    apply_with_lengths(style, start, first, lengths);
                    apply_with_lengths(style, end, second, lengths);
                }
            }
            return;
        }
        if let Some(side) = property.strip_prefix(prefix) {
            match side {
                "-start" => return apply_with_lengths(style, start, value, lengths),
                "-end" => return apply_with_lengths(style, end, value, lengths),
                _ => {}
            }
        }
    }
    if property == "inset" {
        if let Some(edges) = edge_values(value) {
            for (side, length) in SIDES.into_iter().zip(edges) {
                apply_with_lengths(style, side, length, lengths);
            }
        }
        return;
    }
    record_box_property(&mut style.used_box_style, property, value);
    if value == "inherit" && !matches!(property, "text-align" | "letter-spacing") {
        return;
    }

    let offset = match property {
        "top" => Some(&mut style.top),
        "right" => Some(&mut style.right),
        "bottom" => Some(&mut style.bottom),
        "left" => Some(&mut style.left),
        _ => None,
    };
    if let Some(offset) = offset {
        *offset = lengths.pixels(value).or_else(|| pixels(lengths, value));
        style.paint_placement.insert(
            property.to_owned(),
            offset.map_or_else(|| value.to_owned(), |pixels| format!("{pixels}px")),
        );
        return;
    }
    if matches!(
        property,
        "width"
            | "height"
            | "aspect-ratio"
            | "z-index"
            | "border-top-right-radius"
            | "border-bottom-left-radius"
    ) {
        let positioned = lengths
            .pixels(value)
            .map_or_else(|| value.to_owned(), |value| format!("{value}px"));
        style
            .paint_placement
            .insert(property.to_owned(), positioned);
    }

    // The planar sampler uses a supported transition shorthand only when
    // no winning longhand overrides it.
    if property == "transition" {
        style
            .projection_properties
            .retain(|key, _| !key.starts_with("transition-"));
    }
    if property == "animation" {
        style
            .projection_properties
            .retain(|key, _| !key.starts_with("animation-"));
    }
    if property == "border-radius" {
        for corner in [
            "border-top-left-radius",
            "border-top-right-radius",
            "border-bottom-right-radius",
            "border-bottom-left-radius",
        ] {
            style.projection_properties.remove(corner);
        }
    }
    if matches!(
        property,
        "margin"
            | "backface-visibility"
            | "color"
            | "background-color"
            | "border-radius"
            | "border-top-left-radius"
            | "border-top-right-radius"
            | "border-bottom-right-radius"
            | "border-bottom-left-radius"
            | "overflow"
            | "overflow-x"
            | "overflow-y"
            | "visibility"
            | "pointer-events"
            | "outline"
            | "outline-color"
            | "outline-style"
            | "outline-width"
            | "clip"
            | "clip-path"
            | "isolation"
            | "contain"
            | "container-type"
            | "content-visibility"
            | "will-change"
            | "mask-image"
            | "background-attachment"
            | "background-clip"
            | "background-origin"
            | "perspective"
            | "perspective-origin"
            | "transform"
            | "transform-origin"
            | "transform-style"
            | "translate"
            | "rotate"
            | "scale"
            | "z-index"
            | "transition"
            | "transition-delay"
            | "transition-duration"
            | "transition-property"
            | "transition-timing-function"
            | "transition-behavior"
            | "animation"
            | "animation-name"
            | "animation-duration"
            | "animation-timing-function"
            | "animation-delay"
            | "animation-iteration-count"
            | "animation-direction"
            | "animation-fill-mode"
            | "animation-play-state"
    ) {
        style
            .projection_properties
            .insert(property.to_owned(), value.to_owned());
    }

    match property {
        // --- Shorthands ---
        "margin" => expand_edges(
            &mut style.margin_top,
            &mut style.margin_right,
            &mut style.margin_bottom,
            &mut style.margin_left,
            value,
            lengths,
        ),
        "padding" => expand_edges(
            &mut style.padding_top,
            &mut style.padding_right,
            &mut style.padding_bottom,
            &mut style.padding_left,
            value,
            lengths,
        ),
        "background" => {
            for property in [
                "background-color",
                "background-attachment",
                "background-clip",
                "background-origin",
            ] {
                style.projection_properties.remove(property);
            }
            style.background_color = parse_color(value);
            if let Some(color) = &style.background_color {
                style
                    .projection_properties
                    .insert("background-color".to_owned(), color.clone());
            }
            style
                .paint_effects
                .retain(|name, _| !name.starts_with("background"));
            if style.background_color.is_none() && value != "none" {
                style
                    .paint_effects
                    .insert(property.to_owned(), value.to_owned());
            }
        }
        "border" => expand_border(style, value, lengths),
        "appearance" => style.appearance_none = value == "none",

        // --- Position / layout longhands ---
        "position" => style.position = value.to_owned(),
        "display" => style.display = value.to_owned(),
        "box-sizing" => style.box_sizing = value.to_owned(),
        "width" => style.width = lengths.pixels(value),
        "height" => style.height = lengths.pixels(value),
        "min-width" => style.min_width = lengths.pixels(value),
        "min-height" => style.min_height = lengths.pixels(value),

        // --- Box model longhands ---
        "margin-top" => style.margin_top = lengths.pixels(value).unwrap_or(0.0),
        "margin-right" => style.margin_right = lengths.pixels(value).unwrap_or(0.0),
        "margin-bottom" => style.margin_bottom = lengths.pixels(value).unwrap_or(0.0),
        "margin-left" => style.margin_left = lengths.pixels(value).unwrap_or(0.0),
        "padding-top" => style.padding_top = lengths.pixels(value).unwrap_or(0.0),
        "padding-right" => style.padding_right = lengths.pixels(value).unwrap_or(0.0),
        "padding-bottom" => style.padding_bottom = lengths.pixels(value).unwrap_or(0.0),
        "padding-left" => style.padding_left = lengths.pixels(value).unwrap_or(0.0),

        // --- Flex ---
        "flex-direction" => style.flex_direction = Some(value.to_owned()),
        "flex-wrap" => {
            if let Some(wrap) = FlexWrap::from_css_keyword(value) {
                style.flex_wrap = Some(wrap);
            }
        }
        "align-items" => style.align_items = Some(value.to_owned()),
        "justify-content" => style.justify_content = Some(value.to_owned()),
        "align-self" => style.align_self = Some(value.to_owned()),
        "gap" => style.gap = lengths.pixels(value),
        "grid-template" => style.grid_template = Some(value.to_owned()),
        "grid-area" => style.grid_area = Some(value.to_owned()),

        // --- Paint longhands ---
        "background-color" => style.background_color = parse_color(value),
        "background-image"
        | "background-position"
        | "background-size"
        | "background-repeat"
        | "background-blend-mode"
        | "backdrop-filter"
        | "box-shadow"
        | "filter"
        | "opacity"
        | "content"
        | "mask"
        | "mask-size"
        | "mask-mode"
        | "mask-clip"
        | "mask-composite"
        | "mask-repeat"
        | "mix-blend-mode"
        | "text-decoration"
        | "white-space" => {
            style
                .paint_effects
                .insert(property.to_owned(), value.to_owned());
        }
        "border-width" => style.border_width = lengths.pixels(value).unwrap_or(0.0),
        "border-color" => style.border_color = parse_color(value),
        "border-radius" => style.border_radius = lengths.pixels(value).unwrap_or(0.0),
        "cursor" => style.cursor = Some(value.to_owned()),

        // --- Typography — inheritable ---
        "color" => style.color = parse_color(value),
        "font-style" if matches!(value, "normal" | "italic" | "oblique") => {
            style.font_style = Some(value.to_owned());
        }
        "font-family" => style.font_family = Some(value.to_owned()),
        "font-size" => style.font_size = lengths.pixels(value),
        "font-weight" => {
            style.font_weight = match value {
                "normal" => Some(400),
                "bold" => Some(700),
                _ => value.parse::<u16>().ok(),
            }
        }
        "text-align" => {
            if value.eq_ignore_ascii_case("inherit") || value.eq_ignore_ascii_case("unset") {
                style.text_align = None;
            } else if let Some(alignment) = TextAlign::from_css_keyword(value) {
                style.text_align = Some(alignment);
            }
        }
        "letter-spacing" => {
            if let Some(spacing) = parse_letter_spacing(value, lengths) {
                style.letter_spacing = spacing;
            }
        }
        "line-height" => {
            style.line_height = Some(
                lengths
                    .pixels(value)
                    .map_or_else(|| value.to_owned(), |height| format!("{height}px")),
            );
        }

        // Unknown properties are silently ignored (DIA-01 handles diagnostics)
        _ => {}
    }
}

/// Propagate inheritable typography fields from `parent` into `child` for any
/// field that is still `None` after cascade.
pub fn apply_inheritance(child: &mut ComputedStyle, parent: &ComputedStyle) {
    if child.color.is_none() {
        child.color = parent.color.clone();
    }
    if child.font_family.is_none() {
        child.font_family = parent.font_family.clone();
    }
    if child.font_style.is_none() {
        child.font_style = parent.font_style.clone();
    }
    if child.font_size.is_none() {
        child.font_size = parent.font_size;
    }
    if child.font_weight.is_none() {
        child.font_weight = parent.font_weight;
    }
    if child.line_height.is_none() {
        child.line_height = parent.line_height.clone();
    }
    if child.text_align.is_none() {
        child.text_align = parent.text_align;
    }
    if child.letter_spacing.is_none() {
        child.letter_spacing = parent.letter_spacing;
    }
}

// ---------------------------------------------------------------------------
// Value parsers
// ---------------------------------------------------------------------------

pub(crate) fn supports_letter_spacing(value: &str) -> bool {
    parse_letter_spacing(value, LengthContext::default()).is_some()
}

fn parse_letter_spacing(value: &str, lengths: LengthContext) -> Option<Option<LetterSpacing>> {
    let lowercase = value.trim().to_ascii_lowercase();
    let (number, unit) = match lowercase.as_str() {
        "inherit" | "unset" => return Some(None),
        "normal" | "initial" => return Some(Some(LetterSpacing::Normal)),
        value => ["rem", "em", "px"]
            .into_iter()
            .find_map(|unit| value.strip_suffix(unit).map(|number| (number, unit)))
            .unwrap_or((value, "")),
    };
    let number: f32 = number.parse().ok()?;
    let value = match unit {
        "rem" => number * lengths.rem,
        "em" => number * lengths.em,
        "px" => number,
        _ if number == 0.0 => 0.0,
        _ => return None,
    };
    value
        .is_finite()
        .then_some(Some(LetterSpacing::Length { value }))
}

/// Parse a CSS pixel length into an `f32`. Accepts `"0"`, `"8px"`, `"320px"`.
/// Returns `None` for non-pixel values or parse failures.
#[cfg(test)]
pub fn parse_px(value: &str) -> Option<f32> {
    let s = value.trim();
    if s == "0" {
        return Some(0.0);
    }
    s.strip_suffix("px")
        .and_then(|n| n.trim().parse::<f32>().ok())
}

/// Convert supported solid CSS colors into hex, including optional alpha.
pub fn parse_color(value: &str) -> Option<String> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("white") {
        return Some("#ffffff".to_owned());
    }
    if value.eq_ignore_ascii_case("black") {
        return Some("#000000".to_owned());
    }
    if let Some(hex) = value.strip_prefix('#') {
        return (matches!(hex.len(), 3 | 4 | 6 | 8)
            && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase());
    }
    if value == "transparent" {
        return Some("#00000000".to_owned());
    }
    if value.starts_with("color-mix(") {
        let [r, g, b, a] = crate::paint::solid_mix(value)?;
        return Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"));
    }
    if let Some(args) = value
        .strip_prefix("rgb(")
        .or_else(|| value.strip_prefix("rgba("))
        .and_then(|value| value.strip_suffix(')'))
    {
        return parse_rgb_color(args);
    }
    let args = value
        .strip_prefix("hsl(")
        .or_else(|| value.strip_prefix("hsla("))?
        .strip_suffix(')')?;
    let parts: Vec<_> = args
        .split(|ch: char| ch.is_ascii_whitespace() || ch == ',' || ch == '/')
        .filter(|part| !part.is_empty())
        .collect();
    let (hue, saturation, lightness, alpha) = match parts.as_slice() {
        [h, s, l] => (*h, *s, *l, "1"),
        [h, s, l, a] => (*h, *s, *l, *a),
        _ => return None,
    };
    let ratio = |value: &str| -> Option<f32> {
        Some(
            value
                .strip_suffix('%')
                .unwrap_or(value)
                .parse::<f32>()
                .ok()?
                / 100.0,
        )
    };
    let hue = hue.trim_end_matches("deg").parse::<f32>().ok()?;
    let saturation = ratio(saturation)?.clamp(0.0, 1.0);
    let lightness = ratio(lightness)?.clamp(0.0, 1.0);
    let alpha = alpha
        .parse::<f32>()
        .ok()
        .or_else(|| ratio(alpha))?
        .clamp(0.0, 1.0);
    if ![hue, saturation, lightness, alpha]
        .iter()
        .all(|channel| channel.is_finite())
    {
        return None;
    }
    let channel = |offset: f32| {
        let k = (offset + hue / 30.0).rem_euclid(12.0);
        let chroma = saturation * lightness.min(1.0 - lightness);
        let channel = lightness - chroma * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (channel * 255.0).round() as u8
    };
    let mut hex = format!(
        "#{:02x}{:02x}{:02x}",
        channel(0.0),
        channel(8.0),
        channel(4.0)
    );
    if alpha < 1.0 {
        use std::fmt::Write;
        write!(&mut hex, "{:02x}", (alpha * 255.0).round() as u8).unwrap();
    }
    Some(hex)
}

fn parse_rgb_color(args: &str) -> Option<String> {
    let parts: Vec<_> = if args.contains(',') {
        if args.contains('/') {
            return None;
        }
        args.split(',').map(str::trim).collect()
    } else {
        args.split(|ch: char| ch.is_ascii_whitespace() || ch == '/')
            .filter(|part| !part.is_empty())
            .collect()
    };
    let channel = |value: &str, maximum: f32| -> Option<u8> {
        let ratio = if let Some(percent) = value.strip_suffix('%') {
            percent.parse::<f32>().ok()? / 100.0
        } else {
            value.parse::<f32>().ok()? / maximum
        };
        ratio
            .is_finite()
            .then(|| (ratio.clamp(0.0, 1.0) * 255.0).round() as u8)
    };
    let [r, g, b, alpha] = match parts.as_slice() {
        [r, g, b] => [*r, *g, *b, "1"],
        [r, g, b, alpha] => [*r, *g, *b, *alpha],
        _ => return None,
    };
    let (r, g, b, a) = (
        channel(r, 255.0)?,
        channel(g, 255.0)?,
        channel(b, 255.0)?,
        channel(alpha, 1.0)?,
    );
    if a < 255 {
        Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
    } else {
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

// ---------------------------------------------------------------------------
// Shorthand helpers
// ---------------------------------------------------------------------------

pub(super) fn edge_values(value: &str) -> Option<[&str; 4]> {
    let mut values = value_parts(value);
    let top = values.next()?;
    let right = values.next().unwrap_or(top);
    let bottom = values.next().unwrap_or(top);
    let left = values.next().unwrap_or(right);
    values
        .next()
        .is_none()
        .then_some([top, right, bottom, left])
}

fn record_box_property(style: &mut UsedBoxStyle, property: &str, value: &str) {
    let sides = match property {
        "margin" => ["margin-top", "margin-right", "margin-bottom", "margin-left"],
        "padding" => [
            "padding-top",
            "padding-right",
            "padding-bottom",
            "padding-left",
        ],
        _ => {
            if matches!(
                property,
                "position"
                    | "display"
                    | "box-sizing"
                    | "grid-template-columns"
                    | "grid-template-rows"
                    | "width"
                    | "height"
                    | "min-width"
                    | "min-height"
                    | "max-width"
                    | "max-height"
                    | "aspect-ratio"
                    | "top"
                    | "right"
                    | "bottom"
                    | "left"
                    | "margin-top"
                    | "margin-right"
                    | "margin-bottom"
                    | "margin-left"
                    | "padding-top"
                    | "padding-right"
                    | "padding-bottom"
                    | "padding-left"
                    | "align-content"
                    | "align-items"
                    | "align-self"
                    | "justify-content"
                    | "gap"
                    | "column-gap"
                    | "row-gap"
                    | "order"
                    | "flex"
                    | "flex-flow"
                    | "flex-grow"
                    | "flex-shrink"
                    | "flex-basis"
                    | "flex-direction"
                    | "flex-wrap"
            ) || (property.starts_with("border")
                && !property.ends_with("-radius")
                && !property.ends_with("color"))
            {
                style
                    .properties
                    .insert(property.to_owned(), value.to_owned());
            }
            return;
        }
    };
    if let Some(edges) = edge_values(value) {
        style.properties.extend(
            sides
                .into_iter()
                .zip(edges)
                .map(|(side, length)| (side.to_owned(), length.to_owned())),
        );
    }
}

fn expand_edges(
    top: &mut f32,
    right: &mut f32,
    bottom: &mut f32,
    left: &mut f32,
    value: &str,
    lengths: LengthContext,
) {
    let parts = value_parts(value)
        .map(|part| {
            if part == "auto" {
                Some(0.0)
            } else {
                lengths.pixels(part)
            }
        })
        .collect::<Option<Vec<_>>>();
    let Some(parts) = parts else { return };
    match parts.as_slice() {
        [all] => {
            *top = *all;
            *right = *all;
            *bottom = *all;
            *left = *all;
        }
        [tb, lr] => {
            *top = *tb;
            *right = *lr;
            *bottom = *tb;
            *left = *lr;
        }
        [t, lr, b] => {
            *top = *t;
            *right = *lr;
            *bottom = *b;
            *left = *lr;
        }
        [t, r, b, l] => {
            *top = *t;
            *right = *r;
            *bottom = *b;
            *left = *l;
        }
        _ => {}
    }
}

fn expand_border(style: &mut ComputedStyle, value: &str, lengths: LengthContext) {
    let s = value.trim();
    if s == "0" || s == "none" {
        style.border_width = 0.0;
        style.border_color = None;
        return;
    }
    for part in value_parts(s) {
        if let Some(px) = lengths.pixels(part) {
            style.border_width = px;
        } else if let Some(color) = parse_color(part) {
            style.border_color = Some(color);
        }
        // "solid", "dashed", border-style keywords are ignored for v0.1
    }
}
