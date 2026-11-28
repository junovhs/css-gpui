use std::{borrow::Cow, env, fs};

use gpui::prelude::*;
use gpui::{
    App, Application, Bounds, Context, Render, Window, WindowBounds, WindowOptions, px, size,
};

mod generated;

struct Scene;

impl Render for Scene {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        generated::render_scene(|_, _, _| {})
    }
}

fn main() {
    let width_arg = env::args().nth(1);
    let width = width_arg
        .as_deref()
        .or(option_env!("CSS_GPUI_DEFAULT_WIDTH"))
        .unwrap_or("720")
        .parse::<f32>()
        .expect("window width must be a number");
    let height_env = env::var("CSS_GPUI_HOST_HEIGHT").ok();
    let height = height_env
        .as_deref()
        .or(option_env!("CSS_GPUI_DEFAULT_HEIGHT"))
        .unwrap_or("100")
        .parse::<f32>()
        .expect("window height must be a number");
    Application::new()
        .with_assets(generated::scene_assets())
        .run(move |cx: &mut App| {
            if let Some(directory) = env::var_os("CSS_GPUI_HOST_FONTS") {
                let fonts = fs::read_dir(directory)
                    .expect("read host font directory")
                    .map(|entry| {
                        let path = entry.expect("read font entry").path();
                        Cow::Owned(fs::read(path).expect("read font bytes"))
                    })
                    .collect();
                cx.text_system()
                    .add_fonts(fonts)
                    .expect("register fonts in GPUI");
            }
            let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: None,
                    is_resizable: false,
                    ..Default::default()
                },
                |window, cx| {
                    if let Some(title) = option_env!("CSS_GPUI_WINDOW_TITLE") {
                        window.set_window_title(title);
                    }
                    cx.new(|_| Scene)
                },
            )
            .expect("open sample window");
            cx.activate(true);
        });
}
