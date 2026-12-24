//! Overview: device identity, battery, current DPI stage and a live summary.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, px,
};

use crate::app::XstApp;
use crate::model::{ConfigView, DeviceView, Page, color_hsla};
use crate::ui::theme::*;
use crate::ui::widgets::*;
use crate::ui::{PageScroll as _, empty_device, text_link};

pub fn render(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    if !app.device.online || app.config.is_none() {
        return div()
            .flex_1()
            .min_h_0()
            .pt_2()
            .child(empty_device(app, cx))
            .into_any_element();
    }
    let config = app.config.clone().unwrap();
    let device = app.device.clone();

    let mut body = div()
        .id("overview-scroll")
        .flex_1()
        .min_h_0()
        .mt_2()
        .pr_1()
        .page_scroll()
        .flex()
        .flex_col()
        .gap_3()
        .pb_3();

    body = body
        .child(hero(&device, &config, cx))
        .child(stats_row(&device, &config))
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(dpi_card(&config, cx))
                .child(feel_card(&config)),
        )
        .child(bottom_strip(app, cx));

    body.into_any_element()
}

fn hero(app: &DeviceView, config: &ConfigView, cx: &mut Context<XstApp>) -> AnyElement {
    let transport = if app.wired { "有线 USB" } else { "2.4G 无线" };
    div()
        .relative()
        .overflow_hidden()
        .border_t_2()
        .border_color(c(CYAN))
        .bg(gradient(125.0, 0x0D2B39, 0x0A101E))
        .h(px(166.))
        .flex_none()
        .px(px(24.))
        .py(px(18.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .max_w(px(600.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(CYAN))
                                .child("厂商  /  XINSHUNTIAN  /  新顺天"),
                        )
                        .child(capsule(
                            format!("{transport} · PID {:04X}", app.pid),
                            c(CYAN_SOFT),
                            c(0x0E2A36),
                            c(0x1D4B5C),
                        )),
                )
                .child(
                    div()
                        .text_size(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT))
                        .child("XST G920PRO"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(MUTED))
                        .child("PMW3395 传感器 · JM03 控制器 · 2.4G / 有线双模"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(feature_tag(
                            &format!("{} 档 DPI", config.dpi_count),
                            c(CYAN),
                            "sliders-horizontal",
                        ))
                        .child(feature_tag(
                            &format!("{} Hz 回报率", config.polling_rate_hz),
                            c(VIOLET),
                            "refresh-cw",
                        ))
                        .child(feature_tag(
                            &format!("{} s 休眠", config.sleep_seconds),
                            c(GREEN),
                            "zap",
                        )),
                ),
        )
        .child(
            div()
                .absolute()
                .right(px(18.))
                .top(px(2.))
                .flex()
                .items_center()
                .gap_0()
                .child(
                    div()
                        .text_size(px(86.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(CYAN).opacity(0.11))
                        .child("3395"),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap_1()
                        .pr_1()
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(CYAN).opacity(0.75))
                                .child("PMW"),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(CYAN).opacity(0.55))
                                .child("SENSOR"),
                        )
                        .child(dot(c(CYAN).opacity(0.65), 4.)),
                ),
        )
        .into_any_element()
}

fn feature_tag(label: impl Into<SharedString>, color: gpui::Hsla, icon_name: &'static str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(icon(icon_name, 12., color))
        .child(
            div()
                .text_size(px(10.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(TEXT_SOFT))
                .child(label.into()),
        )
        .into_any_element()
}

fn stats_row(device: &DeviceView, config: &ConfigView) -> AnyElement {
    let polling_hint = if device.wired {
        "有线 USB · 实时生效"
    } else {
        "2.4G 无线 · 实时生效"
    };
    div()
        .flex()
        .items_stretch()
        .gap_3()
        .child(stat_card(
            "battery-charging",
            c(GREEN),
            "电量",
            format!("{}", device.battery_percent),
            "%",
            if device.charging {
                "正在充电"
            } else if device.battery_percent <= 20 {
                "电量偏低"
            } else {
                "未充电 · 状态良好"
            },
        ))
        .child(stat_card(
            "sliders-horizontal",
            c(CYAN),
            "当前 DPI",
            format!("{}", config.dpi_at_active()),
            "DPI",
            &format!("第 {} 档 / 共 {} 档", config.active_dpi + 1, config.dpi_count),
        ))
        .child(stat_card(
            "refresh-cw",
            c(VIOLET),
            "回报率",
            format!("{}", config.polling_rate_hz),
            "Hz",
            polling_hint,
        ))
        .child(stat_card(
            "zap",
            c(ORANGE),
            "按键响应",
            format!("{}", config.debounce_ms),
            "ms",
            "Debounce · 防双击",
        ))
        .into_any_element()
}

fn stat_card(
    icon_name: &'static str,
    accent: gpui::Hsla,
    label: &'static str,
    value: String,
    unit: &'static str,
    hint: &str,
) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .bg(c(CARD))
        .border_t_1()
        .border_color(c(LINE))
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .size(px(24.))
                                .bg(accent.opacity(0.11))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(icon_name, 13., accent)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(MUTED))
                                .child(label),
                        ),
                )
                .child(dot(accent.opacity(0.8), 5.)),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap_1()
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT))
                        .child(value),
                )
                .child(
                    div()
                        .pb_1()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(accent)
                        .child(unit),
                ),
        )
        .child(
            div()
                .text_size(px(10.))
                .text_color(c(DIM))
                .child(hint.to_string()),
        )
        .into_any_element()
}

