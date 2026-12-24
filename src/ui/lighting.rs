//! Lighting editor: main LED (verified modes / levels / single colour) plus
//! DPI indicator previews. Writes use the same guarded draft/apply pipeline
//! as the performance page.

use gpui::prelude::{FluentBuilder as _, *};
use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, Window, div, px,
};

use crate::app::XstApp;
use crate::model::{
    ConfigView, DPI_SLOTS, MainLedState, color_hsla, main_led_checksum_ok, main_led_mode,
};
use g920_studio::core::{
    MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL, MAIN_LED_DEFAULT_SPEED_LEVEL, MAIN_LED_MODE_OPTIONS,
    main_led_mode_has_speed, main_led_mode_known,
};
use crate::ui::theme::*;
use crate::ui::widgets::*;
use crate::ui::performance::{action_bar, status_banner};
use crate::ui::{PageScroll as _, empty_device};

/// Preset swatches for single-colour main LED modes. Values are raw RGB bytes
/// written directly at 0xA1..=0xA3; the UI-level brightness still applies.
const MAIN_LED_PALETTE: [[u8; 3]; 10] = [
    [255, 0, 0],
    [255, 120, 0],
    [255, 220, 0],
    [0, 220, 90],
    [0, 220, 255],
    [40, 110, 255],
    [150, 80, 255],
    [255, 60, 200],
    [255, 255, 255],
    [255, 210, 150],
];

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

    let mut body = div()
        .id("lighting-scroll")
        .flex_1()
        .min_h_0()
        .pr_1()
        .page_scroll()
        .flex()
        .flex_col()
        .gap_3()
        .pb_3();

    if applying {
        body = body.child(status_banner(
            "loader-circle",
            c(CYAN),
            c(ACCENT_BG),
            c(ACCENT_BORDER),
            "正在写入并回读验证 — 请保持鼠标连接。",
        ));
    }

    body = body
        .child(hero_card(&draft))
        .child(mode_card(&draft, can_edit, cx))
        .child(main_led_editor_card(&draft, can_edit, cx))
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(dpi_colors_card(&draft))
                .child(main_led_card(&baseline)),
        );

    div()
        .flex_1()
        .min_h_0()
        .mt_2()
        .flex()
        .flex_col()
        .gap_3()
        .child(body)
        .child(action_bar(app, changes, can_edit, applying, cx))
        .into_any_element()
}

fn hero_card(config: &ConfigView) -> AnyElement {
    let led = &config.main_led;
    let main_color = color_hsla(led.color);
    let mode = main_led_mode(led.mode);
    let on = matches!(mode.state, MainLedState::OnSingle | MainLedState::OnMulti);
    let multi = matches!(mode.state, MainLedState::OnMulti);
    let active_dpi_color = color_hsla(config.active_color());
    // The illustration is decorative: dim for Off, violet for multi-colour
    // effects, otherwise the real single colour.
    let preview = if !on {
        c(DIM).opacity(0.6)
    } else if multi {
        c(VIOLET)
    } else if led.color == [0, 0, 0] {
        c(MUTED)
    } else {
        main_color
    };
    let (badge_text, badge_fg, badge_bg, badge_border) = match mode.state {
        MainLedState::Off => (
            "主灯已关闭".to_string(),
            c(MUTED),
            c(0x141C28),
            c(BORDER),
        ),
        MainLedState::OnMulti => (
            format!("主灯已开启 · {}（RGB 多色）", mode.name),
            c(VIOLET),
            c(VIOLET_BG),
            c(VIOLET_BORDER),
        ),
        MainLedState::OnSingle => (
            format!("主灯已开启 · {}", mode.name),
            c(VIOLET),
            c(VIOLET_BG),
            c(VIOLET_BORDER),
        ),
        MainLedState::Unknown => (
            format!("主灯模式未识别 0x{:02X}", led.mode),
            c(AMBER),
            c(AMBER_BG),
            c(AMBER_BORDER),
        ),
    };
    div()
        .relative()
        .overflow_hidden()
        .border_t_2()
        .border_color(c(VIOLET))
        .bg(gradient(125.0, 0x1C1837, 0x0B101E))
        .h(px(176.))
        .flex_none()
        .px(px(24.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .max_w(px(470.))
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(VIOLET))
                        .child("RGB  /  LIGHTING"),
                )
                .child(
                    div()
                        .text_size(px(24.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT))
                        .child("主灯与 DPI 灯效"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(MUTED))
                        .line_height(px(19.))
                        .child("7 个已验证主灯模式 · 8 路 DPI 灯色 · 数据来自设备 EEPROM"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .mt_1()
                        .child(capsule(
                            badge_text,
                            badge_fg,
                            badge_bg,
                            badge_border,
                        ))
                        .child(capsule(
                            format!("当前 DPI 色 #{}", hex_color(config.active_color())),
                            active_dpi_color,
                            c(0x11182B),
                            c(0x2A3658),
                        )),
                ),
        )
        .child(
            div()
                .relative()
                .size(px(132.))
                .bg(gradient(135.0, 0x312A67, 0x11192C))
                .border_l_2()
                .border_color(c(VIOLET))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("mouse", 78., preview))
                .child(
                    div()
                        .absolute()
                        .bottom(px(14.))
                        .right(px(12.))
                        .size(px(10.))
                        .rounded_full()
                        .bg(active_dpi_color)
                        .border_1()
                        .border_color(c(0x16142B)),
                ),
        )
        .into_any_element()
}

