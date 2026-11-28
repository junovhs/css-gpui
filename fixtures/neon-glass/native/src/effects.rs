mod glow;

use std::{
    error::Error,
    path::Path,
    sync::{Arc, LazyLock, Mutex},
};

use css_gpui::{
    ir::{Position, SceneIr},
    paint::{
        Backdrop, Background, BoxShadow, ImagePixels, LuminanceMask, Rect, ShadowMask,
        background_image_urls, blur_radius, rgba, rounded_coverage, stamp, surface_scanlines,
    },
};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use rayon::prelude::*;

// Leave input and presentation on GPUI's executors and bound the workers
// used by concurrent scanlines and independent glow layers.
pub(crate) static PAINT_WORKERS: LazyLock<rayon::ThreadPool> = LazyLock::new(|| {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    rayon::ThreadPoolBuilder::new()
        .num_threads(cores.clamp(1, 12))
        .thread_name(|index| format!("neon-paint-{index}"))
        .build()
        .expect("start paint workers")
});

struct Asset {
    url: String,
    dimensions: (u32, u32),
    pixels: Vec<[u8; 4]>,
}

impl Asset {
    fn load(url: &str, image: RgbaImage) -> Self {
        Self {
            url: url.to_owned(),
            dimensions: image.dimensions(),
            pixels: image.pixels().map(|pixel| pixel.0).collect(),
        }
    }

    fn image(&self) -> ImagePixels<'_> {
        ImagePixels {
            width: self.dimensions.0,
            height: self.dimensions.1,
            rgba: &self.pixels,
        }
    }
}

struct MaskAsset {
    url: String,
    coverage: LuminanceMask,
}

/// Composites the CSS stage and glass using the current scene and panel offsets.
pub struct GlassComposer {
    scene: SceneIr,
    panel_index: usize,
    photo: Arc<Asset>,
    noise: Arc<MaskAsset>,
    blur: f32,
    shadows: Vec<BoxShadow>,
    cache: Arc<EffectCache>,
}

// Geometry and resolved paint keys let a palette replace the layers whose
// CSS values changed while reusing the unchanged native raster data.
#[derive(Default)]
struct EffectCache {
    shadows: Mutex<Option<Arc<ShadowRasters>>>,
    glow: glow::GlowCache,
}

struct ShadowRasters {
    dimensions: (u32, u32),
    panel: Rect,
    radius: f32,
    shapes: Vec<BoxShadow>,
    masks: Vec<Option<ShadowMask>>,
}

pub struct CompositedFrame {
    pub stage: RgbaImage,
    pub effects: RgbaImage,
    pub glow_layers: usize,
}

pub struct PreparedBackdrop {
    dimensions: (u32, u32),
    pixels: Vec<[u8; 4]>,
}

impl PreparedBackdrop {
    pub fn stage(&self) -> RgbaImage {
        rgba_image(self.dimensions.0, self.dimensions.1, &self.pixels)
    }
}

impl GlassComposer {
    pub fn load(scene: SceneIr, assets: &Path) -> Result<Self, Box<dyn Error>> {
        Self::from_images(scene, |url| {
            let file = url.rsplit('/').next().ok_or("invalid asset URL")?;
            if file.is_empty() || file == "." || file == ".." || file.contains('\\') {
                return Err("invalid asset name".into());
            }
            Ok(image::open(assets.join(file))?.into_rgba8())
        })
    }

    pub fn from_images(
        scene: SceneIr,
        decode: impl Fn(&str) -> Result<RgbaImage, Box<dyn Error>>,
    ) -> Result<Self, Box<dyn Error>> {
        let body = scene
            .canvas
            .as_ref()
            .ok_or("scene is missing the authored backdrop")?;
        let photo_url = background_image_urls(body)
            .next()
            .ok_or("scene is missing its background image")?;
        let photo = Arc::new(Asset::load(photo_url, decode(photo_url)?));
        let noise_url = scene
            .nodes
            .iter()
            .filter_map(|node| node.paint.effects.get("mask"))
            .find_map(|value| {
                Some(
                    value
                        .strip_prefix("url(")?
                        .strip_suffix(')')?
                        .trim_matches(['\'', '"']),
                )
            })
            .ok_or("scene is missing the luminance mask")?;
        let noise_image = Asset::load(noise_url, decode(noise_url)?);
        let noise = Arc::new(MaskAsset {
            coverage: LuminanceMask::new(noise_image.image()).ok_or("invalid luminance mask")?,
            url: noise_image.url,
        });
        Ok(Self::from_scene(scene, photo, noise, Arc::default())?)
    }

