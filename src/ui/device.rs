//! Device and backup page: JM03 link details, EEPROM hex snapshot, activity log.

use gpui::prelude::{FluentBuilder as _, *};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, Styled, div, px,
};

use crate::app::{LogLevel, POLL_INTERVAL_OPTIONS, XstApp};
use crate::model::{ConfigView, DeviceView};
use crate::ui::theme::*;
use crate::ui::widgets::*;
use crate::ui::{PageScroll as _, empty_device};

pub fn render(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    if !app.device.online || app.config.is_none() {
        let mut body = div()
            .id("device-offline-scroll")
            .flex_1()
            .min_h_0()
            .mt_2()
            .pr_1()
            .page_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .pb_3()
            .child(empty_device(app, cx))
            .child(poll_interval_card(app, cx));
        if !app.logs.is_empty() {
            body = body.child(activity_card(app));
        }
        return body.into_any_element();
    }
    let device = app.device.clone();
    let config = app.config.clone().unwrap();

    let mut body = div()
        .id("device-scroll")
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
        .child(device_hero(&device, &config))
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(protocol_card())
                .child(backup_card(app, cx)),
        )
        .child(poll_interval_card(app, cx))
        .child(eeprom_card(&config))
        .child(activity_card(app));

    body.into_any_element()
}

fn device_hero(device: &DeviceView, config: &ConfigView) -> AnyElement {
    let mut left = div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .size(px(52.))
                .bg(gradient(135.0, 0x1A4657, 0x16233D))
                .border_l_2()
                .border_color(c(GREEN))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("mouse", 28., c(GREEN))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(dot(c(GREEN), 7.))
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(GREEN))
                                .child("设备在线"),
                        )
                        .child(dot(c(DIM), 3.))
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(c(DIM))
                                .child(format!("当前 profile {}", device.profile)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT))
                        .child("XST G920PRO"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(MUTED))
                        .child("XINSHUNTIAN · PMW3395 · JM03 控制器"),
                ),
        );
    left = left.child(
        div()
            .ml_3()
            .pl_3()
            .border_l_1()
            .border_color(c(LINE))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(9.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(DIM))
                    .child("接收器 / 接收器厂商"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(TEXT_SOFT))
                    .child(format!("{} · {}", device.product, device.manufacturer)),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(c(MUTED))
                    .child(format!(
                        "{} · USB VID 25A7 · PID {}",
                        device.transport_label(),
                        device.pid_label()
                    )),
            ),
    );

    div()
        .relative()
        .flex_none()
        .border_t_2()
        .border_color(c(GREEN))
        .bg(gradient(125.0, 0x0E2A36, 0x0C1322))
        .px(px(24.))
        .py(px(18.))
        .flex()
        .items_center()
        .justify_between()
        .child(left)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(capsule("VID 25A7", c(CYAN), c(ACCENT_BG), c(ACCENT_BORDER)))
                .child(capsule(
                    format!("PID {}", device.pid_label()),
                    c(CYAN),
                    c(ACCENT_BG),
                    c(ACCENT_BORDER),
                ))
                .child(capsule(
                    format!("电量 {}%", device.battery_percent),
                    if device.battery_percent <= 20 { c(RED) } else { c(GREEN) },
                    c(0x0F1A22),
                    c(0x233646),
                )),
        )
        .into_any_element()
}

fn protocol_card() -> AnyElement {
    let row = |label: &'static str, value: &'static str| -> AnyElement {
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap_3()
            .py(px(9.))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(c(MUTED))
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .font_family("Consolas")
                    .text_color(c(TEXT_SOFT))
                    .child(value),
            )
            .into_any_element()
    };
    card()
        .flex_1()
        .min_w_0()
        .p_4()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT))
                .child("JM03 HID 链路"),
        )
        .child(
            div()
                .mt_1()
                .mb_2()
                .text_size(px(10.5))
                .text_color(c(MUTED))
                .child("已实测的 JM03 HID 端点，无需内核驱动。"),
        )
        .child(row("命令通道", "0xFF02:0x0002 · Feature 0x08 · 17 B"))
        .child(hline())
        .child(row("应答通道", "0xFF01:0x0000 · Input 0x09 · 17 B"))
        .child(hline())
        .child(row("校验", "0x55 − Σ(bytes[0..15]) mod 256"))
        .child(hline())
        .child(row("读取命令", "0x03 在线 / 0x04 电量 / 0x08 EEPROM / 0x0E profile"))
        .child(hline())
        .child(row("写入命令", "0x07 EEPROM（≤10 B/包，写入后回读验证）"))
        .child(hline())
        .child(row("固件", "不读取、不修改、不刷写"))
        .into_any_element()
}

