use super::ImagePixels;

/// Raster luminance coverage with area-averaged mip levels for minification.
pub struct LuminanceMask {
    levels: Vec<Coverage>,
}

impl LuminanceMask {
    pub fn new(image: ImagePixels<'_>) -> Option<Self> {
        if !image.valid() {
            return None;
        }
        let mut levels = vec![Coverage {
            width: image.width,
            height: image.height,
            pixels: image
                .rgba
                .iter()
                .map(|&[r, g, b, a]| {
                    let light =
                        0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
                    (light / 255.0) * (f32::from(a) / 255.0)
                })
                .collect(),
        }];
        while let Some(level) = levels.last().and_then(Coverage::downsample) {
            levels.push(level);
        }
        Some(Self { levels })
    }

    /// Sample a repeated tile at a destination pixel center, relative to the tile origin.
    /// The tile height follows the source image's aspect ratio.
    pub fn sample_tiled(&self, x: f32, y: f32, tile_width: f32) -> f32 {
        if !tile_width.is_finite() || tile_width <= 0.0 {
            return 0.0;
        }
        let base = &self.levels[0];
        let tile_height = tile_width * (base.height as f32 / base.width as f32);
        let minification = base.width as f32 / tile_width;
        // Pick the nearest mip level that still has at least the source detail
        // needed at the destination, then interpolate its texels.
        let index = (minification as u32).max(1).ilog2() as usize;
        let level = &self.levels[index.min(self.levels.len() - 1)];
        level.bilinear(
            x.rem_euclid(tile_width) / tile_width * level.width as f32 - 0.5,
            y.rem_euclid(tile_height) / tile_height * level.height as f32 - 0.5,
        )
    }
}

struct Coverage {
    width: u32,
    height: u32,
    pixels: Vec<f32>,
}

impl Coverage {
    fn pixel(&self, x: u32, y: u32) -> f32 {
        self.pixels[y as usize * self.width as usize + x as usize]
    }

    fn downsample(&self) -> Option<Self> {
        if self.width == 1 && self.height == 1 {
            return None;
        }
        let width = (self.width / 2).max(1);
        let height = (self.height / 2).max(1);
        let step_x = self.width as f32 / width as f32;
        let step_y = self.height as f32 / height as f32;
        let mut pixels = Vec::with_capacity(width as usize * height as usize);
        for y in 0..height {
            let top = y as f32 * step_y;
            let bottom = (y + 1) as f32 * step_y;
            for x in 0..width {
                let left = x as f32 * step_x;
                let right = (x + 1) as f32 * step_x;
                let mut coverage = 0.0;
                for row in top as u32..(bottom.ceil() as u32).min(self.height) {
                    let dy = bottom.min(row as f32 + 1.0) - top.max(row as f32);
                    for col in left as u32..(right.ceil() as u32).min(self.width) {
                        let dx = right.min(col as f32 + 1.0) - left.max(col as f32);
                        coverage += self.pixel(col, row) * dx * dy;
                    }
                }
                pixels.push(coverage / ((right - left) * (bottom - top)));
            }
        }
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    fn bilinear(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0.0, (self.width - 1) as f32);
        let y = y.clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as u32, y as u32);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let lerp = |a, b, t| a + (b - a) * t;
        let top = lerp(self.pixel(x0, y0), self.pixel(x1, y0), x.fract());
        let bottom = lerp(self.pixel(x0, y1), self.pixel(x1, y1), x.fract());
        lerp(top, bottom, y.fract())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minified_mask_filters_luminance_times_alpha_and_repeats() {
        let rgba = [[255, 255, 255, 255], [255, 255, 255, 0], [0, 0, 0, 255]];
        let mask = LuminanceMask::new(ImagePixels {
            width: 3,
            height: 1,
            rgba: &rgba,
        })
        .unwrap();
        assert!((mask.sample_tiled(0.5, 0.5, 1.0) - 1.0 / 3.0).abs() < 1e-6);
        assert!((mask.sample_tiled(1.5, 0.5, 1.0) - 1.0 / 3.0).abs() < 1e-6);
        assert!((mask.sample_tiled(0.5, 0.5, 3.0) - 1.0).abs() < 1e-6);
        assert!((mask.sample_tiled(1.0, 0.5, 3.0) - 0.5).abs() < 1e-6);
        assert_eq!(mask.sample_tiled(1.5, 0.5, 3.0), 0.0);
    }
}