    #[cfg(feature = "interactive")]
    pub(crate) fn with_scene(&self, scene: SceneIr) -> Result<Self, &'static str> {
        Self::from_scene(
            scene,
            Arc::clone(&self.photo),
            Arc::clone(&self.noise),
            Arc::clone(&self.cache),
        )
    }

    fn from_scene(
        scene: SceneIr,
        photo: Arc<Asset>,
        noise: Arc<MaskAsset>,
        cache: Arc<EffectCache>,
    ) -> Result<Self, &'static str> {
        let (panel_index, blur) = scene
            .nodes
            .iter()
            .enumerate()
            .find_map(|(index, node)| {
                (node.layout.position == Position::Fixed)
                    .then(|| blur_radius(&node.paint).map(|blur| (index, blur)))
                    .flatten()
            })
            .ok_or("scene is missing its glass panel")?;
        let shadows = BoxShadow::parse_list(
            scene.nodes[panel_index]
                .paint
                .effects
                .get("box-shadow")
                .ok_or("panel needs a box shadow")?,
        )
        .ok_or("unsupported panel shadow")?;
        Ok(Self {
            scene,
            panel_index,
            photo,
            noise,
            blur,
            shadows,
            cache,
        })
    }

    pub fn rasterize(
        &self,
        dimensions: (u32, u32),
        panel: Rect,
        offset: (f32, f32),
    ) -> Result<CompositedFrame, String> {
        let prepared = self.prepare(dimensions, offset)?;
        self.rasterize_prepared(&prepared, panel)
    }

    pub fn prepare(
        &self,
        dimensions: (u32, u32),
        offset: (f32, f32),
    ) -> Result<PreparedBackdrop, String> {
        let (width, height) = dimensions;
        if width == 0 || height == 0 {
            return Err("invalid backdrop dimensions".into());
        }
        let body = self.scene.canvas.as_ref().unwrap();
        let background = Background::new(
            body,
            |url| (url == self.photo.url).then(|| self.photo.image()),
            offset,
        )?;
        let mut pixels = vec![[0; 4]; width as usize * height as usize];
        let scanline = background.scanlines(width, height);
        PAINT_WORKERS.install(|| {
            pixels
                .par_chunks_exact_mut(width as usize)
                .enumerate()
                .for_each(|(y, row)| scanline(y as u32, row));
        });
        Ok(PreparedBackdrop { dimensions, pixels })
    }

    fn glow(&self, panel: Rect) -> Result<(usize, Vec<Arc<glow::GlowLayer>>), String> {
        glow::raster_glow(
            panel,
            &self.scene,
            &self.scene.nodes[self.panel_index],
            &self.noise.coverage,
            &self.noise.url,
            &self.cache.glow,
        )
    }

    fn shadow_masks(&self, dimensions: (u32, u32), panel: Rect, radius: f32) -> Arc<ShadowRasters> {
        let shapes: Vec<_> = self
            .shadows
            .iter()
            .map(|&shadow| BoxShadow {
                color: [0; 4],
                ..shadow
            })
            .collect();
        if let Some(existing) = self.cache.shadows.lock().unwrap().as_ref().filter(|item| {
            item.dimensions == dimensions
                && item.panel == panel
                && item.radius == radius
                && item.shapes == shapes
        }) {
            return Arc::clone(existing);
        }
        let masks = shapes
            .iter()
            .map(|shape| shape.rasterize_mask(dimensions.0, dimensions.1, panel, radius))
            .collect();
        let next = Arc::new(ShadowRasters {
            dimensions,
            panel,
            radius,
            shapes,
            masks,
        });
        *self.cache.shadows.lock().unwrap() = Some(Arc::clone(&next));
        next
    }

    pub fn rasterize_prepared(
        &self,
        prepared: &PreparedBackdrop,
        panel: Rect,
    ) -> Result<CompositedFrame, String> {
        let dimensions = prepared.dimensions;
        let (width, height) = dimensions;
        let menu = &self.scene.nodes[self.panel_index];
        let radius = menu.paint.border_radius.unwrap_or(0.0);
        let foreground = Background::new(&menu.paint, |_| None, (0.0, 0.0))?;
        let border = menu
            .paint
            .border
            .as_ref()
            .and_then(|border| Some((border.width, rgba(&border.color.0)?)));
        let tint = |x, y, w, h| {
            let tint = foreground.sample(x, y, w, h);
            let Some((width, border)) = border else {
                return tint;
            };
            let coverage = 1.0
                - rounded_coverage(
                    x - width,
                    y - width,
                    w - 2.0 * width,
                    h - 2.0 * width,
                    (radius - width).max(0.0),
                );
            let alpha = coverage * f32::from(border[3]) / 255.0;
            let composed_alpha = alpha + tint[3] * (1.0 - alpha);
            let mut output = [0.0, 0.0, 0.0, composed_alpha];
            if composed_alpha > 0.0 {
                for channel in 0..3 {
                    output[channel] = (alpha * f32::from(border[channel]) / 255.0
                        + tint[channel] * tint[3] * (1.0 - alpha))
                        / composed_alpha;
                }
            }
            output
        };
        let paint_glass = || {
            let blur = Backdrop::for_rect(width, height, &prepared.pixels, self.blur, panel)
                .ok_or("invalid backdrop dimensions")?;
            if panel.width == 0 || panel.height == 0 {
                return Ok(Vec::new());
            }
            let scanline = surface_scanlines(&blur, panel, radius, tint);
            let mut glass = vec![[0; 4]; panel.width as usize * panel.height as usize];
            glass
                .par_chunks_exact_mut(panel.width as usize)
                .enumerate()
                .for_each(|(y, row)| scanline(y as u32, row));
            Ok::<_, String>(glass)
        };
        let paint_shadows = || {
            let mut frame = prepared.pixels.clone();
            let rasters = self.shadow_masks(dimensions, panel, radius);
            for (mask, shadow) in rasters.masks.iter().zip(&self.shadows).rev() {
                if let Some(mask) = mask {
                    mask.paint(&mut frame, width, height, shadow.color);
                }
            }
            frame
        };
        let ((mut frame, glass), glow) = PAINT_WORKERS.install(|| {
            rayon::join(
                || rayon::join(paint_shadows, paint_glass),
                || self.glow(panel),
            )
        });
        stamp(&mut frame, width, height, panel, &glass?);
        let (glow_layers, glow) = glow?;
        for layer in glow {
            layer.paint(&mut frame, dimensions);
        }
        let stage = prepared.stage();
        Ok(CompositedFrame {
            stage,
            effects: rgba_image(width, height, &frame),
            glow_layers,
        })
    }
}

pub fn gpu_texture(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

fn rgba_image(width: u32, height: u32, pixels: &[[u8; 4]]) -> RgbaImage {
    RgbaImage::from_raw(width, height, pixels.to_vec().into_flattened()).unwrap()
}
