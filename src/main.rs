#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod bridge;
mod model;
mod ui;

use app::XstApp;
use gpui::*;
use gpui_platform::application;

fn main() {
    application()
        .with_assets(ui::assets::Assets)
        .run(|cx| {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1280.), px(840.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1120.), px(720.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("G920 Studio — XST G920PRO".into()),
                    ..Default::default()
                }),
                app_id: Some("g920-studio".into()),
                ..Default::default()
            };

            cx.open_window(options, |window, cx| cx.new(|cx| XstApp::new(window, cx)))
                .detach_and_log_err(cx);
            cx.activate(true);
        });
}