fn mode_card(draft: &ConfigView, can_edit: bool, cx: &mut Context<XstApp>) -> AnyElement {
    let current = &draft.main_led;
    let current_mode = main_led_mode(current.mode);
    let unknown = !main_led_mode_known(current.mode);
    let mut row = div().flex().flex_wrap().gap_2().mt_4();
    for raw in MAIN_LED_MODE_OPTIONS {
        let info = main_led_mode(raw);
        let selected = current.mode == raw;
        let (icon_name, accent) = match info.state {
            MainLedState::Off => ("power", c(MUTED)),
            MainLedState::OnSingle => ("zap", c(AMBER)),
            MainLedState::OnMulti => ("sparkles", c(VIOLET)),
            MainLedState::Unknown => ("circle-alert", c(RED)),
        };
        let mut tile = div()
            .id(("main-led-mode", raw as usize))
            .w(px(118.))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .py_2()
            .border_1()
            .border_color(if selected { c(CYAN) } else { c(LINE) })
            .bg(if selected { c(0x122A38) } else { c(CARD_ALT) })
            .opacity(if can_edit { 1.0 } else { 0.72 });
        if can_edit {
            tile = tile
                .cursor_pointer()
                .hover(|s| s.bg(c(CARD_HOVER)).border_color(c(BORDER)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.set_main_led_mode(raw, cx);
                }));
        }
        row = row.child(
            tile.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(icon_name, 15., if selected { c(CYAN) } else { accent }))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected { c(TEXT) } else { c(TEXT_SOFT) })
                            .child(info.name),
                    ),
            )
            .child(
                div()
                    .font_family("Consolas")
                    .text_size(px(9.))
                    .text_color(c(DIM))
                    .child(format!("raw 0x{raw:02X}")),
            ),
        );
    }

    let mut el = card()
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
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                .child("主灯模式"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child("7 个已验证模式；未知 0x06 不写入。"),
                        ),
                )
                .child(capsule(
                    format!("当前 {} · 0x{:02X}", current_mode.name, current.mode),
                    if unknown { c(AMBER) } else { c(VIOLET) },
                    if unknown { c(AMBER_BG) } else { c(VIOLET_BG) },
                    if unknown { c(AMBER_BORDER) } else { c(VIOLET_BORDER) },
                )),
        )
        .child(row);
    if unknown {
        el = el.child(
            div()
                .mt_3()
                .flex()
                .items_center()
                .gap_2()
                .border_l_3()
                .border_color(c(AMBER_BORDER))
                .bg(c(AMBER_BG))
                .px_3()
                .py_2()
                .child(icon("circle-alert", 14., c(AMBER)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.))
                        .text_color(c(0xF0D9A4))
                        .child("主灯模式 0x06 未验证；选择上方已知模式并应用。"),
                ),
        );
    }
    el.into_any_element()
}

