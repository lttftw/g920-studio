//! Performance tuning page: polling rate, 8 DPI stages, LOD, debounce and
//! related switches. Editing is gated by the read-only protection toggle.

use gpui::prelude::{FluentBuilder as _, *};
use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, Window, div, px,
};

use crate::app::{DPI_STEP, LOD_OPTIONS, MAX_EDIT_DPI, MIN_DPI, POLLING_RATES, XstApp};
use crate::model::{ConfigView, DPI_SLOTS, color_hsla};
use crate::ui::theme::*;
use crate::ui::widgets::*;
use crate::ui::{PageScroll as _, empty_device};

pub fn render(app: &mut XstApp, cx: &mut Context<XstApp>) -> AnyElement {
    if !app.device.online || app.config.is_none() {
        return div()
            .flex_1()
            .min_h_0()
            .pt_2()
            .child(empty_device(app, cx))
            .into_any_element();
    }

    let baseline = app.config.clone().unwrap();
    let draft = app.draft.clone().unwrap_or_else(|| baseline.clone());
    let can_edit = app.can_edit();
    let applying = app.applying;
    let changes = app.changes();

    let mut scroll = div()
        .id("performance-scroll")
        .flex_1()
        .min_h_0()
        .pr_1()
        .page_scroll()
        .flex()
        .flex_col()
        .gap_3()
        .pb_3();

    if applying {
        scroll = scroll.child(status_banner(
            "loader-circle",
            c(CYAN),
            c(ACCENT_BG),
            c(ACCENT_BORDER),
            "正在写入并回读验证 — 请保持鼠标连接。",
        ));
    }

    scroll = scroll
        .child(polling_card(&draft, can_edit, cx))
        .child(dpi_card(&draft, can_edit, cx))
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(lod_debounce_card(&draft, can_edit, cx))
                .child(switches_card(&draft, can_edit, cx)),
        );

    div()
        .flex_1()
        .min_h_0()
        .mt_2()
        .flex()
        .flex_col()
        .gap_3()
        .child(scroll)
        .child(action_bar(app, changes, can_edit, applying, cx))
        .into_any_element()
}

pub(crate) fn status_banner(
    icon_name: &'static str,
    accent: gpui::Hsla,
    bg: gpui::Hsla,
    border: gpui::Hsla,
    text: &'static str,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .border_l_3()
        .border_color(border)
        .bg(bg)
        .px_3()
        .py_2()
        .child(icon(icon_name, 15., accent))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.))
                .text_color(accent)
                .child(text),
        )
        .into_any_element()
}

fn polling_card(draft: &ConfigView, can_edit: bool, cx: &mut Context<XstApp>) -> AnyElement {
    let mut row = div().flex().items_stretch().gap_2().mt_4().w_full();
    for hz in POLLING_RATES {
        let selected = draft.polling_rate_hz == hz;
        let hint = match hz {
            125 => "省电",
            250 => "均衡",
            500 => "跟手",
            1000 => "竞技",
            _ => "",
        };
        row = row.child(choice_tile(
            SharedString::from(format!("polling-{hz}")),
            format!("{hz}"),
            "Hz",
            hint,
            selected,
            can_edit,
            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.set_polling(hz, cx);
            }),
        ));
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
                        .flex_1()
                        .min_w_0()
                        .pr_3()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                .child("回报率"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child("越高越跟手，功耗也越高。"),
                        ),
                )
                .child(capsule(
                    format!("当前 {} Hz", draft.polling_rate_hz),
                    c(VIOLET),
                    c(VIOLET_BG),
                    c(VIOLET_BORDER),
                )),
        )
        .child(row)
        .into_any_element()
}

