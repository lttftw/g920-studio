//! Key mapping editor.
//!
//! Writes use the same guarded draft/apply pipeline as performance and
//! lighting: unlock -> edit draft -> backup -> baseline check -> 4-byte
//! record writes -> byte-for-byte readback. Only verified direct actions are
//! offered; media/keyboard (0x05 + 0x100 combo data), combos, macros and the
//! six non-custom slots stay read-only and are preserved.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, Styled, div, px,
};

use g920_studio::core::{
    key_action_for_code, key_checksum_ok, KeyActionInfo, KEY_ACTIONS, WRITABLE_KEY_COUNT,
};

use crate::app::XstApp;
use crate::model::ConfigView;
use crate::ui::performance::{action_bar, status_banner};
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
    let selected = app.selected_key.min(WRITABLE_KEY_COUNT - 1);

    let mut body = div()
        .id("buttons-scroll")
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
            "正在写入按键并回读验证 — 请保持鼠标连接。",
        ));
    }

    body = body
        .child(key_list_card(&baseline, &draft, selected, can_edit, cx))
        .child(key_editor_card(&baseline, &draft, selected, can_edit, applying, cx))
        .child(raw_table_card(&baseline));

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

/// Human-readable name for a raw record. Media/keyboard keys are deliberately
/// shown as read-only (their meaning lives in the 0x100 combo area, which this
/// version does not decode or write).
fn describe_raw(raw: [u8; 4]) -> (&'static str, String) {
    let code = [raw[0], raw[1], raw[2]];
    if let Some(action) = key_action_for_code(code) {
        return (action.name, action.note.to_string());
    }
    // K6 is the confirmed media-key (Mute) record on this device:
    // 05 00 00 50 + consumer report 82 E2 00 / 42 E2 00 in the 0x1A0 combo row.
    if raw == [0x05, 0x00, 0x00, 0x50] {
        return (
            "静音（媒体键，只读）",
            "K6 当前媒体键，combo 区 consumer 0xE2 = Mute；本版原样保留 0x05 记录与 0x100 数据区，不写入".into(),
        );
    }
    if raw[0] == 0x05 {
        return (
            "媒体 / 键盘动作（只读）",
            "0x05 开头的复合动作；含义在 0x100 组合数据区，本版原样保留且不写该区".into(),
        );
    }
    if !key_checksum_ok(raw) {
        return (
            "按键记录校验失败",
            format!(
                "原始 {}；四字节和不是 0x55，保持只读不重写",
                hex_spaced(&raw)
            ),
        );
    }
    (
        "未验证动作（只读）",
        format!("原始 {}；不在已验证的直接动作表内，保持只读", hex_spaced(&raw)),
    )
}

fn hex_spaced(raw: &[u8]) -> String {
    raw.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn raw_code(raw: [u8; 4]) -> [u8; 3] {
    [raw[0], raw[1], raw[2]]
}

fn key_list_card(
    baseline: &ConfigView,
    draft: &ConfigView,
    selected: usize,
    _can_edit: bool,
    cx: &mut Context<XstApp>,
) -> AnyElement {
    let mut left = div().flex().flex_col().gap_2();
    let mut right = div().flex().flex_col().gap_2();
    for i in 0..WRITABLE_KEY_COUNT {
        let raw = draft.keys.get(i).copied().unwrap_or([0, 0, 0, 0x55]);
        let base_raw = baseline.keys.get(i).copied().unwrap_or([0, 0, 0, 0x55]);
        let edited = raw != base_raw;
        let (name, _) = describe_raw(raw);
        let is_selected = i == selected;
        let mut row = div()
            .id(("key-select", i))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_2()
            .border_1()
            .border_color(if is_selected { c(PINK) } else { c(LINE) })
            .bg(if is_selected { c(PINK_BG) } else { c(CARD_ALT) })
            .px_2p5()
            .py_2()
            .hover(|s| s.bg(c(CARD_HOVER)).border_color(c(BORDER)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.select_key(i, cx);
            }))
            .child(
                div()
                    .size(px(27.))
                    .flex_none()
                    .bg(if is_selected { c(PINK_BG) } else { c(CARD) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if is_selected { c(PINK) } else { c(MUTED) })
                    .child(format!("K{}", i + 1)),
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
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if raw[0] == 0x05 || key_action_for_code(raw_code(raw)).is_none() {
                                c(AMBER)
                            } else {
                                c(TEXT)
                            })
                            .child(name)
                            .truncate(),
                    )
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(8.8))
                            .text_color(c(DIM))
                            .child(format!("raw {}", hex_spaced(&raw))),
                    ),
            )
            .child(if edited { dot(c(AMBER), 6.) } else { dot(c(DIM).opacity(0.35), 5.) });
        if i < 3 {
            left = left.child(row);
        } else {
            right = right.child(row);
        }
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
                .mb_2()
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
                                .child("实体按键 · K1–K6"),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child("点击按键查看或修改动作；只写入有改动的槽。"),
                        ),
                )
                .child(capsule("已验证直接动作", c(PINK), c(PINK_BG), c(PINK_BORDER))),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(left.flex_1().min_w_0())
                .child(right.flex_1().min_w_0()),
        )
        .into_any_element()
}