fn main_led_editor_card(
    draft: &ConfigView,
    can_edit: bool,
    cx: &mut Context<XstApp>,
) -> AnyElement {
    let led = &draft.main_led;
    let mode = main_led_mode(led.mode);
    let on = matches!(mode.state, MainLedState::OnSingle | MainLedState::OnMulti);
    let single = mode.state == MainLedState::OnSingle;
    let checksum = 0x55u8
        .wrapping_sub(led.mode)
        .wrapping_sub(led.color[0])
        .wrapping_sub(led.color[1])
        .wrapping_sub(led.color[2])
        .wrapping_sub(led.speed)
        .wrapping_sub(led.brightness);
    let target = format!(
        "{:02X} {:02X} {:02X} {:02X} {:02X} {:02X} {:02X}",
        led.mode, led.color[0], led.color[1], led.color[2], led.speed, led.brightness, checksum
    );
    let current_checksum_ok = main_led_checksum_ok(&draft.raw);

    let mut el = card()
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
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT))
                                .child("主灯调节"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child("亮度 / 速度 10 档；多色模式 RGB 固定 0,0,0。"),
                        ),
                )
                .child(capsule(
                    if can_edit { "草稿 · 未应用" } else { "设备离线" },
                    if can_edit { c(CYAN) } else { c(AMBER) },
                    if can_edit { c(ACCENT_BG) } else { c(AMBER_BG) },
                    if can_edit { c(ACCENT_BORDER) } else { c(AMBER_BORDER) },
                )),
        )
        .child(
            div()
                .mt_3()
                .flex()
                .items_center()
                .justify_between()
                .bg(c(CARD_ALT))
                .border_l_2()
                .border_color(c(LINE))
                .px_2p5()
                .py_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(icon("info", 13., c(DIM)))
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(c(MUTED))
                                .child("写入 0xA0–0xA6 · 7 字节"),
                        ),
                )
                .child(mono(target)),
        );

    if !current_checksum_ok {
        el = el.child(
            div()
                .mt_2()
                .text_size(px(9.8))
                .text_color(c(AMBER))
                .child("当前 0xA6 校验异常；应用时会重算。"),
        );
    }

    if !on {
        let message = if mode.state == MainLedState::Off {
            "主灯已关闭；选择开启模式后可调亮度、速度与颜色。"
        } else {
            "当前模式未验证；请先选择上方已知模式。"
        };
        return el
            .child(
                div()
                    .mt_4()
                    .bg(c(CARD_ALT))
                    .border_l_2()
                    .border_color(c(LINE))
                    .px_3()
                    .py_2p5()
                    .text_size(px(10.5))
                    .text_color(c(MUTED))
                    .line_height(px(17.))
                    .child(message),
            )
            .into_any_element();
    }

    let brightness_level = led
        .brightness_level()
        .unwrap_or(MAIN_LED_DEFAULT_BRIGHTNESS_LEVEL);
    el = el
        .child(hline().mt_4())
        .child(level_row(
            "亮度",
            format!(
                "档 {brightness_level}/10 · 原始 0x{:02X}（{}）",
                led.brightness, led.brightness
            ),
            brightness_level,
            can_edit,
            "main-led-brightness-minus",
            "main-led-brightness-plus",
            cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.adjust_main_led_brightness(-1, cx);
            }),
            cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.adjust_main_led_brightness(1, cx);
            }),
        ));

    if main_led_mode_has_speed(led.mode) {
        let speed_level = led
            .speed_level()
            .unwrap_or(MAIN_LED_DEFAULT_SPEED_LEVEL);
        el = el
            .child(hline())
            .child(level_row(
                "速度",
                format!(
                    "档 {speed_level}/10 · 原始 0x{:02X}（{}）",
                    led.speed, led.speed
                ),
                speed_level,
                can_edit,
                "main-led-speed-minus",
                "main-led-speed-plus",
                cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.adjust_main_led_speed(-1, cx);
                }),
                cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.adjust_main_led_speed(1, cx);
                }),
            ));
    } else {
        el = el.child(hline()).child(
            div()
                .py(px(11.))
                .text_size(px(10.))
                .text_color(c(DIM))
                .line_height(px(16.))
                .child("常亮模式无可调速度；保留合法原始值。"),
        );
    }

    if single {
        let color = led.color;
        let mut palette = div().flex().items_center().gap_2().mt_3().flex_wrap();
        for (i, rgb) in MAIN_LED_PALETTE.iter().enumerate() {
            let selected = color == *rgb;
            let mut sw = div()
                .id(("main-led-color", i))
                .size(px(25.))
                .bg(color_hsla(*rgb))
                .border_2()
                .border_color(if selected { c(CYAN) } else { c(BORDER_STRONG) });
            if can_edit {
                sw = sw
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(TEXT)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.set_main_led_color(*rgb, cx);
                    }));
            } else {
                sw = sw.opacity(0.68);
            }
            palette = palette.child(sw);
        }
        let mut channels = div().flex().items_center().gap_3().mt_3();
        for channel in 0..3 {
            channels = channels.child(channel_stepper(channel, color[channel], can_edit, cx));
        }
        el = el
            .child(hline().mt_4())
            .child(
                div()
                    .pt_4()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(34.))
                                    .bg(color_hsla(color))
                                    .border_1()
                .border_color(c(BORDER)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT))
                                            .child("单色颜色"),
                                    )
                                    .child(
                                        div()
                                            .font_family("Consolas")
                                            .text_size(px(10.))
                                            .text_color(c(MUTED))
                                            .child(format!(
                                                "RGB {}, {}, {} · #{}",
                                                color[0],
                                                color[1],
                                                color[2],
                                                hex_color(color)
                                            )),
                                    ),
                            ),
                    )
                    .child(palette)
                    .child(channels)
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(9.5))
                            .text_color(c(DIM))
                            .child("预设色直接写入 RGB；R/G/B ±8 微调。"),
                    ),
            );
    } else {
        el = el.child(hline().mt_4()).child(
            div()
                .pt_4()
                .flex()
                .items_start()
                .gap_2()
                .child(icon("info", 14., c(VIOLET)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.5))
                        .text_color(c(MUTED))
                        .line_height(px(17.))
                        .child("多色灯效由固件生成，RGB 固定 0,0,0；只调亮度。"),
                ),
        );
    }

    el.into_any_element()
}

