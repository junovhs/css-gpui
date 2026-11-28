mod footer;
mod palette;

use std::{
    borrow::Cow,
    error::Error,
    sync::{Arc, LazyLock},
    time::Duration,
};

use css_gpui::paint::{Background, Rect, rounded_coverage};
use gpui::{
    App, AssetSource, Context, MouseButton, Pixels, Point, Render, RenderImage, SharedString,
    Window, canvas, div, prelude::*, px,
};
use image::{Rgba, RgbaImage};
use serde_json::Value;

use crate::effects::{GlassComposer, PreparedBackdrop, gpu_texture};
use footer::{Drag, Footer, FooterFocus};
use palette::Palette;

mod wide {
    pub(super) mod stage {
        include!(concat!(env!("OUT_DIR"), "/stage-1100.rs"));
    }
    pub(super) mod overlay {
        include!(concat!(env!("OUT_DIR"), "/overlay-1100.rs"));
    }
    pub(super) const CONFIG: &str = include_str!(concat!(env!("OUT_DIR"), "/live-1100.json"));
}

mod narrow {
    pub(super) mod stage {
        include!(concat!(env!("OUT_DIR"), "/stage-390.rs"));
    }
    pub(super) mod overlay {
        include!(concat!(env!("OUT_DIR"), "/overlay-390.rs"));
    }
    pub(super) const CONFIG: &str = include_str!(concat!(env!("OUT_DIR"), "/live-390.json"));
}

const BACKDROP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/abstract-light.jpg"));
const NOISE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/noise-base.png"));
include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

pub fn register_fonts(app: &App) -> gpui::Result<()> {
    app.text_system()
        .add_fonts(FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect())
}

const RESET_MS: u64 = 200;

struct Assets(Vec<Box<dyn AssetSource>>);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        for source in &self.0 {
            if let Some(data) = source.load(path)? {
                return Ok(Some(data));
            }
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut names = Vec::new();
        for source in &self.0 {
            names.extend(source.list(path)?);
        }
        names.sort();
        names.dedup();
        Ok(names)
    }
}

pub fn scene_assets() -> impl AssetSource {
    Assets(vec![
        Box::new(wide::stage::scene_assets()),
        Box::new(wide::overlay::scene_assets()),
        Box::new(narrow::stage::scene_assets()),
        Box::new(narrow::overlay::scene_assets()),
    ])
}

struct Row {
    #[cfg(test)]
    id: String,
    #[cfg(test)]
    label: String,
    bounds: [f32; 4],
}

struct Config {
    viewport: (f32, f32),
    menu: [f32; 4],
    footer: Footer,
    footer_id: String,
    footer_bounds: [f32; 4],
    rows: Vec<Row>,
    fade: u64,
    hide: u64,
    easing: [f32; 4],
    initial_selection: Option<usize>,
}

impl Config {
    fn parse(input: &str) -> Self {
        let config: Value = serde_json::from_str(input).unwrap();
        let menu: [f32; 4] =
            serde_json::from_value(config["geometry"]["boxes"]["menu"].clone()).unwrap();
        let rows = config["geometry"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(_index, row)| {
                let mut bounds: [f32; 4] = serde_json::from_value(row["bounds"].clone()).unwrap();
                bounds[0] -= menu[0];
                bounds[1] -= menu[1];
                Row {
                    #[cfg(test)]
                    id: config["rowIds"][_index].as_str().unwrap().to_owned(),
                    #[cfg(test)]
                    label: row["label"].as_str().unwrap().to_owned(),
                    bounds,
                }
            })
            .collect();
        let easing = serde_json::from_value(config["ease"].clone()).unwrap();
        Self {
            viewport: (
                config["geometry"]["width"].as_f64().unwrap() as f32,
                config["geometry"]["height"].as_f64().unwrap() as f32,
            ),
            menu,
            footer: serde_json::from_value(config["geometry"]["footer"].clone()).unwrap(),
            footer_id: config["footerId"].as_str().unwrap().to_owned(),
            footer_bounds: serde_json::from_value(config["geometry"]["boxes"]["footer"].clone())
                .unwrap(),
            rows,
            fade: config["fadeMs"].as_f64().unwrap() as u64,
            hide: config["hideMs"].as_f64().unwrap() as u64,
            easing,
            initial_selection: config["initialSelection"].as_u64().map(|row| row as usize),
        }
    }
}

