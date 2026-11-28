use gpui::{
    ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, Keystroke, MouseButton,
    MouseDownEvent, Styled, Window, div, font, prelude::*, px, rgba,
};
use serde::Deserialize;

use super::{MenuView, contains};

#[derive(Deserialize)]
pub(super) struct Footer {
    label: Label,
    button: Button,
    pub(super) ranges: [Range; 2],
}

#[cfg(test)]
impl Footer {
    pub(super) fn label_bounds(&self) -> [f32; 4] {
        self.label.bounds
    }

    pub(super) fn button_bounds(&self) -> [f32; 4] {
        self.button.label.bounds
    }
}

#[derive(Deserialize)]
struct Label {
    text: String,
    bounds: [f32; 4],
    typography: Typography,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Button {
    #[serde(flatten)]
    label: Label,
    background: [u8; 4],
    focus_color: [u8; 4],
    radius: f32,
    border_width: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Typography {
    font: String,
    size: f32,
    weight: f32,
    italic: bool,
    line_height: f32,
    color: [u8; 4],
}

impl Typography {
    fn apply(&self, element: Div) -> Div {
        element
            .font(font(&self.font))
            .text_size(px(self.size))
            .font_weight(FontWeight(self.weight))
            .line_height(px(self.line_height))
            .text_color(rgba(u32::from_be_bytes(self.color)))
            .when(self.italic, |element| element.italic())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Range {
    bounds: [f32; 4],
    min: i32,
    max: i32,
    step: i32,
    pub(super) value: i32,
    padding: [f32; 2],
    thumb: f32,
    thumb_color: [u8; 4],
    track_color: [u8; 4],
}

impl Range {
    #[cfg(test)]
    pub(super) fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    fn travel(&self) -> (f32, f32) {
        let radius = self.thumb / 2.0;
        let start = self.padding[0] + radius;
        let end = self.bounds[2] - self.padding[1] - radius;
        (start, end)
    }

    fn thumb_center(&self, value: i32) -> f32 {
        let (start, end) = self.travel();
        start + (end - start) * (value - self.min) as f32 / (self.max - self.min) as f32
    }

    fn value_at(&self, x: f32) -> i32 {
        let (start, end) = self.travel();
        let progress = ((x - start) / (end - start)).clamp(0.0, 1.0);
        let steps = (progress * (self.max - self.min) as f32 / self.step as f32).round();
        self.clamp(self.min + self.step * steps as i32)
    }

    fn key_value(&self, key: &str, current: i32) -> Option<i32> {
        Some(self.clamp(match key {
            "left" | "down" => current - self.step,
            "right" | "up" => current + self.step,
            "home" => self.min,
            "end" => self.max,
            _ => return None,
        }))
    }

    fn clamp(&self, value: i32) -> i32 {
        value.clamp(self.min, self.max)
    }
}

pub(super) struct FooterFocus {
    button: FocusHandle,
    ranges: [FocusHandle; 2],
}

impl FooterFocus {
    pub(super) fn new(cx: &mut Context<MenuView>) -> Self {
        let focus = || cx.focus_handle().tab_stop(true);
        Self {
            button: focus(),
            ranges: [focus(), focus()],
        }
    }
}

pub(super) struct Drag {
    index: usize,
    grab_offset: f32,
}

impl MenuView {
    fn footer_origin(&self) -> (f32, f32) {
        let config = self.footer_config();
        let [left, top, _, height] = config.footer_bounds;
        let (width, viewport_height) = config.viewport;
        let width_change = self.dimensions.0 as f32 / width - 1.0;
        let bottom = viewport_height - top - height;
        (
            left * width_change,
            self.dimensions.1 as f32 - viewport_height - bottom * width_change,
        )
    }

    fn footer_position(&self, [x, y, width, height]: [f32; 4]) -> [f32; 4] {
        let (dx, dy) = self.footer_origin();
        [x + dx, y + dy, width, height]
    }

    pub(super) fn slider_at(&self, position: gpui::Point<gpui::Pixels>) -> Option<usize> {
        if self.inside(position) {
            return None;
        }
        self.footer_config().footer.ranges.iter().position(|range| {
            contains(
                self.footer_position(range.bounds),
                (position.x.into(), position.y.into()),
            )
        })
    }

    pub(super) fn move_slider(&mut self, x: f32, cx: &mut Context<Self>) {
        if let Some(Drag { index, grab_offset }) = self.drag {
            let range = &self.footer_config().footer.ranges[index];
            let [left, ..] = self.footer_position(range.bounds);
            self.set_hue(index, range.value_at(x - left - grab_offset), cx);
        }
    }

    fn start_slider(&mut self, index: usize, x: f32, cx: &mut Context<Self>) {
        let range = &self.footer_config().footer.ranges[index];
        let [left, ..] = self.footer_position(range.bounds);
        let offset = x - left - range.thumb_center(self.hues[index]);
        self.drag = Some(Drag {
            index,
            grab_offset: if offset.abs() <= range.thumb / 2.0 {
                offset
            } else {
                0.0
            },
        });
        self.move_slider(x, cx);
        cx.notify();
    }

    pub(super) fn randomize(&mut self, cx: &mut Context<Self>) {
        let ranges = &self.footer_config().footer.ranges;
        // Preserve the Pen's paired hue distribution and change both controls.
        let hues = loop {
            let first = rand::random_range(120..360);
            let second = first - 80 + rand::random_range(-30..30);
            let hues = [ranges[0].clamp(first), ranges[1].clamp(second)];
            if hues[0] != self.hues[0] && hues[1] != self.hues[1] {
                break hues;
            }
        };
        self.set_hues(hues, cx);
    }

    pub(super) fn render_footer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let focus = self
            .footer_focus
            .get_or_insert_with(|| FooterFocus::new(cx));
        let button_focus = focus.button.clone();
        let range_focus = focus.ranges.clone();
        let config = self.footer_config();
        let footer = &config.footer;
        let [left, top, width, height] = self.footer_position(config.footer_bounds);
        let relative = |[x, y, w, h]: [f32; 4]| {
            [
                x - config.footer_bounds[0],
                y - config.footer_bounds[1],
                w,
                h,
            ]
        };
        let place = |[x, y, width, height]: [f32; 4]| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                .h(px(height))
        };
        let label = &footer.label;
        let heading = label.typography.apply(div().whitespace_nowrap());
        let randomize = &footer.button;
        let button = randomize.label.typography.apply(
            place(relative(randomize.label.bounds))
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(u32::from_be_bytes(randomize.background)))
                .border(px(randomize.border_width))
                .border_color(gpui::transparent_black())
                .rounded(px(randomize.radius))
                .cursor_pointer(),
        );
        let focus_color = rgba(u32::from_be_bytes(randomize.focus_color));
        let button = button
            .id("neon-randomize")
            .debug_selector(|| "neon-randomize".to_owned())
            .track_focus(&button_focus)
            .focus(move |style| style.border_color(focus_color))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    if !view.inside(event.position) {
                        window.focus(&button_focus);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_click(cx.listener(|view, event: &ClickEvent, _, cx| {
                if matches!(event, ClickEvent::Keyboard(_)) || !view.inside(event.position()) {
                    view.randomize(cx);
                }
            }))
            .child(randomize.label.text.clone());

        let id = config.footer_id.clone();
        let mut element = place([left, top, width, height])
            .debug_selector(|| id)
            .child(
                place(relative(label.bounds))
                    .debug_selector(|| "neon-footer-label".to_owned())
                    .flex()
                    .items_center()
                    .child(heading.child(label.text.clone())),
            )
            .child(button);

        for (index, (range, focus)) in footer.ranges.iter().zip(range_focus).enumerate() {
            let focused = focus.is_focused(window);
            let scale = if focused {
                2.0
            } else if self.slider_over == Some(index) {
                1.33
            } else {
                1.0
            };
            let diameter = range.thumb * scale;
            let color = if focused {
                self.stage.as_ref().unwrap().palette.accents[index]
            } else {
                rgba(u32::from_be_bytes(range.track_color))
            };
            let center = range.thumb_center(self.hues[index]);
            let height = range.bounds[3];
            element = element.child(
                place(relative(range.bounds))
                    .rounded_full()
                    .bg(color)
                    .cursor_pointer()
                    .id(("neon-hue", index))
                    .debug_selector(move || format!("neon-hue-{index}"))
                    .track_focus(&focus)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            if !view.inside(event.position) {
                                window.focus(&focus);
                                view.start_slider(index, event.position.x.into(), cx);
                                cx.stop_propagation();
                            }
                        }),
                    )
                    .on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
                        let range = &view.footer_config().footer.ranges[index];
                        if let Some(value) = range.key_value(&event.keystroke.key, view.hues[index])
                        {
                            view.set_hue(index, value, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        place([
                            center - diameter / 2.0,
                            (height - diameter) / 2.0,
                            diameter,
                            diameter,
                        ])
                        .rounded_full()
                        .bg(rgba(u32::from_be_bytes(range.thumb_color))),
                    ),
            );
        }
        element
    }
}

pub(super) fn move_focus(key: &Keystroke, window: &mut Window) -> bool {
    let modifiers = key.modifiers;
    if key.key != "tab"
        || modifiers.alt
        || modifiers.control
        || modifiers.platform
        || modifiers.function
    {
        return false;
    }
    if modifiers.shift {
        window.focus_prev();
    } else {
        window.focus_next();
    }
    true
}