fn level_row(
    title: &'static str,
    desc: String,
    level: u8,
    can_edit: bool,
    minus_id: &'static str,
    plus_id: &'static str,
    on_minus: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_plus: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .py(px(12.))
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT))
                        .child(title),
                )
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(10.))
                        .text_color(c(DIM))
                        .child(desc),
                )
                .child(div().mt_1().child(bar_w(level as f32 / 10., 180., c(CYAN)))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new(minus_id)
                        .secondary()
                        .small()
                        .icon("minus")
                        .disabled(!can_edit || level <= 1)
                        .on_click(on_minus),
                )
                .child(
                    div()
                        .w(px(32.))
                        .flex()
                        .justify_center()
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT))
                        .child(format!("{level}")),
                )
                .child(
                    Button::new(plus_id)
                        .secondary()
                        .small()
                        .icon("plus")
                        .disabled(!can_edit || level >= 10)
                        .on_click(on_plus),
                ),
        )
        .into_any_element()
}

fn channel_stepper(
    channel: usize,
    value: u8,
    can_edit: bool,
    cx: &mut Context<XstApp>,
) -> AnyElement {
    const LABELS: [&str; 3] = ["R", "G", "B"];
    let accent = match channel {
        0 => c(RED),
        1 => c(GREEN),
        2 => c(BLUE),
        _ => c(MUTED),
    };
    let label = LABELS.get(channel).copied().unwrap_or("?");
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(
            div()
                .w(px(14.))
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(accent)
                .child(label),
        )
        .child(
            Button::new(SharedString::from(format!("main-led-rgb-{channel}-minus")))
                .secondary()
                .tiny()
                .icon("minus")
                .disabled(!can_edit || value == 0)
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.adjust_main_led_channel(channel, -8, cx);
                })),
        )
        .child(
            div()
                .w(px(38.))
                .flex()
                .justify_center()
                .font_family("Consolas")
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT))
                .child(format!("{value}")),
        )
        .child(
            Button::new(SharedString::from(format!("main-led-rgb-{channel}-plus")))
                .secondary()
                .tiny()
                .icon("plus")
                .disabled(!can_edit || value == 255)
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.adjust_main_led_channel(channel, 8, cx);
                })),
        )
        .into_any_element()
}

fn dpi_colors_card(config: &ConfigView) -> AnyElement {
    let mut grid = div().flex().flex_wrap().gap_2().mt_4();
    for i in 0..DPI_SLOTS {
        let stage = &config.dpi_stages[i];
        let active = i == config.active_dpi as usize;
        let enabled = i < config.dpi_count as usize;
        let color = color_hsla(stage.color);
        grid = grid.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .w(px(166.))
                .px_3()
                .py_2()
                .bg(c(CARD_ALT))
                .border_1()
                .border_color(if active { c(CYAN) } else { c(LINE) })
                .opacity(if enabled { 1.0 } else { 0.45 })
                .child(
                    div()
                        .size(px(26.))
                        .bg(color)
                        .border_2()
                        .border_color(c(0x0A1018)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_SOFT))
                                .child(format!("DPI {} · {} DPI", i + 1, stage.x)),
                        )
                        .child(
                            div()
                                .font_family("Consolas")
                                .text_size(px(9.))
                                .text_color(c(DIM))
                                .child(format!("#{}", hex_color(stage.color))),
                        ),
                )
                .child(div().flex_1())
                .when(active, |this| {
                    this.child(dot(c(CYAN), 5.))
                }),
        );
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
                                .child("DPI 指示灯颜色"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child(format!(
                                    "{} 个已启用档位 · 当前第 {} 档",
                                    config.dpi_count,
                                    config.active_dpi + 1
                                )),
                        ),
                )
                .child(capsule(
                    "只读总览",
                    c(MUTED),
                    c(0x141C28),
                    c(BORDER),
                )),
        )
        .child(grid)
        .child(
            div()
                .mt_3()
                .pt_2()
                .border_t_1()
                .border_color(c(LINE))
                .flex()
                .items_center()
                .gap_2()
                .child(icon("pencil", 13., c(DIM)))
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(c(DIM))
                        .child("在「性能调校」页点击色点即可修改 DPI 灯色。"),
                ),
        )
        .into_any_element()
}

