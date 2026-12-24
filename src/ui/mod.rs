//! Root layout: sidebar, shared page header, scrollable page body and toast.

pub mod assets;
pub mod buttons;
pub mod device;
pub mod lighting;
pub mod overview;
pub mod performance;
pub mod theme;
pub mod widgets;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, ParentElement, Render,
    Stateful, Styled, Window, div, px,
};

use crate::app::{ToastKind, XstApp};
use crate::model::{ConfigView, DeviceView, Page};
use theme::*;
use widgets::*;

/// Reserve a slim scrollbar for page bodies.
pub trait PageScroll: Sized {
    fn page_scroll(self) -> Self;
}

impl PageScroll for Stateful<Div> {
    fn page_scroll(self) -> Self {
        self.overflow_y_scroll().scrollbar_width(px(8.))
    }
}

impl Render for XstApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .size_full()
            .flex()
            .bg(gradient(150.0, BG, 0x080D15))
            .text_color(c(TEXT));

        root = root.child(render_sidebar(self, cx)).child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .px(px(24.))
                .pt(px(14.))
                .pb(px(12.))
                .child(render_header(self, cx))
                .child(render_page(self, cx)),
        );

        if let Some(toast) = self.toast.clone() {
            root = root.child(render_toast(toast, cx));
        }
        root
    }
}

fn render_sidebar(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    let mut col = div()
        .w(px(236.))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .bg(c(SIDEBAR))
        .border_r_1()
        .border_color(c(LINE))
        .px_3()
        .pt_4()
        .pb_3();

    // Brand block
    col = col.child(
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_1()
            .pb_4()
            .child(
                div()
                    .size(px(34.))
                    .bg(gradient(135.0, 0x5BDBFF, 0x6E70FF))
                    .flex()
                    .items_center()
                    .justify_center()
                    .shadow_lg()
                    .child(icon("mouse", 19., c(0x06141B))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT))
                            .child("G920 STUDIO"),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(DIM))
                            .child("PMW3395 · JM03 CONTROL"),
                    ),
            ),
    );

    col = col.child(section_caption("工作台", c(DIM)));

    for (idx, page) in Page::ALL.into_iter().enumerate() {
        let active = app.page == page;
        let accent = page_accent(page);
        let mut item = div()
            .id(("nav", idx))
            .relative()
            .flex()
            .items_center()
            .gap_2()
            .h(px(34.))
            .px_2p5()
            .mb_1()
            .cursor_pointer()
            .bg(if active {
                c(SIDEBAR_ACTIVE)
            } else {
                Hsla::transparent_black()
            })
            .text_color(if active { c(TEXT) } else { c(MUTED) })
            .hover(|s| s.bg(c(SIDEBAR_ACTIVE)).text_color(c(TEXT)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.set_page(page, cx);
            }))
            .child(icon(
                page.icon(),
                15.,
                if active { accent } else { c(DIM) },
            ))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .child(page.label()),
            );
        if active {
            item = item.child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(6.))
                    .bottom(px(6.))
                    .w(px(3.))
                    .bg(accent),
            );
        }
        col = col.child(item);
    }

    col = col.child(div().flex_1());

    if app.demo {
        col = col.child(
            div()
                .mb_2()
                .flex()
                .justify_center()
                .child(capsule(
                    "DEMO · 离线快照",
                    c(AMBER),
                    c(AMBER_BG),
                    c(AMBER_BORDER),
                )),
        );
    }

    col = col.child(device_card(app, cx));

    col = col.child(
        div()
            .mt_3()
            .px_1()
            .text_size(px(9.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(DIM))
            .child("RUST + GPUI  ·  v0.6.1"),
    );

    col.into_any_element()
}

/// Each workspace gets its own accent so navigation and headers carry more
/// colour while sharing the same palette tokens.
fn page_accent(page: Page) -> Hsla {
    match page {
        Page::Overview => c(CYAN),
        Page::Performance => c(VIOLET),
        Page::Buttons => c(PINK),
        Page::Lighting => c(AMBER),
        Page::Device => c(GREEN),
    }
}

fn device_card(app: &XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    let d = &app.device;
    let online = d.online;
    let mut card = div()
        .bg(c(CARD))
        .border_t_2()
        .border_color(if online { c(GREEN) } else { c(AMBER) })
        .p_2p5();

    let mut status_row = div()
        .flex()
        .items_center()
        .justify_between()
        .mb_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(dot(if online { c(GREEN) } else { c(AMBER) }, 7.))
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if online { c(GREEN) } else { c(AMBER) })
                        .child(if online { "已连接" } else { "未连接" }),
                ),
        );
    if online {
        status_row = status_row.child(capsule(
            if d.wired { "USB" } else { "2.4G" },
            c(CYAN),
            c(ACCENT_BG),
            c(ACCENT_BORDER),
        ));
    }
    card = card.child(status_row);

    if online {
        card = card
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT))
                    .child("XST G920PRO"),
            )
            .child(
                div()
                    .mt_0p5()
                    .mb_2()
                    .text_size(px(10.5))
                    .text_color(c(MUTED))
                    .child("PMW3395 · JM03 · 自适应 HID"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(icon("battery-charging", 14., c(DIM)))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(c(TEXT_SOFT))
                                    .child("电量"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if d.battery_percent <= 20 {
                                c(RED)
                            } else {
                                c(TEXT)
                            })
                            .child(format!("{}%", d.battery_percent)),
                    ),
            )
            .child(bar_w(
                d.battery_percent as f32 / 100.0,
                200.,
                if d.battery_percent <= 20 { c(RED) } else { c(CYAN) },
            ))
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(c(DIM))
                            .child(if d.charging {
                                "正在充电".to_string()
                            } else if d.wired {
                                "未充电 · 有线 USB".to_string()
                            } else {
                                "未充电 · 2.4G 模式".to_string()
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(c(DIM))
                            .child(format!("PID {:04X}", d.pid)),
                    ),
            );
    } else {
        card = card
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_SOFT))
                    .child("等待 XST G920PRO"),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(px(10.5))
                    .text_color(c(DIM))
                    .line_height(px(16.))
                    .child("接入设备并退出原版 OemDrv 后刷新。"),
            );
    }
    card.into_any_element()
}

