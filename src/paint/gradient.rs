use crate::resolver::cascade::parse_color;

/// Parse a computed background value into comma-separated layers, with the
/// topmost layer first. Commas inside functions or URLs stay with their layer.
pub fn layers(value: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    let mut depth = 0usize;
    let mut quote = None;
    let mut escaped = false;
    value
        .char_indices()
        .chain(std::iter::once((value.len(), ',')))
        .filter_map(move |(index, ch)| {
            if escaped {
                escaped = false;
                return None;
            }
            if ch == '\\' {
                escaped = true;
                return None;
            }
            if let Some(active) = quote {
                if ch == active {
                    quote = None;
                }
                return None;
            }
            match ch {
                '\'' | '"' => quote = Some(ch),
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    let part = value[start..index].trim();
                    start = index + 1;
                    return Some(part);
                }
                _ => {}
            }
            None
        })
}

pub fn rgba(value: &str) -> Option<[u8; 4]> {
    let normalized = parse_color(value)?;
    let mut result = [0, 0, 0, 255];
    let hex = normalized.strip_prefix('#')?;
    match hex.len() {
        3 | 4 => {
            for (index, digit) in hex.bytes().enumerate() {
                result[index] = (digit as char).to_digit(16)? as u8 * 17;
            }
        }
        6 | 8 => {
            for (index, value) in result.iter_mut().take(hex.len() / 2).enumerate() {
                *value = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
            }
        }
        _ => return None,
    }
    Some(result)
}

