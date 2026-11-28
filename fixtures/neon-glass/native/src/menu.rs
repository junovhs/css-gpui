mod footer;
mod palette;
mod rows;

use std::{
    borrow::Cow,
    error::Error,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use css_gpui::{paint::Rect, transition::sample_cubic_bezier};
use image::RgbaImage;

use gpui::{
    App, AssetSource, Context, MouseButton, MouseExitEvent, Pixels, Point, Render, RenderImage,
    SharedString, Window, canvas, div, prelude::*, px,
};
use serde_json::Value;

use crate::effects::{CompositedFrame, GlassComposer, PreparedBackdrop, gpu_texture};
use footer::{Drag, Footer, FooterFocus};
use palette::Palette;
use rows::{Motion, Paints, Style};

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
const PALETTES_IN_FLIGHT: usize = 3;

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
    easing: [f64; 4],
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
    bounds: Rect,
    texture: Arc<RenderImage>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PaletteRequest {
    revision: u64,
    dimensions: (u32, u32),
}

struct PaletteFrame {
    request: PaletteRequest,
    stage: Stage,
    glass: Glass,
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
        Glass::from_frame(panel, frame)
    }
}

impl Glass {
    fn from_frame(panel: Rect, frame: CompositedFrame) -> Self {
        let (width, height) = frame.effects.dimensions();
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        let mut overlay = frame.effects;
        for (y, (front, behind)) in overlay
            .chunks_exact_mut(width as usize * 4)
            .zip(frame.stage.chunks_exact(width as usize * 4))
            .enumerate()
        {
            for (x, (front, behind)) in front
                .chunks_exact_mut(4)
                .zip(behind.chunks_exact(4))
                .enumerate()
            {
                if front == behind {
                    front.fill(0);
                } else {
                    let (x, y) = (x as u32, y as u32);
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x + 1);
                    bottom = bottom.max(y + 1);
                }
            }
        }
        let (bounds, cropped) = if right > left && bottom > top {
            let bounds = Rect {
                x: left as i32,
                y: top as i32,
                width: right - left,
                height: bottom - top,
            };
            let mut pixels = Vec::with_capacity(bounds.width as usize * bounds.height as usize * 4);
            for row in overlay
                .chunks_exact(width as usize * 4)
                .take(bottom as usize)
                .skip(top as usize)
            {
                pixels.extend_from_slice(&row[left as usize * 4..right as usize * 4]);
            }
            (
                bounds,
                RgbaImage::from_raw(bounds.width, bounds.height, pixels).unwrap(),
            )
        } else {
            (
                Rect {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                },
                RgbaImage::new(1, 1),
            )
        };
        Glass {
            panel,
            bounds,
            texture: gpu_texture(cropped),
        }
    }
}