static CONFIGS: LazyLock<[Config; 2]> =
    LazyLock::new(|| [Config::parse(wide::CONFIG), Config::parse(narrow::CONFIG)]);

struct Stage {
    dimensions: (u32, u32),
    hues: [i32; 2],
    palette: Arc<Palette>,
    prepared: PreparedBackdrop,
    texture: Arc<RenderImage>,
}

struct Glass {
    panel: Rect,
    texture: Arc<RenderImage>,
}

impl Stage {
    fn prepare(dimensions: (u32, u32), hues: [i32; 2], palette: Arc<Palette>, shift: f32) -> Self {
        let prepared = palette
            .composer
            .prepare(dimensions, (shift, 0.0))
            .expect("paint authored backdrop");
        let texture = gpu_texture(prepared.stage());
        Self {
            dimensions,
            hues,
            palette,
            prepared,
            texture,
        }
    }

    fn glass(&self, panel: Rect) -> Glass {
        let frame = self
            .palette
            .composer
            .rasterize_prepared(&self.prepared, panel)
            .expect("paint the authored glass");
        let mut overlay = frame.effects;
        for (front, behind) in overlay.pixels_mut().zip(frame.stage.pixels()) {
            if front == behind {
                *front = Rgba([0; 4]);
            }
        }
        Glass {
            panel,
            texture: gpu_texture(overlay),
        }
    }
}

pub struct MenuView {
    initial_palette: Arc<Palette>,
    initial_hues: [i32; 2],
    pending_palette: bool,
    completed_palette: Option<(Stage, Glass)>,
    hues: [i32; 2],
    footer_focus: Option<FooterFocus>,
    slider_over: Option<usize>,
    drag: Option<Drag>,
    stage: Option<Stage>,
    glass: Option<Glass>,
    hover_texture: Option<(usize, Arc<RenderImage>)>,
    shift: f32,
    dimensions: (u32, u32),
    origin: (f32, f32),
    initialized: bool,
    positioned_by_click: bool,
    visible: bool,
    accepts_input: bool,
    opacity: f32,
    hovered: Option<usize>,
    selected: Option<usize>,
    generation: u64,
}

impl MenuView {
    pub fn new(shift: f32) -> Result<Self, Box<dyn Error>> {
        let hues = std::array::from_fn(|index| CONFIGS[0].footer.ranges[index].value);
        let (scene, accents, hover) = palette::resolve(hues);
        let composer = GlassComposer::from_images(scene, |url| {
            let bytes = if url.ends_with("/abstract-light.jpg") {
                BACKDROP
            } else if url.ends_with("/noise-base.png") {
                NOISE
            } else {
                return Err(format!("unrecognized image {url}").into());
            };
            Ok(image::load_from_memory(bytes)?.into_rgba8())
        })?;
        Ok(Self {
            initial_palette: Arc::new(Palette {
                composer,
                accents,
                hover,
            }),
            initial_hues: hues,
            pending_palette: false,
            completed_palette: None,
            hues,
            footer_focus: None,
            slider_over: None,
            drag: None,
            stage: None,
            glass: None,
            hover_texture: None,
            shift,
            dimensions: (1100, 760),
            origin: (0.0, 0.0),
            initialized: false,
            positioned_by_click: false,
            visible: true,
            accepts_input: true,
            opacity: 1.0,
            hovered: None,
            selected: CONFIGS[0].initial_selection,
            generation: 0,
        })
    }

    fn narrow(&self) -> bool {
        self.dimensions.0 <= 480
    }