/// Mix two solid colors using the default shorter OKLCH hue path.
pub(crate) fn solid_mix(value: &str) -> Option<[u8; 4]> {
    let mut parts = layers(value.strip_prefix("color-mix(")?.strip_suffix(')')?);
    let space = match parts.next()? {
        "in oklab" => false,
        "in oklch" => true,
        _ => return None,
    };
    let stop = |part: &str| {
        let weight = part
            .rsplit_once(char::is_whitespace)
            .and_then(|(color, value)| {
                let weight = value.strip_suffix('%')?.parse::<f32>().ok()?;
                (weight.is_finite() && (0.0..=100.0).contains(&weight))
                    .then_some((color.trim(), weight / 100.0))
            });
        let (color, weight) = weight.map_or((part, None), |(color, weight)| (color, Some(weight)));
        Some((
            rgba(color)?.map(|channel| f32::from(channel) / 255.0),
            weight,
        ))
    };
    let ([r, g, b, a], first) = stop(parts.next()?)?;
    let ([s, t, u, z], second) = stop(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    let first = first.unwrap_or(1.0 - second.unwrap_or(0.5));
    let second = second.unwrap_or(1.0 - first);
    let total = first + second;
    let alpha = a * first + z * second;
    if total <= 0.0 || alpha <= 0.0 {
        return (total > 0.0).then_some([0; 4]);
    }
    let progress = z * second / alpha;
    let [l, a, b] = rgb_to_oklab([r, g, b]);
    let [m, x, y] = rgb_to_oklab([s, t, u]);
    let interpolate = |a: f32, b| a + (b - a) * progress;
    let [a, b] = if space {
        let (mut from_hue, mut to_hue) = (b.atan2(a), y.atan2(x));
        let (from_chroma, to_chroma) = (a.hypot(b), x.hypot(y));
        if from_chroma < 0.000004 {
            from_hue = to_hue;
        }
        if to_chroma < 0.000004 {
            to_hue = from_hue;
        }
        let arc = (to_hue - from_hue + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        let (sin, cos) = (from_hue + arc * progress).sin_cos();
        let chroma = interpolate(from_chroma, to_chroma);
        [chroma * cos, chroma * sin]
    } else {
        [interpolate(a, x), interpolate(b, y)]
    };
    let [r, g, b] = oklab_to_rgb([interpolate(l, m), a, b]);
    Some(
        [r, g, b, alpha / total.max(1.0)]
            .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8),
    )
}

#[derive(Clone, Copy, Debug)]
enum RadialKind {
    Circle,
    Ellipse,
}

#[derive(Clone, Copy, Debug)]
enum RadialSize {
    ClosestSide,
    FarthestSide,
    ClosestCorner,
    FarthestCorner,
    Explicit(Coord, Coord),
}

#[derive(Clone, Copy, Debug)]
enum Coord {
    Ratio(f32),
    Px(f32),
}

impl Coord {
    fn resolve(self, length: f32) -> f32 {
        match self {
            Self::Ratio(r) => r * length,
            Self::Px(px) => px,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    Linear { sin: f32, cos: f32 },
    Corner { dx: f32, dy: f32 },
    Conic(f32),
    Radial {
        kind: RadialKind,
        size: RadialSize,
        position: [Coord; 2],
    },
}

#[derive(Clone, Copy, Debug)]
enum StopOffset {
    Ratio(f32),
    Px(f32),
}

/// A resolved CSS linear, conic, or radial gradient. Angles use CSS's clockwise convention.
#[derive(Clone, Debug)]
pub struct Gradient {
    shape: Shape,
    oklab: bool,
    repeating: bool,
    stops: Vec<(f32, [f32; 4])>,
    px_stops: Option<Vec<(Option<StopOffset>, [f32; 4])>>,
}

impl Gradient {
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        let (kind, value) = input.split_once('(')?;
        let kind = kind.trim();
        let repeating = matches!(kind, "repeating-linear-gradient" | "repeating-radial-gradient");
        let linear = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            Shape::Linear { sin, cos }
        };
        let shape = match kind {
            "linear-gradient" | "repeating-linear-gradient" => linear(180.0),
            "conic-gradient" => Shape::Conic(0.0),
            "radial-gradient" | "repeating-radial-gradient" => Shape::Radial {
                kind: RadialKind::Ellipse,
                size: RadialSize::FarthestCorner,
                position: [Coord::Ratio(0.5), Coord::Ratio(0.5)],
            },
            _ => return None,
        };
        let close = value.rfind(')')?;
        if !value[close + 1..].trim().is_empty() {
            return None;
        }
        let mut parts: Vec<_> = layers(&value[..close]).collect();
        let conic = matches!(shape, Shape::Conic(_));
        let mut shape = shape;
        let mut oklab = false;
        if let Some(first) = parts.first().copied()
            && split_stop(first, conic).is_none()
        {
            let (direction, interpolation) = first.rsplit_once(" in ").unwrap_or((first, "srgb"));
            let direction = direction.trim();
            let interpolation = interpolation.trim();
            oklab = matches!(interpolation, "oklab" | "oklch");
            shape = match shape {
                Shape::Linear { .. } | Shape::Corner { .. } => match direction {
                    "to top" => linear(0.0),
                    "to right" => linear(90.0),
                    "to bottom" => linear(180.0),
                    "to left" => linear(270.0),
                    "to top right" | "to right top" => Shape::Corner { dx: 1.0, dy: -1.0 },
                    "to bottom right" | "to right bottom" => Shape::Corner { dx: 1.0, dy: 1.0 },
                    "to bottom left" | "to left bottom" => Shape::Corner { dx: -1.0, dy: 1.0 },
                    "to top left" | "to left top" => Shape::Corner { dx: -1.0, dy: -1.0 },
                    _ => linear(degrees(direction)?),
                },
                Shape::Conic(angle) => {
                    let direction = direction.strip_prefix("from ").unwrap_or(direction);
                    let direction = direction.strip_suffix(" at center").unwrap_or(direction);
                    Shape::Conic(if direction.is_empty() || direction == "at center" {
                        angle
                    } else {
                        degrees(direction)?
                    })
                }
                Shape::Radial { .. } => {
                    if !matches!(interpolation, "srgb" | "oklab" | "oklch") {
                        return None;
                    }
                    parse_radial_prelude(direction)?
                }
            };
            parts.remove(0);
        }
        let parsed: Vec<_> = parts
            .into_iter()
            .map(|part| split_stop(part, conic))
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        if parsed.is_empty() {
            return None;
        }
        let has_px = parsed
            .iter()
            .any(|(pos, _)| matches!(pos, Some(StopOffset::Px(_))));
        let (stops, px_stops) = if has_px {
            let encoded = parsed
                .into_iter()
                .map(|(position, rgba)| (position, encode_stop_color(rgba, oklab)))
                .collect();
            (Vec::new(), Some(encoded))
        } else {
            let mut ratio_stops: Vec<(Option<f32>, [u8; 4])> = parsed
                .into_iter()
                .map(|(position, rgba)| {
                    (
                        position.map(|p| match p {
                            StopOffset::Ratio(r) => r,
                            StopOffset::Px(_) => unreachable!(),
                        }),
                        rgba,
                    )
                })
                .collect();
            resolve_ratio_stops(&mut ratio_stops)?;
            if repeating && ratio_stops.first()?.0? >= ratio_stops.last()?.0? {
                return None;
            }
            let stops = ratio_stops
                .into_iter()
                .map(|(position, rgba)| (position.unwrap(), encode_stop_color(rgba, oklab)))
                .collect();
            (stops, None)
        };
        Some(Self {
            shape: match shape {
                Shape::Conic(angle) => Shape::Conic(angle.to_radians()),
                _ => shape,
            },
            oklab,
            repeating,
            stops,
            px_stops,
        })
    }

    /// Resolve any pixel stop offsets against a concrete box size so repeated
    /// sampling avoids per-pixel stop allocation.
    pub fn prepare(&self, width: f32, height: f32) -> Self {
        let Some(raw) = &self.px_stops else {
            return self.clone();
        };
        let line_len = self.line_length(width, height).max(1e-6);
        let mut resolved: Vec<(Option<f32>, [f32; 4])> = raw
            .iter()
            .map(|&(pos, color)| {
                let ratio = pos.map(|p| match p {
                    StopOffset::Ratio(r) => r,
                    StopOffset::Px(px) => px / line_len,
                });
                (ratio, color)
            })
            .collect();
        resolved.first_mut().unwrap().0.get_or_insert(0.0);
        resolved.last_mut().unwrap().0.get_or_insert(1.0);
        let mut start = 0;
        while start + 1 < resolved.len() {
            let end = (start + 1..resolved.len())
                .find(|&index| resolved[index].0.is_some())
                .unwrap_or(resolved.len() - 1);
            let lo = resolved[start].0.unwrap();
            let hi = resolved[end].0.unwrap().max(lo);
            for (index, entry) in resolved[start + 1..=end].iter_mut().enumerate() {
                entry.0 = Some(lo + (hi - lo) * (index + 1) as f32 / (end - start) as f32);
            }
            start = end;
        }
        let stops = resolved
            .into_iter()
            .map(|(pos, color)| (pos.unwrap(), color))
            .collect();
        Self {
            shape: self.shape,
            oklab: self.oklab,
            repeating: self.repeating,
            stops,
            px_stops: None,
        }
    }

    fn line_length(&self, width: f32, height: f32) -> f32 {
        match self.shape {
            Shape::Linear { sin, cos } => sin.abs() * width + cos.abs() * height,
            Shape::Corner { .. } => {
                let diag = width.hypot(height);
                if diag > 0.0 {
                    2.0 * width * height / diag
                } else {
                    0.0
                }
            }
            Shape::Conic(_) => 1.0,
            Shape::Radial {
                kind,
                size,
                position,
            } => {
                let (_, _, rx, ry) = radial_geometry(kind, size, position, width, height);
                if rx > 0.0 { rx } else { ry }
            }
        }
    }

    /// Sample a point in the layer rectangle, in CSS pixels.
    pub fn sample(&self, x: f32, y: f32, width: f32, height: f32) -> [f32; 4] {
        if self.px_stops.is_some() {
            let prepared = self.prepare(width, height);
            return prepared.sample_progress(prepared.progress(x, y, width, height));
        }
        self.sample_progress(self.progress(x, y, width, height))
    }

    fn progress(&self, x: f32, y: f32, width: f32, height: f32) -> f32 {
        let dx = x - width * 0.5;
        let dy = y - height * 0.5;
        match self.shape {
            Shape::Linear { sin, cos } => {
                let length = sin.abs() * width + cos.abs() * height;
                if length > 0.0 {
                    0.5 + (dx * sin - dy * cos) / length
                } else {
                    0.5
                }
            }
            Shape::Corner { dx: sx, dy: sy } => {
                if width > 0.0 && height > 0.0 {
                    0.5 + ((dx * sx) / width + (dy * sy) / height) * 0.5
                } else {
                    0.5
                }
            }
            Shape::Conic(angle) => {
                (dx.atan2(-dy) - angle).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU
            }
            Shape::Radial {
                kind,
                size,
                position,
            } => {
                let (cx, cy, rx, ry) = radial_geometry(kind, size, position, width, height);
                let px = x - cx;
                let py = y - cy;
                if rx <= 0.0 && ry <= 0.0 {
                    if px == 0.0 && py == 0.0 { 0.0 } else { 1.0 }
                } else if rx <= 0.0 {
                    if px.abs() > 1e-6 { 1.0 } else { (py / ry).abs() }
                } else if ry <= 0.0 {
                    if py.abs() > 1e-6 { 1.0 } else { (px / rx).abs() }
                } else {
                    (px / rx).hypot(py / ry)
                }
            }
        }
    }

    fn sample_progress(&self, progress: f32) -> [f32; 4] {
        let progress = if self.repeating {
            let first = self.stops[0].0;
            let period = self.stops.last().unwrap().0 - first;
            if period <= 0.0 {
                return self.decode_stop(self.stops.last().unwrap().1);
            }
            (progress - first).rem_euclid(period) + first
        } else {
            progress
        };
        let upper = self
            .stops
            .partition_point(|(position, _)| *position <= progress);
        let value = if upper == 0 {
            self.stops[0].1
        } else if upper == self.stops.len() {
            self.stops[upper - 1].1
        } else {
            let (lo, start) = self.stops[upper - 1];
            let (hi, end) = self.stops[upper];
            let ratio = (progress - lo) / (hi - lo);
            std::array::from_fn(|channel| start[channel] + ratio * (end[channel] - start[channel]))
        };
        self.decode_stop(value)
    }

    fn decode_stop(&self, value: [f32; 4]) -> [f32; 4] {
        let alpha = value[3];
        if alpha <= 0.0 {
            return [0.0; 4];
        }
        let rgb = [value[0] / alpha, value[1] / alpha, value[2] / alpha];
        let [r, g, b] = if self.oklab { oklab_to_rgb(rgb) } else { rgb };
        [
            r.clamp(0.0, 1.0),
            g.clamp(0.0, 1.0),
            b.clamp(0.0, 1.0),
            alpha,
        ]
    }
}

fn encode_stop_color(rgba: [u8; 4], oklab: bool) -> [f32; 4] {
    let [r, g, b, alpha] = rgba.map(|channel| f32::from(channel) / 255.0);
    let [r, g, b] = if oklab {
        rgb_to_oklab([r, g, b])
    } else {
        [r, g, b]
    };
    [r * alpha, g * alpha, b * alpha, alpha]
}

fn resolve_ratio_stops(parsed: &mut [(Option<f32>, [u8; 4])]) -> Option<()> {
    parsed.first_mut()?.0.get_or_insert(0.0);
    parsed.last_mut()?.0.get_or_insert(1.0);
    let mut start = 0;
    while start + 1 < parsed.len() {
        let end = (start + 1..parsed.len()).find(|&index| parsed[index].0.is_some())?;
        let lo = parsed[start].0?;
        let hi = parsed[end].0?.max(lo);
        for (index, entry) in parsed[start + 1..=end].iter_mut().enumerate() {
            entry.0 = Some(lo + (hi - lo) * (index + 1) as f32 / (end - start) as f32);
        }
        start = end;
    }
    Some(())
}

fn radial_geometry(
    kind: RadialKind,
    size: RadialSize,
    position: [Coord; 2],
    width: f32,
    height: f32,
) -> (f32, f32, f32, f32) {
    let cx = position[0].resolve(width);
    let cy = position[1].resolve(height);
    let dx_min = cx.abs().min((width - cx).abs());
    let dx_max = cx.abs().max((width - cx).abs());
    let dy_min = cy.abs().min((height - cy).abs());
    let dy_max = cy.abs().max((height - cy).abs());
    let (rx, ry) = match (kind, size) {
        (_, RadialSize::Explicit(rx, ry)) => (rx.resolve(width), ry.resolve(height)),
        (RadialKind::Circle, RadialSize::ClosestSide) => {
            let r = dx_min.min(dy_min);
            (r, r)
        }
        (RadialKind::Circle, RadialSize::FarthestSide) => {
            let r = dx_max.max(dy_max);
            (r, r)
        }
        (RadialKind::Circle, RadialSize::ClosestCorner) => {
            let r = dx_min.hypot(dy_min);
            (r, r)
        }
        (RadialKind::Circle, RadialSize::FarthestCorner) => {
            let r = dx_max.hypot(dy_max);
            (r, r)
        }
        (RadialKind::Ellipse, RadialSize::ClosestSide) => (dx_min, dy_min),
        (RadialKind::Ellipse, RadialSize::FarthestSide) => (dx_max, dy_max),
        (RadialKind::Ellipse, RadialSize::ClosestCorner) => {
            (dx_min * std::f32::consts::SQRT_2, dy_min * std::f32::consts::SQRT_2)
        }
        (RadialKind::Ellipse, RadialSize::FarthestCorner) => {
            (dx_max * std::f32::consts::SQRT_2, dy_max * std::f32::consts::SQRT_2)
        }
    };
    (cx, cy, rx, ry)
}

fn parse_radial_prelude(direction: &str) -> Option<Shape> {
    let (shape_size_part, pos_part) = if let Some(rest) = direction.strip_prefix("at ") {
        ("", Some(rest.trim()))
    } else if let Some((head, tail)) = direction.split_once(" at ") {
        (head.trim(), Some(tail.trim()))
    } else {
        (direction.trim(), None)
    };
    let position = match pos_part {
        Some(pos) => parse_radial_position(pos)?,
        None => [Coord::Ratio(0.5), Coord::Ratio(0.5)],
    };
    let mut kind: Option<RadialKind> = None;
    let mut extent: Option<RadialSize> = None;
    let mut lengths: Vec<Coord> = Vec::new();
    for token in shape_size_part.split_ascii_whitespace() {
        match token {
            "circle" => {
                if kind.is_some() {
                    return None;
                }
                kind = Some(RadialKind::Circle);
            }
            "ellipse" => {
                if kind.is_some() {
                    return None;
                }
                kind = Some(RadialKind::Ellipse);
            }
            "closest-side" | "farthest-side" | "closest-corner" | "farthest-corner" => {
                if extent.is_some() || !lengths.is_empty() {
                    return None;
                }
                extent = Some(match token {
                    "closest-side" => RadialSize::ClosestSide,
                    "farthest-side" => RadialSize::FarthestSide,
                    "closest-corner" => RadialSize::ClosestCorner,
                    "farthest-corner" => RadialSize::FarthestCorner,
                    _ => unreachable!(),
                });
            }
            _ => {
                if extent.is_some() || lengths.len() >= 2 {
                    return None;
                }
                let coord = parse_coord(token)?;
                if match coord {
                    Coord::Ratio(r) => r < 0.0,
                    Coord::Px(px) => px < 0.0,
                } {
                    return None;
                }
                lengths.push(coord);
            }
        }
    }
    let (kind, size) = match (kind, extent, lengths.as_slice()) {
        (kind, Some(ext), []) => (kind.unwrap_or(RadialKind::Ellipse), ext),
        (kind, None, []) => (kind.unwrap_or(RadialKind::Ellipse), RadialSize::FarthestCorner),
        (None | Some(RadialKind::Circle), None, [Coord::Px(r)]) => (
            RadialKind::Circle,
            RadialSize::Explicit(Coord::Px(*r), Coord::Px(*r)),
        ),
        (None | Some(RadialKind::Ellipse), None, [rx, ry]) => {
            (RadialKind::Ellipse, RadialSize::Explicit(*rx, *ry))
        }
        _ => return None,
    };
    Some(Shape::Radial {
        kind,
        size,
        position,
    })
}

fn parse_radial_position(value: &str) -> Option<[Coord; 2]> {
    let parts: Vec<_> = value.split_ascii_whitespace().collect();
    let vertical = |p| matches!(p, "top" | "bottom");
    let horizontal = |p| matches!(p, "left" | "right");
    let (x, y) = match parts.as_slice() {
        [only] if vertical(*only) => ("center", *only),
        [only] => (*only, "center"),
        [a, b] if (vertical(*a) && (horizontal(*b) || *b == "center"))
            || (*a == "center" && horizontal(*b)) =>
        {
            (*b, *a)
        }
        [a, b] => (*a, *b),
        _ => return None,
    };
    let resolve_axis = |token: &str, axis: usize| -> Option<Coord> {
        match (axis, token) {
            (0, "left") | (1, "top") => Some(Coord::Ratio(0.0)),
            (0, "right") | (1, "bottom") => Some(Coord::Ratio(1.0)),
            (_, "center") => Some(Coord::Ratio(0.5)),
            _ => parse_coord(token),
        }
    };
    Some([resolve_axis(x, 0)?, resolve_axis(y, 1)?])
}

fn parse_coord(token: &str) -> Option<Coord> {
    if token == "0" {
        return Some(Coord::Px(0.0));
    }
    if let Some(pct) = token.strip_suffix('%') {
        let n: f32 = pct.parse().ok()?;
        return n.is_finite().then_some(Coord::Ratio(n / 100.0));
    }
    if let Some(px) = token.strip_suffix("px") {
        let n: f32 = px.parse().ok()?;
        return n.is_finite().then_some(Coord::Px(n));
    }
    None
}

impl Gradient {
    /// Cache the few exact progress values along the minor axis of a nearly
    /// cardinal gradient. Floating point trig leaves a tiny cross-axis term,
    /// so use the original progress bits as the lookup key.
    pub(super) fn raster_axis(&self, width: u32, height: u32) -> Option<GradientAxis> {
        if self.px_stops.is_some() {
            return None;
        }
        let Shape::Linear { sin, cos } = self.shape else {
            return None;
        };
        let horizontal = cos.abs() <= f32::EPSILON;
        if !horizontal && sin.abs() > f32::EPSILON {
            return None;
        }
        let (major, minor) = if horizontal {
            (width, height)
        } else {
            (height, width)
        };
        let width = width as f32;
        let height = height as f32;
        let samples = (0..major)
            .map(|coordinate| {
                let coordinate = coordinate as f32 + 0.5;
                let progress = |other| {
                    if horizontal {
                        self.progress(coordinate, other, width, height)
                    } else {
                        self.progress(other, coordinate, width, height)
                    }
                };
                let a = progress(0.5);
                let b = progress(minor as f32 - 0.5);
                let start = a.min(b).to_bits();
                let end = a.max(b).to_bits();
                let values = if end >= start && end - start < 8 {
                    (start..=end)
                        .map(|bits| self.sample_progress(f32::from_bits(bits)))
                        .collect()
                } else {
                    Vec::new()
                };
                (start, values)
            })
            .collect();
        Some(GradientAxis {
            horizontal,
            samples,
        })
    }
}

pub(super) struct GradientAxis {
    horizontal: bool,
    samples: Vec<(u32, Vec<[f32; 4]>)>,
}

impl GradientAxis {
    pub(super) fn sample(
        &self,
        gradient: &Gradient,
        x: u32,
        y: u32,
        dimensions: (f32, f32),
    ) -> [f32; 4] {
        let index = if self.horizontal { x } else { y };
        let (start, samples) = &self.samples[index as usize];
        let progress =
            gradient.progress(x as f32 + 0.5, y as f32 + 0.5, dimensions.0, dimensions.1);
        samples
            .get(progress.to_bits().wrapping_sub(*start) as usize)
            .copied()
            .unwrap_or_else(|| gradient.sample_progress(progress))
    }
}

type Stop = (Option<StopOffset>, [u8; 4]);

fn split_stop(input: &str, conic: bool) -> Option<Vec<Stop>> {
    let end = if let Some(end) = input.find(')') {
        end + 1
    } else {
        input.find(char::is_whitespace).unwrap_or(input.len())
    };
    let color = rgba(&input[..end])?;
    let mut stops = Vec::new();
    for position in input[end..].split_ascii_whitespace() {
        let position = match position {
            "0" => StopOffset::Ratio(0.0),
            _ => {
                if let Some(percentage) = position.strip_suffix('%') {
                    let v = percentage.parse::<f32>().ok()? / 100.0;
                    if !v.is_finite() {
                        return None;
                    }
                    StopOffset::Ratio(v)
                } else if !conic && let Some(px) = position.strip_suffix("px") {
                    let v = px.parse::<f32>().ok()?;
                    if !v.is_finite() {
                        return None;
                    }
                    StopOffset::Px(v)
                } else if conic {
                    StopOffset::Ratio(degrees(position)? / 360.0)
                } else {
                    return None;
                }
            }
        };
        if stops.len() == 2 {
            return None;
        }
        stops.push((Some(position), color));
    }
    if stops.is_empty() {
        stops.push((None, color));
    }
    Some(stops)
}

fn degrees(input: &str) -> Option<f32> {
    let degrees = if let Some(value) = input.strip_suffix("deg") {
        value.parse::<f32>().ok()?
    } else if let Some(value) = input.strip_suffix("turn") {
        value.parse::<f32>().ok()? * 360.0
    } else if let Some(value) = input.strip_suffix("rad") {
        value.parse::<f32>().ok()?.to_degrees()
    } else if input == "0" {
        0.0
    } else {
        return None;
    };
    degrees.is_finite().then_some(degrees)
}

// OKLab conversion from the reference matrices in CSS Color 4.
fn rgb_to_oklab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(|x| {
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn oklab_to_rgb([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(|x| {
        if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        }
    })
}
