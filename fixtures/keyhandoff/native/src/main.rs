use std::borrow::Cow;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gpui::prelude::*;
use gpui::{
    App, Application, AssetSource, Bounds, ClipboardItem, Context, Global, ImageSource, Render,
    Resource, SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions, px, size,
};

mod actions;
#[allow(dead_code)] // Only the alternate icon asset is used from this compilation.
mod copied;
mod ready;

struct Assets<R, C> {
    ready: R,
    copied: C,
    command_copied: Arc<AtomicBool>,
}

impl<R: AssetSource, C: AssetSource> AssetSource for Assets<R, C> {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path == actions::COPY_ICON && self.command_copied.load(Ordering::Relaxed) {
            self.copied.load(path)
        } else {
            self.ready.load(path)
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        self.ready.list(path)
    }
}

struct CopyState(Arc<AtomicBool>);
impl Global for CopyState {}

fn on_action(id: &str, window: &mut Window, cx: &mut App) {
    match id {
        actions::COPY => {
            cx.write_to_clipboard(ClipboardItem::new_string(actions::COMMAND.to_owned()));
            if !cx.global::<CopyState>().0.swap(true, Ordering::Relaxed) {
                let icon = ImageSource::Resource(Resource::Embedded(actions::COPY_ICON.into()));
                icon.remove_asset(cx);
                window.refresh();
            }
        }
        actions::DONE => cx.quit(),
        _ => {}
    }
}

struct Sheet;

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        ready::render_scene(on_action)
    }
}

fn main() {
    let command_copied = Arc::new(AtomicBool::new(false));
    Application::new()
        .with_assets(Assets {
            ready: ready::scene_assets(),
            copied: copied::scene_assets(),
            command_copied: command_copied.clone(),
        })
        .run(move |cx: &mut App| {
            cx.text_system()
                .add_fonts(vec![
                    Cow::Borrowed(include_bytes!("geist-400.ttf").as_slice()),
                    Cow::Borrowed(include_bytes!("geist-500.ttf").as_slice()),
                    Cow::Borrowed(include_bytes!("geist-600.ttf").as_slice()),
                    Cow::Borrowed(include_bytes!("geist-mono-400.ttf").as_slice()),
                    Cow::Borrowed(include_bytes!("geist-mono-500.ttf").as_slice()),
                ])
                .expect("register Geist fonts");
            cx.set_global(CopyState(command_copied));
            let bounds = Bounds::centered(None, size(px(400.0), px(552.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Code Sheet".into()),
                        ..Default::default()
                    }),
                    is_resizable: false,
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Sheet),
            )
            .expect("open Code Sheet");
            cx.activate(true);
        });
}