fn backup_card(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    let last = app.last_backup.clone();
    let mut card_el = card().w(px(344.)).flex_none().p_4().flex().flex_col();
    card_el = card_el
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
                        .child("EEPROM 备份"),
                )
                .child(capsule(
                    "190 B",
                    c(GREEN),
                    c(GREEN_BG),
                    c(GREEN_BORDER),
                )),
        )
        .child(
            div()
                .mt_1()
                .text_size(px(10.5))
                .text_color(c(MUTED))
                .line_height(px(17.))
                .child("保存 190 字节原始数据与 SHA-256；应用修改前自动备份。"),
        )
        .child(
            div()
                .mt_4()
                .bg(c(CARD_ALT))
                .border_l_2()
                .border_color(c(LINE))
                .p_3()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(DIM))
                        .child("最近一次备份"),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(if last.is_some() { c(TEXT_SOFT) } else { c(MUTED) })
                        .child(match &last {
                            Some(b) => b.path.clone(),
                            None => "尚未备份".into(),
                        }),
                )
                .when_some(last.as_ref().map(|b| b.sha256.clone()), |this, sha| {
                    this.child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(9.))
                            .text_color(c(DIM))
                            .child(format!("SHA-256 {sha}")),
                    )
                }),
        )
        .child(
            div()
                .mt_4()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("device-backup")
                        .primary()
                        .icon("download")
                        .label("保存 EEPROM 备份")
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.backup_eeprom(cx);
                        })),
                ),
        )
        .child(
            div()
                .mt_3()
                .flex()
                .items_start()
                .gap_2()
                .child(icon("info", 13., c(DIM)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(9.8))
                        .text_color(c(DIM))
                        .line_height(px(15.))
                        .child("备份目录 · %LOCALAPPDATA%\\G920Studio\\backups"),
                ),
        );
    card_el.into_any_element()
}

fn eeprom_card(config: &ConfigView) -> AnyElement {
    let bytes = &config.raw;
    let mut lines = div().flex().flex_col().gap_0p5().mt_4();
    for off in (0..bytes.len()).step_by(16) {
        let end = (off + 16).min(bytes.len());
        let chunk = &bytes[off..end];
        let hex = chunk
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ");
        let ascii = chunk
            .iter()
            .map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' })
            .collect::<String>();
        lines = lines.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(34.))
                        .font_family("Consolas")
                        .text_size(px(9.5))
                        .text_color(c(CYAN).opacity(0.75))
                        .child(format!("{off:04X}")),
                )
                .child(
                    div()
                        .w(px(486.))
                        .font_family("Consolas")
                        .text_size(px(10.))
                        .text_color(c(TEXT_SOFT))
                        .child(hex),
                )
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(9.5))
                        .text_color(c(DIM))
                        .child(ascii),
                ),
        );
    }
    card()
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
                                .child("EEPROM 原始快照"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child("0x0000–0x00BD · 190 字节 · 只读命令 0x08"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .font_family("Consolas")
                        .text_color(c(DIM))
                        .child(format!("0x{:04X} bytes", bytes.len())),
                ),
        )
        .child(lines)
        .into_any_element()
}

/// Local host preference: how often G920 Studio polls the mouse for battery /
/// link / profile status. Deliberately independent from the mouse's report
/// rate and never written to EEPROM, so it stays editable in read-only mode
/// and even while the mouse is offline.
fn poll_interval_card(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    let current = app.poll_interval_secs.clamp(1, 60);
    let offline_retry = current.min(4);
    let mut choices = div().flex().items_center().gap_2().mt_4().flex_wrap();
    for secs in POLL_INTERVAL_OPTIONS {
        let selected = secs == current;
        choices = choices.child(
            div()
                .id(("poll-interval", secs as usize))
                .flex()
                .items_end()
                .gap_1()
                .px(px(10.))
                .py(px(6.))
                .border_1()
                .border_color(if selected { c(CYAN) } else { c(LINE) })
                .bg(if selected { c(0x122A38) } else { c(CARD_ALT) })
                .cursor_pointer()
                .hover(|s| s.bg(c(CARD_HOVER)).border_color(c(BORDER)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.set_poll_interval(secs, cx);
                }))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if selected { c(CYAN) } else { c(TEXT) })
                        .child(format!("{secs}")),
                )
                .child(
                    div()
                        .pb(px(2.))
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected { c(CYAN) } else { c(MUTED) })
                        .child("秒"),
                ),
        );
    }

    card()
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
                                .child("上位机轮询间隔"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child("自动刷新设备状态的频率；本机设置，不写 EEPROM，不影响回报率。"),
                        ),
                )
                .child(capsule(
                    format!("当前 {current} 秒"),
                    c(SKY),
                    c(BLUE_BG),
                    c(BLUE_BORDER),
                )),
        )
        .child(choices)
        .child(
            div()
                .mt_3()
                .flex()
                .items_start()
                .gap_2()
                .child(icon("info", 13., c(DIM)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.))
                        .text_color(c(DIM))
                        .line_height(px(16.))
                        .child(format!(
                            "在线每 {current} 秒刷新，离线每 {offline_retry} 秒重连；有未应用草稿时暂停配置同步。保存在 settings.json。"
                        )),
                ),
        )
        .into_any_element()
}

fn activity_card(app: &XstApp) -> AnyElement {
    let mut list = div().flex().flex_col().mt_3();
    let logs: Vec<_> = app.logs.iter().rev().take(10).cloned().collect();
    for (i, log) in logs.iter().enumerate() {
        if i > 0 {
            list = list.child(hline());
        }
        let (dot_color, text_color) = match log.level {
            LogLevel::Success => (c(GREEN), c(TEXT_SOFT)),
            LogLevel::Error => (c(RED), c(0xFFB6BE)),
            LogLevel::Info => (c(CYAN), c(MUTED)),
        };
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .py_2()
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(9.5))
                        .text_color(c(DIM))
                        .w(px(52.))
                        .child(log.time.clone()),
                )
                .child(dot(dot_color.opacity(0.9), 5.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.5))
                        .text_color(text_color)
                        .child(log.message.clone()),
                ),
        );
    }
    card()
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
                        .child("运行记录"),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(c(DIM))
                        .child("本次运行 · 内存日志"),
                ),
        )
        .child(list)
        .into_any_element()
}