fn section_caption(label: &'static str, color: gpui::Hsla) -> Div {
    div()
        .px_2()
        .pb_2()
        .pt_1()
        .text_size(px(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(label)
}

fn render_header(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    let page = app.page;
    let applying = app.applying;
    let loading = app.loading || applying;

    let theme_mode = theme::mode();
    let theme_toggle = Button::new("header-theme")
        .ghost()
        .small()
        .icon(if theme_mode == theme::ThemeMode::Dark { "sun" } else { "moon" })
        .label(if theme_mode == theme::ThemeMode::Dark { "浅色" } else { "深色" })
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.toggle_theme(cx)));

    let refresh = Button::new("header-refresh")
        .secondary()
        .small()
        .icon("refresh-cw")
        .label(if applying {
            "写入中…"
        } else if loading {
            "读取中…"
        } else {
            "刷新"
        })
        .disabled(loading)
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.refresh(cx)));

    div()
        .flex()
        .items_center()
        .justify_between()
        .pb_3()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT))
                        .child(page.label()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(theme_toggle)
                .child(refresh),
        )
        .into_any_element()
}

fn render_page(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    match app.page {
        Page::Overview => overview::render(app, cx),
        Page::Performance => performance::render(app, cx),
        Page::Buttons => buttons::render(app, cx),
        Page::Lighting => lighting::render(app, cx),
        Page::Device => device::render(app, cx),
    }
}

fn render_toast(toast: crate::app::Toast, cx: &mut Context<XstApp>) -> AnyElement {
    let (color, bg, border, icon_name) = match toast.kind {
        ToastKind::Success => (c(GREEN), c(GREEN_BG), c(GREEN_BORDER), "circle-check"),
        ToastKind::Error => (c(RED), c(RED_BG), c(RED_BORDER), "circle-alert"),
        ToastKind::Warning => (c(AMBER), c(AMBER_BG), c(AMBER_BORDER), "triangle-alert"),
        ToastKind::Info => (c(CYAN), c(ACCENT_BG), c(ACCENT_BORDER), "info"),
    };
    div()
        .id("app-toast")
        .absolute()
        .bottom(px(16.))
        .right(px(20.))
        .w(px(360.))
        .border_l_3()
        .border_color(border)
        .bg(c(CARD))
        .shadow_lg()
        .p_2p5()
        .flex()
        .items_start()
        .gap_2()
        .occlude()
        .cursor_pointer()
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.dismiss_toast(cx)))
        .child(
            div()
                .size(px(26.))
                .flex_none()
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icon_name, 16., color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT))
                        .child(toast.title),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(c(MUTED))
                        .child(toast.message),
                ),
        )
        .child(icon("x", 14., c(DIM)))
        .into_any_element()
}

/// Shared helper: a two-column data cell used on overview/device pages.
pub fn kv(label: &'static str, value: impl Into<String>, accent: gpui::Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(10.))
                .text_color(c(DIM))
                .child(label),
        )
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(accent)
                .child(value.into()),
        )
}

/// Shared helper: page-level empty/disconnected state.
pub fn empty_device(app: &mut XstApp, cx: &mut Context<XstApp>) -> Div {
    let error = app.error.clone();
    let mut el = div()
        .border_t_1()
        .border_color(c(LINE))
        .bg(c(CARD))
        .p_5()
        .flex()
        .flex_col()
        .items_center()
        .gap_2();
    el = el
        .child(
            div()
                .size(px(46.))
                .bg(c(ACCENT_BG))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("mouse", 23., c(CYAN))),
        )
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .child("未检测到 XST G920PRO"),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(MUTED))
                .child("请连接设备并退出占用它的原版 OemDrv，然后重试。"),
        )
        .child(
            Button::new("empty-refresh")
                .primary()
                .icon("refresh-cw")
                .label("重新检测")
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.refresh(cx))),
        );
    if let Some(error) = error {
        el = el.child(
            div()
                .border_l_2()
                .border_color(c(RED_BORDER))
                .bg(c(RED_BG))
                .px_3()
                .py_2()
                .max_w(px(620.))
                .text_size(px(10.))
                .text_color(c(0xFFB6BE))
                .child(error),
        );
    }
    el
}

/// A small reusable inline action for stat cards (e.g. "查看性能").
pub fn text_link(id: &'static str, label: &'static str, on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static) -> AnyElement {
    div()
        .id(id)
        .cursor_pointer()
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(CYAN))
        .hover(|s| s.text_color(c(CYAN_SOFT)))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}