    fn config(&self) -> &'static Config {
        &CONFIGS[usize::from(self.narrow())]
    }

    fn footer_config(&self) -> &'static Config {
        // Stack the controls if the wide footer's tracks would run off the window.
        &CONFIGS[usize::from(self.dimensions.0 < 700)]
    }

    fn set_hue(&mut self, index: usize, hue: i32, cx: &mut Context<Self>) {
        let mut hues = self.hues;
        hues[index] = hue;
        self.set_hues(hues, cx);
    }

    fn set_hues(&mut self, hues: [i32; 2], cx: &mut Context<Self>) {
        if self.hues != hues {
            self.hues = hues;
            if !self.accepts_input {
                self.animate(true, cx);
            }
            cx.notify();
        }
    }

    fn panel(&self) -> Rect {
        let [_, _, width, height] = self.config().menu;
        Rect {
            x: self.origin.0.round() as i32,
            y: self.origin.1.round() as i32,
            width: width.round() as u32,
            height: height.round() as u32,
        }
    }

    fn inside(&self, position: Point<Pixels>) -> bool {
        self.accepts_input
            && contains(
                [
                    self.origin.0,
                    self.origin.1,
                    self.config().menu[2],
                    self.config().menu[3],
                ],
                (position.x.into(), position.y.into()),
            )
    }

    fn row_at(&self, position: Point<Pixels>) -> Option<usize> {
        self.inside(position)
            .then(|| {
                self.config().rows.iter().position(|row| {
                    contains(
                        row.bounds,
                        (
                            f32::from(position.x) - self.origin.0,
                            f32::from(position.y) - self.origin.1,
                        ),
                    )
                })
            })
            .flatten()
    }

    fn place(&mut self, x: f32, y: f32) {
        let [_, _, width, height] = self.config().menu;
        self.origin = (
            x.clamp(0.0, (self.dimensions.0 as f32 - width - 30.0).max(0.0)),
            y.clamp(0.0, (self.dimensions.1 as f32 - height - 20.0).max(0.0)),
        );
    }

    fn animate(&mut self, open: bool, cx: &mut Context<Self>) {
        self.accepts_input = open;
        self.visible = true;
        self.generation += 1;
        let generation = self.generation;
        let start = self.opacity;
        let target = if open { 1.0 } else { 0.0 };
        let config = self.config();
        let fade = config.fade;
        let easing = config.easing;
        let end = if open {
            fade
        } else {
            config.hide.max(fade).max(RESET_MS)
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |entity, cx| {
            let mut elapsed = 0;
            while elapsed < end {
                let mut next = (elapsed + 16).min(end);
                for boundary in [fade, RESET_MS] {
                    if elapsed < boundary {
                        next = next.min(boundary);
                    }
                }
                executor.timer(Duration::from_millis(next - elapsed)).await;
                elapsed = next;
                let keep = entity
                    .update(cx, |view, cx| {
                        if view.generation != generation {
                            return false;
                        }
                        let progress = (elapsed as f32 / fade.max(1) as f32).min(1.0);
                        view.opacity = start + (target - start) * ease(progress, easing);
                        if !open && elapsed >= RESET_MS {
                            view.selected = None;
                        }
                        if !open && elapsed == end {
                            view.visible = false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn images(&mut self, window: &mut Window) {
        let viewport = window.viewport_size();
        let dimensions = (
            f32::from(viewport.width).round().max(1.0) as u32,
            f32::from(viewport.height).round().max(1.0) as u32,
        );
        if dimensions != self.dimensions || !self.initialized {
            self.dimensions = dimensions;
            if self.positioned_by_click {
                self.place(self.origin.0, self.origin.1);
            } else {
                let [x, y, _, _] = self.config().menu;
                self.place(x, y);
            }
            self.initialized = true;
            if let Some((_, previous)) = self.hover_texture.take() {
                window.drop_image(previous).ok();
            }
        }
        if let Some((stage, glass)) = self.completed_palette.take() {
            if stage.dimensions == dimensions {
                self.replace_stage(stage, window);
                self.glass = Some(glass);
            }
        }
        if self
            .stage
            .as_ref()
            .is_none_or(|stage| stage.dimensions != dimensions)
        {
            let (hues, palette) = self
                .stage
                .as_ref()
                .map_or((self.initial_hues, &self.initial_palette), |stage| {
                    (stage.hues, &stage.palette)
                });
            let stage = Stage::prepare(dimensions, hues, Arc::clone(palette), self.shift);
            self.replace_stage(stage, window);
        }
        let active = self.panel();
        if self.visible
            && self
                .glass
                .as_ref()
                .is_none_or(|glass| glass.panel != active)
        {
            let glass = self.stage.as_ref().unwrap().glass(active);
            if let Some(previous) = self.glass.replace(glass) {
                window.drop_image(previous.texture).ok();
            }
        }

        let highlight = self.hovered.or(self.selected);
        if self.hover_texture.as_ref().map(|(index, _)| *index) != highlight {
            if let Some((_, previous)) = self.hover_texture.take() {
                window.drop_image(previous).ok();
            }
            if let Some(index) = highlight {
                let row = &self.config().rows[index];
                let hover = &self.stage.as_ref().unwrap().palette.hover[index];
                let width = row.bounds[2].round() as u32;
                let height = row.bounds[3].round() as u32;
                let radius = hover.border_radius.unwrap_or(0.0);
                let paint =
                    Background::new(hover, |_| None, (0.0, 0.0)).expect("compile row hover fill");
                let image = RgbaImage::from_fn(width, height, |x, y| {
                    let x = x as f32 + 0.5;
                    let y = y as f32 + 0.5;
                    let mut pixel = paint.sample(x, y, width as f32, height as f32);
                    pixel[3] *= rounded_coverage(x, y, width as f32, height as f32, radius);
                    Rgba(pixel.map(|channel| (channel * 255.0).round() as u8))
                });
                self.hover_texture = Some((index, gpu_texture(image)));
            }
        }
    }

    fn replace_stage(&mut self, stage: Stage, window: &mut Window) {
        if let Some(previous) = self.stage.replace(stage) {
            window.drop_image(previous.texture).ok();
        }
        if let Some(previous) = self.glass.take() {
            window.drop_image(previous.texture).ok();
        }
        if let Some((_, previous)) = self.hover_texture.take() {
            window.drop_image(previous).ok();
        }
    }

    fn request_palette(&mut self, cx: &mut Context<Self>) {
        if self.pending_palette || self.stage.as_ref().unwrap().hues == self.hues {
            return;
        }
        self.pending_palette = true;
        let initial = Arc::clone(&self.initial_palette);
        let hues = self.hues;
        let initial_hues = self.initial_hues;
        let dimensions = self.dimensions;
        let shift = self.shift;
        let panel = self.panel();
        // Keep the thumb on the input thread. One queued paint at a time lets
        // later drag events replace the next palette without building a backlog.
        let task = cx.background_executor().spawn(async move {
            let palette = if hues == initial_hues {
                initial
            } else {
                let (scene, accents, hover) = palette::resolve(hues);
                let composer = initial
                    .composer
                    .with_scene(scene)
                    .expect("resolve palette glass");
                Arc::new(Palette {
                    composer,
                    accents,
                    hover,
                })
            };
            let stage = Stage::prepare(dimensions, hues, palette, shift);
            let glass = stage.glass(panel);
            (stage, glass)
        });
        cx.spawn(async move |entity, cx| {
            let frame = task.await;
            let _ = entity.update(cx, |view, cx| {
                view.pending_palette = false;
                view.completed_palette = Some(frame);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.images(window);
        self.request_palette(cx);
        let action = |_: &str, _: &mut Window, _: &mut App| {};
        let stage = if self.narrow() {
            narrow::stage::render_scene(action).into_any_element()
        } else {
            wide::stage::render_scene(action).into_any_element()
        };
        let mut root = div()
            .size_full()
            .child(
                texture(Arc::clone(&self.stage.as_ref().unwrap().texture))
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .child(stage)
            .child(self.render_footer(window, cx));
        if self.visible {
            let glass = Arc::clone(&self.glass.as_ref().unwrap().texture);
            // The compositor emits viewport coordinates, including glow outside the panel.
            root = root.child(
                texture(glass)
                    .top_0()
                    .left_0()
                    .size_full()
                    .opacity(self.opacity),
            );
            if let Some((index, highlight)) = &self.hover_texture {
                let [x, y, width, height] = self.config().rows[*index].bounds;
                root = root.child(
                    texture(Arc::clone(highlight))
                        .left(px(x + self.origin.0))
                        .top(px(y + self.origin.1))
                        .w(px(width))
                        .h(px(height))
                        .opacity(self.opacity),
                );
            }
            let menu = if self.narrow() {
                narrow::overlay::render_scene(action).into_any_element()
            } else {
                wide::overlay::render_scene(action).into_any_element()
            };
            root = root.child(
                div()
                    .absolute()
                    .left(px(self.origin.0))
                    .top(px(self.origin.1))
                    .w(px(self.config().menu[2]))
                    .opacity(self.opacity)
                    .child(menu),
            );
        }
        let window_id = window.window_handle().window_id();
        window.use_state(cx, |_, cx| {
            App::observe_keystrokes(cx, move |event, window, cx| {
                if window.window_handle().window_id() == window_id
                    && window.focused(cx).is_none()
                    && event.action.is_none()
                {
                    footer::move_focus(&event.keystroke, window);
                }
            })
        });
        root.on_key_down(|event, window, cx| {
            if footer::move_focus(&event.keystroke, window) {
                cx.stop_propagation();
                window.refresh();
            }
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|view, event: &gpui::MouseDownEvent, _, cx| {
                if !view.inside(event.position) {
                    view.positioned_by_click = true;
                    view.place(event.position.x.into(), event.position.y.into());
                    view.hovered = None;
                    view.animate(true, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                if view.inside(event.position) {
                    view.selected = view.row_at(event.position);
                    cx.notify();
                } else if view.accepts_input {
                    view.hovered = None;
                    view.animate(false, cx);
                }
                if !view.inside(event.position) {
                    window.blur();
                }
            }),
        )
        .on_mouse_move(cx.listener(|view, event: &gpui::MouseMoveEvent, _, cx| {
            if view.drag.is_some() && event.dragging() {
                view.move_slider(event.position.x.into(), cx);
            }
            let slider = view.slider_at(event.position);
            if slider != view.slider_over {
                view.slider_over = slider;
                cx.notify();
            }
            let row = view.row_at(event.position);
            if row != view.hovered {
                view.hovered = row;
                cx.notify();
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(Self::stop_drag))
        .on_mouse_up_out(MouseButton::Left, cx.listener(Self::stop_drag))
    }
}

impl MenuView {
    fn stop_drag(&mut self, event: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.move_slider(event.position.x.into(), cx);
        self.drag = None;
    }
}

fn texture(image: Arc<RenderImage>) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window
                .paint_image(bounds, Default::default(), image, 0, false)
                .expect("paint scene texture");
        },
    )
    .absolute()
}

fn contains(bounds: [f32; 4], (x, y): (f32, f32)) -> bool {
    let [left, top, width, height] = bounds;
    (left..left + width).contains(&x) && (top..top + height).contains(&y)
}

fn ease(progress: f32, [x1, y1, x2, y2]: [f32; 4]) -> f32 {
    if progress <= 0.0 || progress >= 1.0 {
        return progress.clamp(0.0, 1.0);
    }
    let bezier = |t: f32, p1, p2| {
        3.0 * (1.0 - t).powi(2) * t * p1 + 3.0 * (1.0 - t) * t * t * p2 + t.powi(3)
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..14 {
        let mid = (lo + hi) * 0.5;
        if bezier(mid, x1, x2) < progress {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier((lo + hi) * 0.5, y1, y2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext, point, size};

    #[gpui::test]
    fn native_startup_bounds(cx: &mut TestAppContext) {
        // Chromium runs in a separate process. Cargo builds successfully with
        // no oracle present. This file is only read by this native test.
        let oracle = std::env::var_os("NEON_GLASS_BROWSER_GEOMETRY").map(|file| {
            serde_json::from_slice::<Value>(&std::fs::read(file).expect("read Chromium oracle"))
                .expect("parse Chromium oracle")
        });
        for ((width, height), source) in crate::geometry::CASES {
            let reference = oracle.as_ref().map(|geometry| {
                geometry
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|case| case["width"].as_u64() == Some(width as u64))
                    .expect("oracle should cover both viewports")
            });
            let (view, cx) = cx.add_window_view(|_, _| MenuView::new(90.0).unwrap());
            cx.simulate_resize(size(px(width), px(height)));
            redraw(cx);
            let config: &'static Config = &CONFIGS[usize::from(width < 480.0)];
            let panel = cx.read(|app| view.read(app).panel());
            let mut worst: f32 = 0.0;
            let mut check =
                |name: &str, id: &'static str, source: [f32; 4], browser: Option<&Value>| {
                    let bounds = cx
                        .debug_bounds(id)
                        .unwrap_or_else(|| panic!("missing native {name} ({id})"));
                    let actual = [
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                    ];
                    if name == "footer" {
                        assert!(actual[1] >= panel.y as f32 + panel.height as f32);
                    }
                    let delta = |expected: [f32; 4]| {
                        actual
                            .into_iter()
                            .zip(expected)
                            .map(|(x, y)| (x - y).abs())
                            .fold(0.0, f32::max)
                    };
                    assert!(
                        delta(source) <= 1.0,
                        "{width}x{height} {name}: native {actual:?}, source {source:?}"
                    );
                    if let Some(browser) = browser {
                        let browser: [f32; 4] = serde_json::from_value(browser.clone()).unwrap();
                        let error = delta(browser);
                        worst = worst.max(error);
                        assert!(
                            error <= 1.0,
                            "{width}x{height} {name}: native {actual:?}, Chromium {browser:?}"
                        );
                    }
                };
            for &(name, id, bounds) in source {
                check(name, id, bounds, reference.map(|case| &case["boxes"][name]));
            }
            for (index, row) in config.rows.iter().enumerate() {
                let [left, top, width, height] = row.bounds;
                check(
                    &row.label,
                    &row.id,
                    [left + config.menu[0], top + config.menu[1], width, height],
                    reference.map(|case| &case["rows"][index]["bounds"]),
                );
            }
            check(
                "footer",
                &config.footer_id,
                config.footer_bounds,
                reference.map(|case| &case["boxes"]["footer"]),
            );
            check(
                "footer label",
                "neon-footer-label",
                config.footer.label_bounds(),
                reference.map(|case| &case["footer"]["label"]["bounds"]),
            );
            check(
                "Randomize",
                "neon-randomize",
                config.footer.button_bounds(),
                reference.map(|case| &case["footer"]["button"]["bounds"]),
            );
            for (index, range) in config.footer.ranges.iter().enumerate() {
                check(
                    "hue range",
                    ["neon-hue-0", "neon-hue-1"][index],
                    range.bounds(),
                    reference.map(|case| &case["footer"]["ranges"][index]["bounds"]),
                );
            }
            if reference.is_some() {
                println!(
                    "{width}x{height} native versus Chromium: max {worst:.3} CSS px across menu, rows and footer"
                );
            }
        }
    }

    #[gpui::test]
    fn footer_inputs_repaint_the_current_palette_and_reopen_the_menu(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| MenuView::new(0.0).unwrap());
        cx.simulate_resize(size(px(1100.0), px(760.0)));
        redraw(cx);
        let images = |menu: &MenuView| {
            (
                Arc::clone(&menu.stage.as_ref().unwrap().texture),
                Arc::clone(&menu.glass.as_ref().unwrap().texture),
            )
        };
        let (initial_stage, initial_glass) = cx.read(|app| {
            let menu = view.read(app);
            assert_eq!(menu.hues, [255, 222]);
            images(menu)
        });
        let modifiers = Modifiers::default();
        let drag = |cx: &mut VisualTestContext, x, end| {
            let start = point(px(x), px(726.0));
            let end = point(px(end), px(726.0));
            cx.simulate_mouse_move(start, None, modifiers);
            cx.simulate_mouse_down(start, MouseButton::Left, modifiers);
            cx.simulate_mouse_move(end, Some(MouseButton::Left), modifiers);
            cx.simulate_mouse_up(end, MouseButton::Left, modifiers);
            redraw(cx);
            cx.run_until_parked();
            redraw(cx);
        };
        drag(cx, 244.0, 9.0);
        cx.read(|app| {
            let menu = view.read(app);
            assert_eq!(menu.hues, [0, 222]);
            assert_eq!(menu.stage.as_ref().unwrap().hues, menu.hues);
            assert!(menu.accepts_input);
            let (stage, glass) = images(menu);
            assert_ne!(stage.as_bytes(0), initial_stage.as_bytes(0));
            assert_ne!(glass.as_bytes(0), initial_glass.as_bytes(0));
        });
        drag(cx, 545.0, 695.0);
        cx.read(|app| assert_eq!(view.read(app).hues, [0, 360]));
        cx.simulate_mouse_down(point(px(2.0), px(2.0)), MouseButton::Left, modifiers);
        assert!(!cx.read(|app| view.read(app).accepts_input));
        let button = point(px(240.0), px(677.0));
        cx.simulate_mouse_move(button, None, modifiers);
        cx.simulate_mouse_down(button, MouseButton::Left, modifiers);
        cx.simulate_mouse_up(button, MouseButton::Left, modifiers);
        redraw(cx);
        cx.run_until_parked();
        redraw(cx);
        cx.read(|app| {
            let menu = view.read(app);
            assert_ne!(menu.hues[0], 0);
            assert_ne!(menu.hues[1], 360);
            assert!(menu.accepts_input);
            assert_eq!(menu.stage.as_ref().unwrap().hues, menu.hues);
        });
        cx.simulate_keystrokes("tab");
        redraw(cx);
        cx.simulate_keystrokes("home");
        redraw(cx);
        cx.read(|app| assert_eq!(view.read(app).hues[0], 0));
    }

    #[gpui::test]
    fn replays_native_menu_over_both_browser_backdrops(cx: &mut TestAppContext) {
        let mut samples = Vec::new();
        for (width, height, shift, x, y) in [
            (1100.0_f32, 760.0_f32, 0.0_f32, 80.0, 120.0),
            (1100.0, 760.0, 90.0, 1092.0, 752.0),
            (390.0, 844.0, 90.0, 382.0, 836.0),
        ] {
            let view = MenuView::new(shift).unwrap();
            let (view, cx) = cx.add_window_view(|_, _| view);
            cx.simulate_resize(size(px(width), px(height)));
            redraw(cx);
            // Match the browser replay, which clears the initial open state first.
            cx.simulate_mouse_down(
                point(px(2.0), px(2.0)),
                MouseButton::Left,
                Modifiers::default(),
            );
            advance(cx, 512);
            cx.read(|app| assert!(!view.read(app).visible));

            cx.simulate_mouse_down(
                point(px(x), px(y)),
                MouseButton::Right,
                Modifiers::default(),
            );
            advance(cx, 96);
            cx.read(|app| {
                let menu = view.read(app);
                assert!(menu.accepts_input && menu.visible);
                assert!((0.0..1.0).contains(&menu.opacity));
                assert_ne!(menu.opacity, 0.0);
            });
            advance(cx, 160);
            redraw(cx);
            let (row_id, native_origin, expected_row) = cx.read(|app| {
                let menu = view.read(app);
                let [_, _, w, h] = menu.config().menu;
                assert!((menu.origin.0 - x.min(width - w - 30.0)).abs() <= 0.1);
                assert!((menu.origin.1 - y.min(height - h - 20.0)).abs() <= 0.1);
                assert_eq!(menu.opacity, 1.0);
                let row = &menu.config().rows[1];
                assert_eq!(row.label, "Calculator");
                let canvas = menu.stage.as_ref().unwrap().texture.as_bytes(0).unwrap();
                let glass = menu.glass.as_ref().unwrap().texture.as_bytes(0).unwrap();
                let panel = menu.panel();
                let offset = 4 * ((panel.y + 100) * width as i32 + panel.x + 100) as usize;
                assert_eq!(glass[offset + 3], 255);
                assert_ne!(&glass[offset..offset + 3], &canvas[offset..offset + 3]);
                samples.push(glass[offset..offset + 3].to_vec());
                (row.id.as_str(), menu.origin, row.bounds)
            });
            let bounds = cx
                .debug_bounds(row_id)
                .expect("generated native Calculator row");
            let bounds_from_native: [f32; 4] = [
                bounds.origin.x.into(),
                bounds.origin.y.into(),
                bounds.size.width.into(),
                bounds.size.height.into(),
            ];
            let expected = [
                native_origin.0 + expected_row[0],
                native_origin.1 + expected_row[1],
                expected_row[2],
                expected_row[3],
            ];
            assert!(
                bounds_from_native
                    .iter()
                    .zip(expected)
                    .all(|(actual, expected)| (actual - expected).abs() <= 1.0),
                "native hit target {bounds_from_native:?}, expected {expected:?}"
            );
            let row_center = point(
                bounds.origin.x + bounds.size.width / 2.0,
                bounds.origin.y + bounds.size.height / 2.0,
            );
            cx.simulate_mouse_move(row_center, None, Modifiers::default());
            redraw(cx);
            cx.read(|app| {
                let menu = view.read(app);
                assert_eq!(menu.hovered, Some(1));
                let (index, texture) = menu.hover_texture.as_ref().expect("hover color layer");
                assert_eq!(*index, 1);
                assert!(
                    texture
                        .as_bytes(0)
                        .unwrap()
                        .chunks_exact(4)
                        .any(|pixel| pixel[3] > 0)
                );
            });

            cx.simulate_mouse_down(row_center, MouseButton::Right, Modifiers::default());
            cx.read(|app| assert_eq!(view.read(app).origin, native_origin));
            cx.simulate_mouse_down(row_center, MouseButton::Left, Modifiers::default());
            cx.read(|app| assert_eq!(view.read(app).selected, Some(1)));
            cx.simulate_mouse_down(
                point(px(2.0), px(2.0)),
                MouseButton::Left,
                Modifiers::default(),
            );
            cx.read(|app| assert!(!view.read(app).accepts_input));
            advance(cx, 192);
            cx.read(|app| {
                let menu = view.read(app);
                assert_eq!(menu.selected, Some(1));
                assert!(menu.visible);
            });
            advance(cx, 16);
            cx.read(|app| assert!(view.read(app).selected.is_none()));
            advance(cx, 48);
            cx.read(|app| {
                let menu = view.read(app);
                assert_eq!(menu.opacity, 0.0);
                assert!(menu.visible);
            });
            advance(cx, 256);
            redraw(cx);
            cx.read(|app| assert!(!view.read(app).visible));
            cx.simulate_mouse_move(row_center, None, Modifiers::default());
            cx.simulate_mouse_down(row_center, MouseButton::Left, Modifiers::default());
            cx.read(|app| {
                let menu = view.read(app);
                assert!(menu.hovered.is_none() && menu.selected.is_none() && !menu.visible);
            });
            if shift == 0.0 {
                cx.simulate_mouse_down(
                    point(px(80.0), px(120.0)),
                    MouseButton::Right,
                    Modifiers::default(),
                );
                advance(cx, 64);
                cx.simulate_mouse_down(
                    point(px(2.0), px(2.0)),
                    MouseButton::Left,
                    Modifiers::default(),
                );
                advance(cx, 64);
                cx.simulate_mouse_down(
                    point(px(108.0), px(124.0)),
                    MouseButton::Right,
                    Modifiers::default(),
                );
                advance(cx, 512);
                redraw(cx);
                cx.read(|app| {
                    let menu = view.read(app);
                    assert!(menu.accepts_input && menu.visible);
                    assert_eq!(menu.origin, (108.0, 124.0));
                    assert_eq!(menu.opacity, 1.0);
                });
            }
        }
        assert_ne!(samples[0], samples[1]);
    }

    fn advance(cx: &mut VisualTestContext, elapsed: u64) {
        let executor = cx.executor();
        for _ in 0..elapsed {
            executor.advance_clock(Duration::from_millis(1));
            cx.run_until_parked();
        }
    }

    fn redraw(cx: &mut VisualTestContext) {
        cx.update(|window, app| window.draw(app).clear());
    }
}