fn key_editor_card(
    baseline: &ConfigView,
    draft: &ConfigView,
    selected: usize,
    can_edit: bool,
    applying: bool,
    cx: &mut Context<XstApp>,
) -> AnyElement {
    let base_raw = baseline.keys.get(selected).copied().unwrap_or([0, 0, 0, 0x55]);
    let raw = draft.keys.get(selected).copied().unwrap_or(base_raw);
    let code = raw_code(raw);
    let action = key_action_for_code(code);
    let (base_name, _) = describe_raw(base_raw);
    let edited = raw != base_raw;
    let left_count = (0..WRITABLE_KEY_COUNT)
        .filter(|i| {
            draft
                .keys
                .get(*i)
                .map(|k| raw_code(*k) == [0x01, 0x01, 0x00])
                .unwrap_or(false)
        })
        .count();
    let is_media = raw[0] == 0x05;
    let checksum = 0x55u8
        .wrapping_sub(raw[0])
        .wrapping_sub(raw[1])
        .wrapping_sub(raw[2]);

    let mut el = card()
        .flex_none()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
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
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT))
                                        .child(format!("按键 {} 的动作", selected + 1)),
                                )
                                .child(if edited {
                                    capsule("已修改", c(AMBER), c(AMBER_BG), c(AMBER_BORDER))
                                } else {
                                    capsule("未改动", c(MUTED), c(CARD_ALT), c(BORDER))
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(c(MUTED))
                                .child(format!(
                                    "当前设备：{} · 原始 {}　→　目标 {} · {}（校验 0x{:02X}）",
                                    base_name,
                                    hex_spaced(&base_raw),
                                    action.map(|a| a.name).unwrap_or(if is_media {
                                        if raw == [0x05, 0x00, 0x00, 0x50] {
                                            "静音（媒体键，只读）"
                                        } else {
                                            "媒体/键盘动作（只读）"
                                        }
                                    } else {
                                        "未验证动作（只读）"
                                    }),
                                    hex_spaced(&raw[..3]),
                                    checksum
                                )),
                        ),
                )
                .child(
                    Button::new("key-restore")
                        .secondary()
                        .small()
                        .icon("rotate-ccw")
                        .label("恢复此键当前值")
                        .disabled(!edited || !can_edit || applying)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.reset_key_action(selected, cx);
                        })),
                ),
        );

    if checksum != raw[3] {
        el = el.child(
            div()
                .border_l_3()
                .border_color(c(RED_BORDER))
                .bg(c(RED_BG))
                .px_2p5()
                .py_2()
                .text_size(px(10.5))
                .text_color(c(0xFFC8C8))
                .child("校验异常；改动后会重算 0x55−sum，未改动则保留原始字节。"),
        );
    }

    if action.is_none() {
        el = el.child(
            div()
                .flex()
                .items_start()
                .gap_2()
                .border_l_3()
                .border_color(c(AMBER_BORDER))
                .bg(c(AMBER_BG))
                .px_2p5()
                .py_2()
                .child(icon("info", 15., c(AMBER)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.5))
                        .text_color(c(0xF0D9A4))
                        .line_height(px(17.))
                        .child(if is_media {
                            "K6 当前为「静音」媒体键（0x05 + 0x100 组合数据）。改成下方直接动作只替换这 4 字节记录；旧组合数据保留但不再生效。"
                        } else {
                            "此键当前为未验证动作；选择下方动作会替换这 4 字节记录。"
                        }),
                ),
        );
    }

    let selected_group = action.map(|a| a.group).unwrap_or("");
    for group in ["鼠标", "DPI", "特色功能"] {
        let group_accent = match group {
            "DPI" => c(VIOLET),
            "特色功能" => c(ORANGE),
            _ => c(CYAN),
        };
        let mut row = div().flex().flex_wrap().gap_2();
        for (ai, item) in KEY_ACTIONS.iter().enumerate() {
            if item.group != group {
                continue;
            }
            row = row.child(action_tile(item, selected, ai, item.code == code, can_edit, cx));
        }
        el = el
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mt_1()
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected_group == group { group_accent } else { c(MUTED) })
                            .child(group),
                    )
                    .child(div().flex_1().h(px(1.)).bg(c(BORDER))),
            )
            .child(row);
    }

    if left_count == 0 {
        el = el.child(
            div()
                .border_l_3()
                .border_color(c(RED_BORDER))
                .bg(c(RED_BG))
                .px_2p5()
                .py_2()
                .text_size(px(10.5))
                .text_color(c(0xFFC8C8))
                .child("草稿中没有鼠标左键。请先把另一个键设为「鼠标左键」，否则无法应用。"),
        );
    }

    el.into_any_element()
}