pub struct MenuView {
    initial_palette: Arc<Palette>,
    initial_hues: [i32; 2],
    palette_revision: u64,
    presented_revision: u64,
    pending_palettes: Vec<PaletteRequest>,
    completed_palette: Option<PaletteFrame>,
    hues: [i32; 2],
    footer_focus: Option<FooterFocus>,
    slider_over: Option<usize>,
    drag: Option<Drag>,
    stage: Option<Stage>,
    glass: Option<Glass>,
    row_motions: Vec<Motion>,
    row_clock: Option<Instant>,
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
        let (scene, accents, row_styles) = palette::resolve(hues);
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
        let selected = CONFIGS[0].initial_selection;
        let row_motions = (0..row_styles[0].len())
            .map(|index| Motion::settled(selected == Some(index)))
            .collect();
        Ok(Self {
            initial_palette: Arc::new(Palette {
                composer,
                accents,
                rows: rasterize_rows(&row_styles),
            }),
            initial_hues: hues,
            palette_revision: 0,
            presented_revision: 0,
            pending_palettes: Vec::with_capacity(PALETTES_IN_FLIGHT),
            completed_palette: None,
            hues,
            footer_focus: None,
            slider_over: None,
            drag: None,
            stage: None,
            glass: None,
            row_motions,
            row_clock: None,
            shift,
            dimensions: (1100, 760),
            origin: (0.0, 0.0),
            initialized: false,
            positioned_by_click: false,
            visible: true,
            accepts_input: true,
            opacity: 1.0,
            hovered: None,
            selected,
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
            self.palette_revision += 1;
            if !self.accepts_input {
                self.animate(true, cx);
            }
            if self.initialized && self.pending_palettes.is_empty() {
                self.request_palette(cx);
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

    fn row_time(&self, cx: &App) -> Duration {
        self.row_clock.map_or(Duration::ZERO, |started| {
            cx.background_executor().now() - started
        })
    }

    fn set_rows(
        &mut self,
        hovered: Option<usize>,
        selected: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if (self.hovered, self.selected) == (hovered, selected) {
            return;
        }
        self.row_clock
            .get_or_insert_with(|| cx.background_executor().now());
        let now = self.row_time(cx);
        self.hovered = hovered;
        self.selected = selected;
        let palette = self
            .stage
            .as_ref()
            .map_or(&self.initial_palette, |stage| &stage.palette);
        let paints = &palette.rows[usize::from(self.narrow())];
        for (index, (motion, paint)) in self.row_motions.iter_mut().zip(paints).enumerate() {
            let active = hovered == Some(index) || selected == Some(index);
            motion.retarget(active, paint.timings[usize::from(active)], now);
        }
        cx.notify();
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
                        view.opacity = start
                            + (target - start)
                                * sample_cubic_bezier(progress.into(), easing) as f32;
                        if !open && elapsed >= RESET_MS {
                            view.set_rows(view.hovered, None, cx);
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
        }
        if let Some(frame) = self.completed_palette.take()
            && frame.request.dimensions == dimensions
            && (self.drag.is_some() || frame.request.revision == self.palette_revision)
        {
            self.presented_revision = frame.request.revision;
            self.replace_stage(frame.stage, window);
            self.glass = Some(frame.glass);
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
    }

    fn replace_stage(&mut self, stage: Stage, window: &mut Window) {
        let palette = Arc::clone(&stage.palette);
        if let Some(previous) = self.stage.replace(stage) {
            window.drop_image(previous.texture).ok();
            if !Arc::ptr_eq(&previous.palette, &palette) {
                for texture in previous
                    .palette
                    .rows
                    .iter()
                    .flatten()
                    .flat_map(Paints::textures)
                {
                    window.drop_image(texture).ok();
                }
            }
        }
        if let Some(previous) = self.glass.take() {
            window.drop_image(previous.texture).ok();
        }
    }

    fn request_palette(&mut self, cx: &mut Context<Self>) {
        let request = PaletteRequest {
            revision: self.palette_revision,
            dimensions: self.dimensions,
        };
        if self.pending_palettes.len() >= PALETTES_IN_FLIGHT
            || self.presented_revision == request.revision
            || self.pending_palettes.contains(&request)
        {
            return;
        }
        self.pending_palettes.push(request);
        let initial = Arc::clone(&self.initial_palette);
        let hues = self.hues;
        let initial_hues = self.initial_hues;
        let dimensions = self.dimensions;
        let shift = self.shift;
        let panel = self.panel();
        // Keep the thumb on the input thread and sample the most recent hue
        // when a worker slot opens. The small pipeline overlaps independent
        // palettes during a drag without queuing up past pointer positions.
        let task = cx.background_executor().spawn(async move {
            let palette = if hues == initial_hues {
                initial
            } else {
                let (scene, accents, styles) = palette::resolve(hues);
                let composer = initial
                    .composer
                    .with_scene(scene)
                    .expect("resolve palette glass");
                Arc::new(Palette {
                    composer,
                    accents,
                    rows: rasterize_rows(&styles),
                })
            };
            let stage = Stage::prepare(dimensions, hues, palette, shift);
            let glass = stage.glass(panel);
            (stage, glass)
        });
        cx.spawn(async move |entity, cx| {
            let (stage, glass) = task.await;
            let _ = entity.update(cx, |view, cx| {
                view.pending_palettes.retain(|pending| *pending != request);
                if request.dimensions == view.dimensions
                    && request.revision > view.presented_revision
                    && view
                        .completed_palette
                        .as_ref()
                        .is_none_or(|ready| ready.request.revision < request.revision)
                {
                    view.completed_palette = Some(PaletteFrame {
                        request,
                        stage,
                        glass,
                    });
                }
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
            let glass = self.glass.as_ref().unwrap();
            let bounds = glass.bounds;
            root = root.child(
                texture(Arc::clone(&glass.texture))
                    .top(px(bounds.y as f32))
                    .left(px(bounds.x as f32))
                    .w(px(bounds.width as f32))
                    .h(px(bounds.height as f32))
                    .opacity(self.opacity),
            );
            let now = self.row_time(cx);
            let config_index = usize::from(self.narrow());
            let paints = &self.stage.as_ref().unwrap().palette.rows[config_index];
            let mut foreground = Vec::with_capacity(paints.len());
            let mut running = false;
            for (index, (paint, motion)) in paints.iter().zip(&self.row_motions).enumerate() {
                let ([color, fill, edge], animating) = motion.sample(now);
                running |= animating;
                foreground.push(paint.foreground(color));
                let [x, y, width, height] = self.config().rows[index].bounds;
                for (image, opacity) in paint.layers(fill, edge) {
                    root = root.child(
                        texture(image)
                            .left(px(x + self.origin.0))
                            .top(px(y + self.origin.1))
                            .w(px(width))
                            .h(px(height))
                            .opacity(self.opacity * opacity),
                    );
                }
            }
            if running {
                window.request_animation_frame();
            }
            let menu = if self.narrow() {
                let colors = std::array::from_fn(|i| foreground[i]);
                narrow::overlay::render_scene(action, colors).into_any_element()
            } else {
                let colors = std::array::from_fn(|i| foreground[i]);
                wide::overlay::render_scene(action, colors).into_any_element()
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
        let entity = cx.weak_entity();
        root.child(
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                        if phase.bubble() {
                            let _ = entity.update(cx, |view, cx| {
                                view.set_rows(None, view.selected, cx);
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0(),
        )
        .on_key_down(|event, window, cx| {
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
                    view.set_rows(None, view.selected, cx);
                    view.animate(true, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &gpui::MouseDownEvent, window, cx| {
                if view.inside(event.position) {
                    let row = view.row_at(event.position);
                    view.set_rows(row, row, cx);
                } else if view.accepts_input {
                    view.set_rows(None, view.selected, cx);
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
            view.set_rows(row, view.selected, cx);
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

fn texture(image: Arc<RenderImage>) -> gpui::Div {
    // GPUI's Canvas uses its style for layout, but only interactive elements
    // propagate their element opacity to primitives painted by a child.
    div().absolute().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                window
                    .paint_image(bounds, Default::default(), image, 0, false)
                    .expect("paint scene texture");
            },
        )
        .size_full(),
    )
}

fn contains(bounds: [f32; 4], (x, y): (f32, f32)) -> bool {
    let [left, top, width, height] = bounds;
    (left..left + width).contains(&x) && (top..top + height).contains(&y)
}

fn rasterize_rows(styles: &[Vec<[Style; 2]>; 2]) -> [Vec<Paints>; 2] {
    let mut cache = Vec::new();
    std::array::from_fn(|index| {
        let config = &CONFIGS[index];
        assert_eq!(styles[index].len(), config.rows.len());
        styles[index]
            .iter()
            .zip(&config.rows)
            .map(|(style, row)| {
                let [_, _, width, height] = row.bounds;
                Paints::new(style, (width, height), &mut cache)
            })
            .collect()
    })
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
        let start = point(px(244.0), px(726.0));
        let earlier = point(px(84.0), px(726.0));
        cx.simulate_mouse_move(start, None, modifiers);
        cx.simulate_mouse_down(start, MouseButton::Left, modifiers);
        cx.simulate_mouse_move(earlier, Some(MouseButton::Left), modifiers);
        redraw(cx);
        cx.simulate_mouse_up(start, MouseButton::Left, modifiers);
        redraw(cx);
        cx.run_until_parked();
        redraw(cx);
        cx.read(|app| {
            let menu = view.read(app);
            assert_eq!(menu.hues, [255, 222]);
            assert_eq!(menu.stage.as_ref().unwrap().hues, menu.hues);
            let (stage, glass) = images(menu);
            assert_eq!(stage.as_bytes(0), initial_stage.as_bytes(0));
            assert_eq!(glass.as_bytes(0), initial_glass.as_bytes(0));
        });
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
                let glass = menu.glass.as_ref().unwrap();
                let bounds = glass.bounds;
                let pixels = glass.texture.as_bytes(0).unwrap();
                let panel = menu.panel();
                let (x, y) = (panel.x + 100, panel.y + 100);
                let canvas_offset = 4 * (y * width as i32 + x) as usize;
                let offset = 4 * ((y - bounds.y) * bounds.width as i32 + x - bounds.x) as usize;
                assert_eq!(pixels[offset + 3], 255);
                assert_ne!(
                    &pixels[offset..offset + 3],
                    &canvas[canvas_offset..canvas_offset + 3]
                );
                samples.push(pixels[offset..offset + 3].to_vec());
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
                let paint =
                    &menu.stage.as_ref().unwrap().palette.rows[usize::from(menu.narrow())][1];
                assert!(paint.layers(1.0, 0.0).next().is_some());
            });
            advance(cx, 48);
            let (before_switch, next_row) = cx.read(|app| {
                let menu = view.read(app);
                let (weights, running) = menu.row_motions[1].sample(menu.row_time(app));
                assert!(running);
                assert!(weights.into_iter().all(|value| value > 0.0 && value < 1.0));
                (weights, menu.config().rows[2].id.as_str())
            });
            let next = cx.debug_bounds(next_row).expect("generated Messages row");
            let next_center = point(
                next.origin.x + next.size.width / 2.0,
                next.origin.y + next.size.height / 2.0,
            );
            cx.simulate_mouse_move(next_center, None, Modifiers::default());
            cx.read(|app| {
                let menu = view.read(app);
                let ([color, fill, edge], _) = menu.row_motions[1].sample(menu.row_time(app));
                assert_eq!([color, fill], before_switch[..2]);
                assert_eq!(edge, 0.0);
            });
            advance(cx, 32);
            cx.read(|app| {
                let menu = view.read(app);
                let now = menu.row_time(app);
                let ([_, outgoing, _], _) = menu.row_motions[1].sample(now);
                let ([_, incoming, _], _) = menu.row_motions[2].sample(now);
                assert!(outgoing > 0.0 && outgoing < before_switch[1]);
                assert!(incoming > 0.0 && incoming < 1.0);
            });
            cx.simulate_mouse_move(row_center, None, Modifiers::default());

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
