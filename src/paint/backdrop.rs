/// A rectangle in source-image pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A blurred scene snapshot. Reuse it when a panel moves across an unchanged
/// scene and rebuild it when content behind the panel changes.
pub struct Backdrop {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

impl Backdrop {
    /// Prepare a blur in premultiplied sRGB, sampling the whole scene before
    /// applying the panel clip.
    pub fn new(width: u32, height: u32, rgba: &[[u8; 4]], sigma: f32) -> Option<Self> {
        Self::prepare(width, height, rgba, sigma, None)
    }

    /// Blur through the requested rectangle, including the kernel's trailing
    /// halo. Keep the original top and left edges so each sliding sum starts
    /// at the same pixel and accumulates in the same order as a full blur.
    /// Create another snapshot when sampling a different rectangle.
    pub fn for_rect(
        width: u32,
        height: u32,
        rgba: &[[u8; 4]],
        sigma: f32,
        region: Rect,
    ) -> Option<Self> {
        Self::prepare(width, height, rgba, sigma, Some(region))
    }

    fn prepare(
        width: u32,
        height: u32,
        rgba: &[[u8; 4]],
        sigma: f32,
        region: Option<Rect>,
    ) -> Option<Self> {
        let (width, height) = (width as usize, height as usize);
        if width == 0
            || height == 0
            || width.checked_mul(height)? != rgba.len()
            || !sigma.is_finite()
            || sigma < 0.0
        {
            return None;
        }

        let radii = box_radii(sigma);
        let halo = radii.into_iter().sum::<usize>();
        let limit = |origin, size, dimension| {
            ((i64::from(origin) + i64::from(size)).clamp(1, dimension as i64) as usize)
                .saturating_add(halo)
                .min(dimension)
        };
        let (crop_width, crop_height) = region.map_or((width, height), |rect| {
            (
                limit(rect.x, rect.width, width),
                limit(rect.y, rect.height, height),
            )
        });
        let mut pixels: Vec<_> = rgba
            .chunks_exact(width)
            .take(crop_height)
            .flat_map(|row| row[..crop_width].iter().map(|&pixel| premultiply(pixel)))
            .collect();
        let (width, height) = (crop_width, crop_height);
        if sigma > 0.0 {
            let mut scratch = vec![[0.0; 4]; pixels.len()];
            for radius in radii {
                blur_lines(&pixels, &mut scratch, width, height, radius);
                blur_vertical(&scratch, &mut pixels, width, height, radius);
            }
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn sample(&self, x: i32, y: i32) -> [u8; 4] {
        quantize(self.sample_premultiplied(x, y))
    }

    fn sample_premultiplied(&self, x: i32, y: i32) -> [f32; 4] {
        let x = (x.max(0) as usize).min(self.width - 1);
        let y = (y.max(0) as usize).min(self.height - 1);
        self.pixels[y * self.width + x]
    }
}

/// Make a transparent panel texture containing the sampled backdrop and a
/// translucent fill. The texture can be painted over the scene in GPUI.
pub fn composite_panel(
    backdrop: &Backdrop,
    bounds: Rect,
    corner_radius: f32,
    fill: [u8; 4],
) -> Option<Vec<[u8; 4]>> {
    composite_surface(backdrop, bounds, corner_radius, |_, _, _, _| {
        fill.map(|value| f32::from(value) / 255.0)
    })
}

/// Composite a sampled foreground gradient or fill over the live backdrop.
pub fn composite_surface(
    backdrop: &Backdrop,
    bounds: Rect,
    corner_radius: f32,
    foreground: impl Fn(f32, f32, f32, f32) -> [f32; 4],
) -> Option<Vec<[u8; 4]>> {
    let (width, height) = (bounds.width as usize, bounds.height as usize);
    let mut result = vec![[0; 4]; width.checked_mul(height)?];
    if width != 0 {
        let scanline = surface_scanlines(backdrop, bounds, corner_radius, foreground);
        for (y, row) in result.chunks_exact_mut(width).enumerate() {
            scanline(y as u32, row);
        }
    }
    Some(result)
}

/// Prepare independent panel scanlines. Each row must have the panel width.
pub fn surface_scanlines(
    backdrop: &Backdrop,
    bounds: Rect,
    corner_radius: f32,
    foreground: impl Fn(f32, f32, f32, f32) -> [f32; 4],
) -> impl Fn(u32, &mut [[u8; 4]]) {
    move |y, row| {
        debug_assert_eq!(row.len(), bounds.width as usize);
        let (width, height) = (bounds.width as f32, bounds.height as f32);
        let fy = y as f32 + 0.5;
        for (x, pixel) in row.iter_mut().enumerate() {
            let fx = x as f32 + 0.5;
            let coverage = rounded_coverage(fx, fy, width, height, corner_radius);
            let mut fill = foreground(fx, fy, width, height);
            let alpha = fill[3];
            for channel in &mut fill[..3] {
                *channel *= alpha;
            }
            let behind = backdrop.sample_premultiplied(
                bounds.x.saturating_add(x as i32),
                bounds.y.saturating_add(y as i32),
            );
            *pixel = quantize(std::array::from_fn(|channel| {
                coverage * (fill[channel] + behind[channel] * (1.0 - fill[3]))
            }));
        }
    }
}

/// Fractional coverage of a pixel centered at (x, y) in a rounded rectangle.
pub fn rounded_coverage(x: f32, y: f32, width: f32, height: f32, radius: f32) -> f32 {
    if width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let radius = radius.max(0.0).min(width.min(height) * 0.5);
    let dx = (x - width * 0.5).abs() - (width * 0.5 - radius);
    let dy = (y - height * 0.5).abs() - (height * 0.5 - radius);
    let corner = if dx > 0.0 && dy > 0.0 {
        dx.hypot(dy)
    } else {
        dx.max(dy).max(0.0)
    };
    let distance = corner + dx.max(dy).min(0.0) - radius;
    (0.5 - distance).clamp(0.0, 1.0)
}

fn premultiply(pixel: [u8; 4]) -> [f32; 4] {
    let alpha = f32::from(pixel[3]) / 255.0;
    std::array::from_fn(|channel| {
        if channel == 3 {
            alpha
        } else {
            f32::from(pixel[channel]) * (alpha / 255.0)
        }
    })
}

fn quantize(pixel: [f32; 4]) -> [u8; 4] {
    let alpha = pixel[3].clamp(0.0, 1.0);
    if alpha <= 0.5 / 255.0 {
        return [0; 4];
    }
    std::array::from_fn(|channel| {
        let value = if channel == 3 {
            alpha
        } else {
            pixel[channel] / alpha
        };
        (value.clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

// Three box convolutions approximate the Gaussian with the requested variance.
// Their sliding sums make each pass linear in frame size, regardless of radius.
fn box_radii(sigma: f32) -> [usize; 3] {
    let variance = f64::from(sigma.min(1_000_000.0)).powi(2);
    let ideal = (4.0 * variance + 1.0).sqrt();
    let low = (ideal.floor() as usize).saturating_sub(1) | 1;
    let low = if low as f64 > ideal {
        low.saturating_sub(2).max(1)
    } else {
        low
    };
    let width = low as f64;
    let low_count = ((12.0 * variance - 3.0 * width * width - 12.0 * width - 9.0)
        / (-4.0 * width - 4.0))
        .round()
        .clamp(0.0, 3.0) as usize;
    std::array::from_fn(|index| low / 2 + usize::from(index >= low_count))
}

fn blur_lines(
    input: &[[f32; 4]],
    output: &mut [[f32; 4]],
    length: usize,
    lines: usize,
    radius: usize,
) {
    let scale = 1.0 / (2 * radius + 1) as f32;
    for line in 0..lines {
        let start = line * length;
        let pixel = |position: usize| input[start + position];
        let mut sum = pixel(0).map(|channel| channel * (radius + 1) as f32);
        let end = radius.min(length - 1);
        for index in 1..=end {
            let next = pixel(index);
            for channel in 0..4 {
                sum[channel] += next[channel];
            }
        }
        let last = pixel(length - 1);
        for channel in 0..4 {
            sum[channel] += last[channel] * (radius - end) as f32;
        }

        for index in 0..length {
            output[start + index] = sum.map(|channel| channel * scale);
            let leaving = pixel(index.saturating_sub(radius));
            let entering = pixel((index + radius + 1).min(length - 1));
            for channel in 0..4 {
                sum[channel] += entering[channel] - leaving[channel];
            }
        }
    }
}

// Visit contiguous rows in both directions. For each column the initial
// sum and every subsequent addition have the same order as a line pass.
fn blur_vertical(
    input: &[[f32; 4]],
    output: &mut [[f32; 4]],
    width: usize,
    height: usize,
    radius: usize,
) {
    let scale = 1.0 / (2 * radius + 1) as f32;
    let rows = |index: usize| &input[index * width..(index + 1) * width];
    let mut sums: Vec<_> = rows(0)
        .iter()
        .map(|pixel| pixel.map(|v| v * (radius + 1) as f32))
        .collect();
    let end = radius.min(height - 1);
    for index in 1..=end {
        for (sum, pixel) in sums.iter_mut().zip(rows(index)) {
            for channel in 0..4 {
                sum[channel] += pixel[channel];
            }
        }
    }
    for (sum, pixel) in sums.iter_mut().zip(rows(height - 1)) {
        for channel in 0..4 {
            sum[channel] += pixel[channel] * (radius - end) as f32;
        }
    }

    for (index, output) in output.chunks_exact_mut(width).enumerate() {
        let leaving = rows(index.saturating_sub(radius));
        let entering = rows((index + radius + 1).min(height - 1));
        for (((out, sum), leaving), entering) in
            output.iter_mut().zip(&mut sums).zip(leaving).zip(entering)
        {
            *out = sum.map(|value| value * scale);
            for channel in 0..4 {
                sum[channel] += entering[channel] - leaving[channel];
            }
        }
    }
}