fn choice_tile(
    id: SharedString,
    value: String,
    unit: &'static str,
    hint: &'static str,
    selected: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let mut el = div()
        .id(id)
        .flex_1()
        .min_w_0()
        .border_1()
        .border_color(if selected { c(VIOLET) } else { c(LINE) })
        .bg(if selected { c(VIOLET_BG) } else { c(CARD_ALT) })
        .py_2p5()
        .px_3()
        .flex()
        .flex_col()
        .items_center()
        .gap_1();
    if enabled {
        el = el
            .cursor_pointer()
            .hover(|s| s.bg(c(CARD_HOVER)).border_color(c(BORDER)))
            .on_click(on_click);
    } else {
        el = el.opacity(if selected { 0.82 } else { 0.55 });
    }
    el.child(
        div()
            .flex()
            .items_end()
            .gap_1()
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if selected { c(VIOLET) } else { c(TEXT) })
                    .child(value),
            )
            .child(
                div()
                    .pb_1()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if selected { c(VIOLET) } else { c(MUTED) })
                    .child(unit),
            ),
    )
    .child(
        div()
            .text_size(px(10.))
            .text_color(if selected { c(CYAN_SOFT) } else { c(DIM) })
            .child(hint),
    )
    .into_any_element()
}

fn dpi_card(draft: &ConfigView, can_edit: bool, cx: &mut Context<XstApp>) -> AnyElement {
    let count = draft.dpi_count;
    let mut rows = div().flex().flex_col().mt_4();

    for i in 0..DPI_SLOTS {
        let stage = &draft.dpi_stages[i];
        let enabled_slot = i < count as usize;
        let active = i == draft.active_dpi as usize;
        let stage_color = color_hsla(stage.color);
        let can_adjust = can_edit && enabled_slot;

        let mut row = div()
            .id(("dpi-row", i))
            .flex()
            .items_center()
            .gap_3()
            .h(px(48.))
            .px_3()
            .border_1()
            .border_color(if active { c(VIOLET) } else { c(LINE) })
            .bg(if active { c(VIOLET_BG) } else { c(CARD_ALT) })
            .mb_1p5();
        if !enabled_slot {
            row = row.opacity(0.42);
        }

        row = row
            .child(
                div()
                    .w(px(26.))
                    .text_size(px(10.))
                    .font_family("Consolas")
                    .text_color(if active { c(VIOLET) } else { c(DIM) })
                    .child(format!("{:02}", i + 1)),
            )
            .child(
                div()
                    .id(("dpi-color", i))
                    .size(px(22.))
                    .bg(stage_color)
                    .border_2()
                    .border_color(c(0x0B1119))
                    .cursor(if can_adjust {
                        gpui::CursorStyle::PointingHand
                    } else {
                        gpui::CursorStyle::Arrow
                    })
                    .when(can_adjust, |this| {
                        this.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.cycle_dpi_color(i, cx);
                        }))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w(px(118.))
                    .child(
                        div()
                            .w(px(64.))
                            .flex()
                            .justify_end()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if active { c(TEXT) } else { c(TEXT_SOFT) })
                            .child(format!("{}", stage.x)),
                    )
                    .child(
                        div()
                            .text_size(px(9.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(DIM))
                            .child("DPI"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(SharedString::from(format!("dpi-minus-{i}")))
                            .ghost()
                            .tiny()
                            .icon("minus")
                            .disabled(!can_adjust || stage.x <= MIN_DPI)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.adjust_dpi(i, -DPI_STEP, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("dpi-plus-{i}")))
                            .ghost()
                            .tiny()
                            .icon("plus")
                            .disabled(!can_adjust || stage.x >= MAX_EDIT_DPI)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.adjust_dpi(i, DPI_STEP, cx);
                            })),
                    ),
            )
            .child(div().flex_1());

        if active {
            row = row.child(capsule(
                "当前档",
                c(VIOLET),
                c(VIOLET_BG),
                c(VIOLET_BORDER),
            ));
        } else if enabled_slot {
            row = row.child(
                Button::new(SharedString::from(format!("dpi-set-active-{i}")))
                    .ghost()
                    .tiny()
                    .label("设为当前")
                    .disabled(!can_edit)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.set_active_dpi(i, cx);
                    })),
            );
        } else {
            row = row.child(
                div()
                    .text_size(px(9.5))
                    .text_color(c(DIM))
                    .child("未启用"),
            );
        }
        rows = rows.child(row);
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
                                .child("DPI 档位"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child("50–26000 DPI · 步进 50 · X/Y 联动"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(c(DIM))
                                .child("启用档数"),
                        )
                        .child(
                            Button::new("dpi-count-minus")
                                .secondary()
                                .tiny()
                                .icon("minus")
                                .disabled(!can_edit || count <= 1)
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.adjust_dpi_count(-1, cx);
                                })),
                        )
                        .child(
                            div()
                                .w(px(22.))
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT))
                                .child(format!("{count}")),
                        )
                        .child(
                            Button::new("dpi-count-plus")
                                .secondary()
                                .tiny()
                                .icon("plus")
                                .disabled(!can_edit || count >= DPI_SLOTS as u8)
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.adjust_dpi_count(1, cx);
                                })),
                        ),
                ),
        )
        .child(rows)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_2()
                .child(icon("info", 13., c(DIM)))
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(c(DIM))
                        .child("点击色点切换灯色；启用档位后可逐档编辑。"),
                ),
        )
        .into_any_element()
}