fn action_tile(
    item: &'static KeyActionInfo,
    selected_key: usize,
    action_index: usize,
    selected: bool,
    can_edit: bool,
    cx: &mut Context<XstApp>,
) -> AnyElement {
    let (icon_name, accent, tint_bg) = match item.group {
        "DPI" => ("gauge", c(VIOLET), c(VIOLET_BG)),
        "特色功能" => ("zap", c(ORANGE), c(ORANGE_BG)),
        _ => ("mouse-pointer-click", c(CYAN), c(0x122A38)),
    };
    let mut tile = div()
        .id(("key-action", selected_key * KEY_ACTIONS.len() + action_index))
        .w(px(150.))
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .px_2p5()
        .py_2()
        .border_1()
        .border_color(if selected { accent } else { c(LINE) })
        .bg(if selected { tint_bg } else { c(CARD_ALT) })
        .opacity(if can_edit { 1.0 } else { 0.72 });
    if can_edit {
        tile = tile
            .cursor_pointer()
            .hover(|s| s.bg(c(CARD_HOVER)).border_color(c(BORDER)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.set_key_action(selected_key, item.code, cx);
            }));
    }
    tile.child(icon(icon_name, 14., if selected { accent } else { c(MUTED) }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected { c(TEXT) } else { c(TEXT_SOFT) })
                        .child(item.name),
                )
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(8.8))
                        .text_color(c(DIM))
                        .child(format!(
                            "{:02X} {:02X} {:02X}",
                            item.code[0], item.code[1], item.code[2]
                        )),
                ),
        )
        .into_any_element()
}

fn raw_table_card(config: &ConfigView) -> AnyElement {
    let mut groups = div().flex().flex_wrap().gap_2().mt_4();
    for i in 0..WRITABLE_KEY_COUNT {
        let raw = config.keys.get(i).copied().unwrap_or([0; 4]);
        let valid = key_checksum_ok(raw);
        groups = groups.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w(px(112.))
                .px_2()
                .py_2()
                .bg(c(CARD_ALT))
                .border_t_1()
                .border_color(if valid { c(LINE) } else { c(RED_BORDER) })
                .child(
                    div()
                        .text_size(px(9.))
                        .text_color(c(DIM))
                        .child(format!("K{} · 0x{:02X}", i + 1, 0x60 + i * 4)),
                )
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(9.5))
                        .text_color(if raw_code(raw) == [0, 0, 0] {
                            c(DIM)
                        } else {
                            c(TEXT_SOFT)
                        })
                        .child(format!(
                            "{:02X} {:02X} {:02X} {:02X}",
                            raw[0], raw[1], raw[2], raw[3]
                        )),
                ),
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
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT))
                .child("按键原始表（设备当前值）"),
        )
        .child(
            div()
                .mt_1()
                .text_size(px(10.5))
                .text_color(c(MUTED))
                .child("EEPROM 0x60–0x77 · K1–K6 × 4 字节 · 校验和 0x55。K7 起无实体键，剩余槽位保留不写。"),
        )
        .child(groups)
        .into_any_element()
}
