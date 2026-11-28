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
    if let Some(args) = value
        .strip_prefix("rgb(")
        .or_else(|| value.strip_prefix("rgba("))
        .and_then(|value| value.strip_suffix(')'))
    {
        let parts: Vec<_> = args.split(',').map(str::trim).collect();
        let channel = |value: &str, maximum: f32| {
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
        return Some([
            channel(r, 255.0)?,
            channel(g, 255.0)?,
            channel(b, 255.0)?,
            channel(alpha, 1.0)?,
        ]);
    }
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
enum Shape {
    Linear { sin: f32, cos: f32 },
    Conic(f32),
    Radial,
}

/// A resolved CSS linear, conic, or centered farthest-corner elliptical
/// gradient. Angles use CSS's clockwise convention.
#[derive(Clone, Debug)]
pub struct Gradient {
    shape: Shape,
    oklab: bool,
    repeating: bool,
    stops: Vec<(f32, [f32; 4])>,
}

impl Gradient {
    pub fn parse(input: &str) -> Option<Self> {
        let (kind, value) = input.split_once('(')?;
        let repeating = kind == "repeating-linear-gradient";
        let linear = |degrees: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            Shape::Linear { sin, cos }
        };
        let shape = match kind {
            "linear-gradient" | "repeating-linear-gradient" => linear(180.0),
            "conic-gradient" => Shape::Conic(0.0),
            "radial-gradient" => Shape::Radial,
            _ => return None,
        };
        let mut parts: Vec<_> = layers(&value[..value.rfind(')')?]).collect();
        let conic = matches!(shape, Shape::Conic(_));
        let mut shape = shape;
        let mut oklab = false;
        if let Some(first) = parts.first().copied()
            && split_stop(first, conic).is_none()
        {
            let (direction, interpolation) = first.rsplit_once(" in ").unwrap_or((first, "srgb"));
            let direction = direction.trim();
            oklab = matches!(interpolation.trim(), "oklab" | "oklch");
            shape = match shape {
                Shape::Linear { .. } => linear(match direction {
                    "to top" => 0.0,
                    "to right" => 90.0,
                    "to bottom" => 180.0,
                    "to left" => 270.0,
                    _ => degrees(direction)?,
                }),
                Shape::Conic(angle) => {
                    let direction = direction.strip_prefix("from ").unwrap_or(direction);
                    let direction = direction.strip_suffix(" at center").unwrap_or(direction);
                    Shape::Conic(if direction.is_empty() || direction == "at center" {
                        angle
                    } else {
                        degrees(direction)?
                    })
                }
                Shape::Radial => {
                    let ending = direction.strip_suffix(" at center").unwrap_or(direction);
                    if !matches!(
                        ending,
                        "at center"
                            | "ellipse"
                            | "farthest-corner"
                            | "ellipse farthest-corner"
                            | "farthest-corner ellipse"
                    ) || !matches!(interpolation, "srgb" | "oklab")
                    {
                        return None;
                    }
                    Shape::Radial
                }
            };
            parts.remove(0);
        }
        let mut parsed: Vec<_> = parts
            .into_iter()
            .map(|part| split_stop(part, conic))
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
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
        if repeating && parsed.first()?.0? >= parsed.last()?.0? {
            return None;
        }
        let stops = parsed
            .into_iter()
            .map(|(position, rgba)| {
                let [r, g, b, alpha] = rgba.map(|channel| f32::from(channel) / 255.0);
                let [r, g, b] = if oklab {
                    rgb_to_oklab([r, g, b])
                } else {
                    [r, g, b]
                };
                (position.unwrap(), [r * alpha, g * alpha, b * alpha, alpha])
            })
            .collect();
        Some(Self {
            shape: match shape {
                Shape::Conic(angle) => Shape::Conic(angle.to_radians()),
                _ => shape,
            },
            oklab,
            repeating,
            stops,
        })
    }

    /// Sample a point in the layer rectangle, in CSS pixels.
    pub fn sample(&self, x: f32, y: f32, width: f32, height: f32) -> [f32; 4] {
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
            Shape::Conic(angle) => {
                (dx.atan2(-dy) - angle).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU
            }
            Shape::Radial => {
                // The corner is one radius away in the ellipse's coordinates.
                (dx / width).hypot(dy / height) * std::f32::consts::SQRT_2
            }
        }
    }

    fn sample_progress(&self, progress: f32) -> [f32; 4] {
        let progress = if self.repeating {
            let first = self.stops[0].0;
            let period = self.stops.last().unwrap().0 - first;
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

impl Gradient {
    /// Cache the few exact progress values along the minor axis of a nearly
    /// cardinal gradient. Floating point trig leaves a tiny cross-axis term,
    /// so use the original progress bits as the lookup key.
    pub(super) fn raster_axis(&self, width: u32, height: u32) -> Option<GradientAxis> {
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

type Stop = (Option<f32>, [u8; 4]);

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
            "0" => 0.0,
            _ => {
                if let Some(percentage) = position.strip_suffix('%') {
                    percentage.parse::<f32>().ok()? / 100.0
                } else if conic {
                    degrees(position)? / 360.0
                } else {
                    return None;
                }
            }
        };
        if !position.is_finite() || stops.len() == 2 {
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