fn lod_debounce_card(draft: &ConfigView, can_edit: bool, cx: &mut Context<XstApp>) -> AnyElement {
    let mut lod_row = div().flex().items_stretch().gap_2().mt_3().w_full();
    for lod in LOD_OPTIONS {
        let selected = draft.lod == lod;
        lod_row = lod_row.child(choice_tile(
            SharedString::from(format!("lod-{lod}")),
            format!("{lod}.0"),
            "mm",
            "静默高度",
            selected,
            can_edit,
            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.set_lod(lod, cx);
            }),
        ));
    }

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
                .child("LOD 与按键响应"),
        )
        .child(
            div()
                .mt_1()
                .text_size(px(10.5))
                .text_color(c(MUTED))
                .child("LOD 控制抬鼠追踪高度；Debounce 越低响应越快。"),
        )
        .child(lod_row)
        .child(hline().mt_4())
        .child(
            div()
                .pt_4()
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
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                .child("Debounce 按键消抖"),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(c(DIM))
                                .child("1–16 ms · 默认 8 ms"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("debounce-minus")
                                .secondary()
                                .small()
                                .icon("minus")
                                .disabled(!can_edit || draft.debounce_ms <= 1)
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.adjust_debounce(-1, cx);
                                })),
                        )
                        .child(
                            div()
                                .w(px(58.))
                                .flex()
                                .justify_center()
                                .items_end()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(22.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT))
                                        .child(format!("{}", draft.debounce_ms)),
                                )
                                .child(
                                    div()
                                        .pb_1()
                                        .text_size(px(10.))
                                        .text_color(c(DIM))
                                        .child("ms"),
                                ),
                        )
                        .child(
                            Button::new("debounce-plus")
                                .secondary()
                                .small()
                                .icon("plus")
                                .disabled(!can_edit || draft.debounce_ms >= 16)
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.adjust_debounce(1, cx);
                                })),
                        ),
                ),
        )
        .child(hline().mt_4())
        .child(
            div()
                .pt_4()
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
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                .child("休眠时间"),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(c(DIM))
                                .child("静置后休眠 · 10 秒步进"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("sleep-minus")
                                .secondary()
                                .small()
                                .icon("minus")
                                .disabled(!can_edit || draft.sleep_seconds <= 10)
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.adjust_sleep_seconds(-10, cx);
                                })),
                        )
                        .child(
                            div()
                                .w(px(64.))
                                .flex()
                                .justify_center()
                                .items_end()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(22.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT))
                                        .child(format!("{}", draft.sleep_seconds)),
                                )
                                .child(
                                    div()
                                        .pb_1()
                                        .text_size(px(10.))
                                        .text_color(c(DIM))
                                        .child("s"),
                                ),
                        )
                        .child(
                            Button::new("sleep-plus")
                                .secondary()
                                .small()
                                .icon("plus")
                                .disabled(!can_edit || draft.sleep_seconds >= 2550)
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.adjust_sleep_seconds(10, cx);
                                })),
                        ),
                ),
        )
        .child(
            div()
                .mt_3()
                .flex()
                .items_center()
                .gap_2()
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(9.5))
                        .text_color(c(DIM))
                        .child("常用"),
                )
                .children([30u16, 60, 120, 300, 600, 900].into_iter().map(|secs| {
                    let selected = draft.sleep_seconds == secs;
                    let mut chip = div()
                        .id(("sleep-preset", secs as usize))
                        .px(px(9.))
                        .py(px(4.))
                        .border_1()
                        .border_color(if selected { c(VIOLET) } else { c(LINE) })
                        .bg(if selected { c(VIOLET_BG) } else { c(CARD_ALT) })
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected { c(VIOLET) } else { c(MUTED) })
                        .child(format!("{secs}s"));
                    if can_edit {
                        chip = chip
                            .cursor_pointer()
                            .hover(|s| s.bg(c(CARD_HOVER)).border_color(c(BORDER)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.set_sleep_seconds(secs, cx);
                            }));
                    }
                    chip
                })),
        )
        .into_any_element()
}