fn dpi_card(config: &ConfigView, cx: &mut Context<XstApp>) -> AnyElement {
    let count = config.dpi_count.min(8) as usize;
    let mut stages = div().flex().items_stretch().gap_2().mt_4().w_full();
    for i in 0..count {
        let stage = &config.dpi_stages[i];
        let active = i == config.active_dpi as usize;
        let stage_color = color_hsla(stage.color);
        let mut col = div()
            .id(("overview-dpi", i))
            .flex_1()
            .min_w_0()
            .border_1()
            .border_color(if active { c(CYAN) } else { c(LINE) })
            .bg(if active { c(0x122433) } else { c(CARD_ALT) })
            .pt_3()
            .pb_3()
            .px_2()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .hover(|s| s.bg(c(CARD_HOVER)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.set_page(Page::Performance, cx);
            }))
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(stage_color)
                    .mb_1(),
            )
            .child(
                div()
                    .text_size(px(9.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if active { c(CYAN) } else { c(DIM) })
                    .child(format!("DPI {}", i + 1)),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if active { c(TEXT) } else { c(TEXT_SOFT) })
                    .child(format!("{}", stage.x)),
            );
        if active {
            col = col.child(capsule(
                "当前",
                c(CYAN),
                c(0x0E2B38),
                c(0x1D5062),
            ));
        }
        stages = stages.child(col);
    }

    card()
        .flex_1()
        .min_w_0()
        .p_4()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                .child("DPI 档位"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child(format!(
                                    "已启用 {} 档，当前第 {} 档 · 范围 50–26000 DPI",
                                    count,
                                    config.active_dpi + 1
                                )),
                        ),
                )
                .child(
                    text_link(
                        "overview-open-perf",
                        "调校性能 →",
                        cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.set_page(Page::Performance, cx);
                        }),
                    ),
                ),
        )
        .child(stages)
        .into_any_element()
}

fn feel_card(config: &ConfigView) -> AnyElement {
    let rows: [(&'static str, String, gpui::Hsla); 7] = [
        ("传感器", "PMW3395".into(), c(CYAN)),
        ("LOD 高度", config.lod_label().into(), c(TEXT_SOFT)),
        ("Motion Sync", on_off(config.motion_sync), bool_color(config.motion_sync)),
        ("直线修正", on_off(config.angle_snap), bool_color(config.angle_snap)),
        ("Ripple Control", on_off(config.ripple_control), bool_color(config.ripple_control)),
        ("休眠时间", format!("{} 秒", config.sleep_seconds), c(TEXT_SOFT)),
        ("移动时熄灯", on_off(config.led_off_on_moving), bool_color(config.led_off_on_moving)),
    ];
    let mut list = div().flex().flex_col().mt_4();
    for (idx, (label, value, color)) in rows.into_iter().enumerate() {
        if idx > 0 {
            list = list.child(hline());
        }
        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .py(px(9.))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(MUTED))
                        .child(label),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(dot(color.opacity(0.9), 5.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color)
                                .child(value),
                        ),
                ),
        );
    }

    card()
        .w(px(348.))
        .flex_none()
        .p_4()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT))
                        .child("传感器与手感"),
                )
                .child(capsule(
                    "PMW3395",
                    c(CYAN),
                    c(ACCENT_BG),
                    c(ACCENT_BORDER),
                )),
        )
        .child(list)
        .into_any_element()
}

fn on_off(v: bool) -> String {
    if v { "开启" } else { "关闭" }.into()
}

fn bool_color(v: bool) -> gpui::Hsla {
    if v { c(GREEN) } else { c(DIM) }
}

fn bottom_strip(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    let backup_label = match &app.last_backup {
        Some(b) => format!("已备份 {} · {}", b.bytes, b.created),
        None => "尚未备份 · 应用修改前会自动备份".into(),
    };
    card()
        .p_4()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w_0()
                .pr_3()
                .child(
                    div()
                        .size(px(34.))
                        .flex_none()
                        .bg(c(GREEN_BG))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("link", 16., c(GREEN))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                 .child("JM03 HID 已连接"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                 .child(backup_label),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("overview-backup")
                        .secondary()
                        .small()
                        .icon("download")
                        .label("备份 EEPROM")
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.backup_eeprom(cx);
                        })),
                )
                .child(
                    Button::new("overview-device")
                        .ghost()
                        .small()
                        .icon("hard-drive")
                        .label("连接详情")
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.set_page(Page::Device, cx);
                        })),
                ),
        )
        .into_any_element()
}