fn main_led_card(config: &ConfigView) -> AnyElement {
    let led = &config.main_led;
    let color = color_hsla(led.color);
    let mode = main_led_mode(led.mode);
    let on = matches!(mode.state, MainLedState::OnSingle | MainLedState::OnMulti);
    let multi = matches!(mode.state, MainLedState::OnMulti);
    let checksum_ok = main_led_checksum_ok(&config.raw);

    // Multi-colour effects (流光/霓虹/跑马/混彩呼吸) store RGB 0,0,0 while the
    // light is on; show a rainbow swatch instead of black.
    let swatch = div()
        .size(px(38.))
        .flex_none()
        .border_1()
        .border_color(c(LINE));
    let swatch = if multi {
        swatch.bg(gradient(135.0, 0xFF5E7A, 0x65E6FF))
    } else if on {
        swatch.bg(color)
    } else {
        swatch.bg(c(0x161E2A))
    };
    let swatch_title = if multi {
        "RGB 多色".to_string()
    } else {
        format!("#{}", hex_color(led.color))
    };
    let swatch_sub = match mode.state {
        MainLedState::OnMulti => "固件生成的多色灯效".to_string(),
        MainLedState::OnSingle => {
            format!("单色模式 · RGB {}, {}, {}", led.color[0], led.color[1], led.color[2])
        }
        MainLedState::Off => "主灯已关闭（原始模式 4）".to_string(),
        MainLedState::Unknown => format!("未识别的模式 0x{:02X}", led.mode),
    };
    let status_text = match mode.state {
        MainLedState::OnMulti | MainLedState::OnSingle => "已开启",
        MainLedState::Off => "已关闭",
        MainLedState::Unknown => "未知",
    };
    let mode_text = format!("{}（原始 0x{:02X}）", mode.name, led.mode);
    let color_text = if multi {
        if led.color == [0, 0, 0] {
            "RGB 多色（原始 0,0,0）".to_string()
        } else {
            format!("RGB 多色 · #{}", hex_color(led.color))
        }
    } else if on {
        format!("#{}", hex_color(led.color))
    } else {
        format!("{}, {}, {}（已关闭）", led.color[0], led.color[1], led.color[2])
    };
    let checksum_text = if checksum_ok {
        "通过（0x55）".to_string()
    } else {
        "异常".to_string()
    };

    card()
        .w(px(340.))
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
                        .child("主灯当前值（设备）"),
                )
                .child(capsule(
                    "设备当前值",
                    c(AMBER),
                    c(AMBER_BG),
                    c(AMBER_BORDER),
                )),
        )
        .child(
            div()
                .mt_1()
                .mb_3()
                .text_size(px(10.5))
                .text_color(c(MUTED))
                .line_height(px(17.))
                .child("EEPROM 0xA0–0xA6 · 7 字节"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .bg(c(CARD_ALT))
                .border_t_1()
                .border_color(c(LINE))
                .p_2p5()
                .mb_2()
                .child(swatch)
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
                                .child(swatch_title),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(c(DIM))
                                .line_height(px(15.))
                                .child(swatch_sub),
                        ),
                ),
        )
        .child(led_row("状态", status_text.to_string()))
        .child(hline())
        .child(led_row("模式", mode_text))
        .child(hline())
        .child(led_row("颜色", color_text))
        .child(hline())
        .child(led_row(
            "亮度（原始）",
            format!("0x{:02X}（{}）", led.brightness, led.brightness),
        ))
        .child(hline())
        .child(led_row("速度（原始）", format!("{}", led.speed)))
        .child(hline())
        .child(led_row("主灯校验", checksum_text))
        .child(
            div()
                .mt_3()
                .text_size(px(9.8))
                .text_color(c(DIM))
                .line_height(px(15.))
                .child("0 流光 · 1 呼吸 · 2 常亮 · 3 霓虹 · 4 关闭 · 5 跑马 · 7 混彩呼吸"),
        )
        .into_any_element()
}

fn led_row(label: &'static str, value: String) -> AnyElement {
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
                .font_family("Consolas")
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT_SOFT))
                .child(value),
        )
        .into_any_element()
}

fn hex_color(rgb: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}