fn switches_card(draft: &ConfigView, can_edit: bool, cx: &mut Context<XstApp>) -> AnyElement {
    card()
        .w(px(392.))
        .flex_none()
        .p_4()
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT))
                .child("传感器开关"),
        )
        .child(switch_row(
            "switch-motion-sync",
            "Motion Sync",
            "采样与上报告同步，手感更稳",
            draft.motion_sync,
            can_edit,
            cx.listener(|this, value: &bool, _window, cx| this.toggle_motion_sync(*value, cx)),
        ))
        .child(hline())
        .child(switch_row(
            "switch-angle-snap",
            "直线修正",
            "将接近水平的移动吸附为直线",
            draft.angle_snap,
            can_edit,
            cx.listener(|this, value: &bool, _window, cx| this.toggle_angle_snap(*value, cx)),
        ))
        .child(hline())
        .child(switch_row(
            "switch-ripple",
            "Ripple Control",
            "降低高 DPI 下的抖动",
            draft.ripple_control,
            can_edit,
            cx.listener(|this, value: &bool, _window, cx| this.toggle_ripple(*value, cx)),
        ))
        .child(hline())
        .child(switch_row(
            "switch-led-off",
            "移动时熄灭灯光",
            "移动时关闭主灯，降低功耗",
            draft.led_off_on_moving,
            can_edit,
            cx.listener(|this, value: &bool, _window, cx| this.toggle_led_off(*value, cx)),
        ))
        .into_any_element()
}

fn switch_row(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    checked: bool,
    enabled: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let toggle = Toggle::new(id)
        .checked(checked)
        .disabled(!enabled)
        .on_change(on_change);
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(9.8))
                        .text_color(c(DIM))
                        .child(desc),
                ),
        )
        .child(toggle)
        .into_any_element()
}

pub(crate) fn action_bar(
    app: &mut XstApp,
    changes: usize,
    can_edit: bool,
    applying: bool,
    cx: &mut Context<XstApp>,
) -> AnyElement {
    let offline = !app.device.online;
    let (icon_name, accent, title, subtitle) = if offline {
        ("circle-alert", c(RED), "设备未连接", "连接设备后才能应用更改")
    } else if applying {
        ("loader-circle", c(CYAN), "正在应用更改", "写入 EEPROM 并逐字节回读验证中…")
    } else if changes == 0 {
        ("circle-check", c(GREEN), "没有待应用的更改", "所有设置与设备当前值一致")
    } else {
        (
            "pencil",
            c(PINK),
            "有尚未应用的更改",
            "点击“应用更改”确认写入；会自动备份并回读验证。",
        )
    };

    let right = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            Button::new("perf-reset")
                .secondary()
                .small()
                .icon("rotate-ccw")
                .label("放弃更改")
                .disabled(changes == 0 || applying)
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.reset_draft(cx))),
        )
        .child(
            Button::new("perf-apply")
                .primary()
                .small()
                .icon("check")
                .label(if applying { "写入中…" } else { "应用更改" })
                .disabled(changes == 0 || !can_edit || applying)
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.apply_changes(cx)
                })),
        );

    div()
        .flex()
        .items_center()
        .justify_between()
        .border_t_1()
        .border_color(c(LINE))
        .bg(c(CARD))
        .px_3()
        .py_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_1()
                .min_w_0()
                .pr_3()
                .child(icon(icon_name, 16., accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                .child(if changes > 0 && !offline {
                                    format!("{title}（{changes} 项）")
                                } else {
                                    title.to_string()
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(9.8))
                                .text_color(c(DIM))
                                .child(subtitle),
                        ),
                ),
        )
        .child(right)
        .into_any_element()
}
