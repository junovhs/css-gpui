use std::{collections::BTreeMap, sync::Arc, time::Duration};

use css_gpui::{
    ir::Paint,
    paint::{Background, Gradient, layers, rounded_coverage},
    transition::{StateTransition, Timing, interpolate_srgb},
};
use gpui::{RenderImage, Rgba as Color};
use image::{Rgba, RgbaImage};

use crate::effects::gpu_texture;

pub(super) struct Style {
    pub color: [u8; 4],
    pub fill: Paint,
    pub timing: [Option<Timing>; 3],
}

impl Style {
    pub fn timings(
        element: &BTreeMap<String, String>,
        after: Option<&BTreeMap<String, String>>,
    ) -> [Option<Timing>; 3] {
        let timing = |declarations: &BTreeMap<String, String>, property| {
            Timing::for_property(declarations.get("transition")?, property)
        };
        [
            timing(element, "color"),
            timing(element, "--item-opacity"),
            after.and_then(|decls| timing(decls, "--item-opacity")),
        ]
    }
}

pub(super) struct Paints {
    colors: [[u8; 4]; 2],
    pub timings: [[Option<Timing>; 3]; 2],
    fill: [Option<Arc<RenderImage>>; 2],
    edge: [Option<Arc<RenderImage>>; 2],
}

type TexturePair = (Option<Arc<RenderImage>>, Option<Arc<RenderImage>>);
pub(super) struct CachedRow<'a> {
    paint: &'a Paint,
    size: (f32, f32),
    textures: TexturePair,
}

impl Paints {
    pub fn new<'a>(
        styles: &'a [Style; 2],
        size: (f32, f32),
        cache: &mut Vec<CachedRow<'a>>,
    ) -> Self {
        let textures = styles.each_ref().map(|style| {
            if let Some(row) = cache
                .iter()
                .find(|row| row.paint == &style.fill && row.size == size)
            {
                return row.textures.clone();
            }
            let textures = (
                fill(&style.fill, size.0, size.1),
                edge(&style.fill, size.0, size.1),
            );
            cache.push(CachedRow {
                paint: &style.fill,
                size,
                textures: textures.clone(),
            });
            textures
        });
        let [(fill0, edge0), (fill1, edge1)] = textures;
        Self {
            colors: styles.each_ref().map(|style| style.color),
            timings: styles.each_ref().map(|style| style.timing),
            fill: [fill0, fill1],
            edge: [edge0, edge1],
        }
    }

    pub fn foreground(&self, progress: f32) -> Color {
        let [r, g, b, a] = interpolate_srgb(self.colors[0], self.colors[1], progress);
        Color { r, g, b, a }
    }

    pub fn layers(&self, fill: f32, edge: f32) -> impl Iterator<Item = (Arc<RenderImage>, f32)> {
        [(fill, &self.fill), (edge, &self.edge)]
            .into_iter()
            .flat_map(|(weight, endpoints)| endpoints.iter().zip([1.0 - weight, weight]))
            .filter_map(|(texture, weight)| {
                (weight > 0.0).then_some((Arc::clone(texture.as_ref()?), weight))
            })
    }

    pub fn textures(&self) -> impl Iterator<Item = Arc<RenderImage>> + '_ {
        self.fill.iter().chain(&self.edge).flatten().cloned()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Motion([StateTransition; 3]);

impl Motion {
    pub fn settled(active: bool) -> Self {
        Self([StateTransition::settled(active); 3])
    }

    pub fn retarget(&mut self, active: bool, timings: [Option<Timing>; 3], now: Duration) {
        for (track, timing) in self.0.iter_mut().zip(timings) {
            track.retarget(active, timing, now);
        }
    }

    pub fn sample(self, now: Duration) -> ([f32; 3], bool) {
        let samples = self.0.map(|track| track.sample(now));
        (
            samples.map(|(weight, _)| weight.clamp(0.0, 1.0) as f32),
            samples.iter().any(|(_, running)| *running),
        )
    }
}

fn fill(paint: &Paint, width: f32, height: f32) -> Option<Arc<RenderImage>> {
    let background = Background::new(paint, |_| None, (0.0, 0.0)).expect("compile row fill");
    let radius = paint.border_radius.unwrap_or(0.0);
    rasterize(width, height, |x, y| {
        let mut color = background.sample(x, y, width, height);
        color[3] *= rounded_coverage(x, y, width, height, radius);
        color
    })
}

// The supported ::after uses inset: 0 and a two-layer subtract mask.
// Chromium paints the gradient in the border box around the padding-box
// cutout. The pseudo-element begins inside the originating row's border.
fn edge(paint: &Paint, width: f32, height: f32) -> Option<Arc<RenderImage>> {
    let after = paint
        .decorations
        .iter()
        .find(|layer| layer.pseudo == "after")?;
    let effects = &after.effects;
    let mut masks = layers(effects.get("mask")?);
    let source = Gradient::parse(masks.next()?)?;
    let destination = Gradient::parse(masks.next()?)?;
    if masks.next().is_some()
        || effects.get("mask-clip")?.as_str() != "padding-box, border-box"
        || effects.get("mask-composite")?.as_str() != "subtract"
        || effects.get("mask-repeat")?.as_str() != "no-repeat"
        || ["left", "top", "right", "bottom"]
            .iter()
            .any(|&side| after.placement.get(side).is_none_or(|value| value != "0px"))
    {
        return None;
    }

    let row_border = paint.border.as_ref().map_or(0.0, |border| border.width);
    let border = after.border_width;
    let w = width - row_border * 2.0;
    let h = height - row_border * 2.0;
    let inner_w = w - border * 2.0;
    let inner_h = h - border * 2.0;
    if inner_w <= 0.0 || inner_h <= 0.0 {
        return None;
    }
    let background = Background::new(
        &Paint {
            effects: effects.clone(),
            ..Paint::default()
        },
        |_| None,
        (0.0, 0.0),
    )
    .expect("compile row edge");
    rasterize(width, height, |x, y| {
        let (x, y) = (x - row_border, y - row_border);
        let (ix, iy) = (x - border, y - border);
        let outer = rounded_coverage(x, y, w, h, after.radius);
        let inner = rounded_coverage(ix, iy, inner_w, inner_h, (after.radius - border).max(0.0));
        let gradient = destination.sample(x, y, w, h)[3];
        let cutout = inner * (1.0 - source.sample(ix, iy, inner_w, inner_h)[3]);
        let mask = gradient * (outer - cutout).max(0.0);
        let mut color = background.sample(x, y, w, h);
        color[3] *= mask;
        color
    })
}

fn rasterize(
    width: f32,
    height: f32,
    sample: impl Fn(f32, f32) -> [f32; 4],
) -> Option<Arc<RenderImage>> {
    let image = RgbaImage::from_fn(width.round() as u32, height.round() as u32, |x, y| {
        Rgba(
            sample(x as f32 + 0.5, y as f32 + 0.5)
                .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8),
        )
    });
    image
        .pixels()
        .any(|pixel| pixel[3] > 0)
        .then(|| gpu_texture(image))
}
