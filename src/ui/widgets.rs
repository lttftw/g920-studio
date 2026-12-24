//! Small custom widgets built directly on GPUI elements.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, CursorStyle, FontWeight, Hsla, IntoElement, RenderOnce,
    SharedString, Styled, Window, div, px, svg,
};

use super::theme::*;

pub fn icon(name: &'static str, size: f32, color: Hsla) -> AnyElement {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
        .into_any_element()
}

pub fn capsule(label: impl Into<SharedString>, fg: Hsla, bg: Hsla, border: Hsla) -> AnyElement {
    div()
        .flex()
        .items_center()
        .px(px(6.))
        .py(px(2.))
        .bg(bg)
        .border_l_2()
        .border_color(border)
        .text_color(fg)
        .text_size(px(9.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(label.into())
        .into_any_element()
}

pub fn dot(color: Hsla, size: f32) -> AnyElement {
    div()
        .size(px(size))
        .rounded_full()
        .bg(color)
        .flex_none()
        .into_any_element()
}

pub fn card() -> gpui::Div {
    div()
        .bg(c(CARD))
        .border_t_1()
        .border_color(c(LINE))
}

pub fn card_inset() -> gpui::Div {
    div().bg(c(CARD_ALT))
}

pub fn caption(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(DIM))
        .child(label.into())
}

pub fn hline() -> gpui::Div {
    div().h(px(1.)).w_full().bg(c(LINE)).flex_none()
}


pub fn mono(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .font_family("Consolas")
        .text_color(c(TEXT_SOFT))
        .child(text.into())
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Accent,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    Normal,
    Small,
    Tiny,
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Button {
    id: SharedString,
    label: Option<SharedString>,
    icon: Option<&'static str>,
    kind: ButtonKind,
    size: ButtonSize,
    disabled: bool,
    full_width: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: None,
            kind: ButtonKind::Secondary,
            size: ButtonSize::Normal,
            disabled: false,
            full_width: false,
            on_click: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn primary(self) -> Self {
        self.kind(ButtonKind::Primary)
    }

    pub fn secondary(self) -> Self {
        self.kind(ButtonKind::Secondary)
    }

    pub fn ghost(self) -> Self {
        self.kind(ButtonKind::Ghost)
    }

    pub fn accent(self) -> Self {
        self.kind(ButtonKind::Accent)
    }

    pub fn danger(self) -> Self {
        self.kind(ButtonKind::Danger)
    }

    pub fn small(mut self) -> Self {
        self.size = ButtonSize::Small;
        self
    }

    pub fn tiny(mut self) -> Self {
        self.size = ButtonSize::Tiny;
        self
    }

    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let (height, pad_x, font, icon_size, gap) = match self.size {
            ButtonSize::Normal => (32., 11., 12., 15., 6.),
            ButtonSize::Small => (27., 8., 11., 13., 5.),
            ButtonSize::Tiny => (22., 6., 10., 11., 4.),
        };
        let (bg, fg, border, hover_bg, hover_fg) = match self.kind {
            ButtonKind::Primary => (c(CYAN), on_accent(), c(CYAN), c(0x9AF0FF), on_accent()),
            ButtonKind::Secondary => (c(0x151E2B), c(TEXT_SOFT), c(0x2B3D53), c(0x1D2A3B), c(TEXT)),
            ButtonKind::Ghost => (Hsla::transparent_black(), c(MUTED), Hsla::transparent_black(), c(0x121B28), c(TEXT)),
            ButtonKind::Accent => (c(ACCENT_BG), c(CYAN), c(ACCENT_BORDER), c(0x123949), c(CYAN_SOFT)),
            ButtonKind::Danger => (c(RED_BG), c(0xFFA5AE), c(RED_BORDER), c(0x3A1821), c(0xFFD0D5)),
        };
        let clickable = !self.disabled && self.on_click.is_some();
        let handler = self.on_click;
        let label = self.label;
        let mut el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(gap))
            .h(px(height))
            .px(px(pad_x))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(px(font))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap();
        if self.full_width {
            el = el.w_full();
        }
        if clickable {
            el = el
                .cursor(CursorStyle::PointingHand)
                .hover(move |style| style.bg(hover_bg).text_color(hover_fg));
        } else if self.disabled {
            el = el.opacity(0.38);
        }
        if clickable {
            if let Some(handler) = handler {
                el = el.on_click(move |event, window, cx| handler(event, window, cx));
            }
        }
        if let Some(ic) = self.icon {
            el = el.child(icon(ic, icon_size, fg));
        }
        if let Some(label) = label {
            el = el.child(label);
        }
        el
    }
}

// ---------------------------------------------------------------------------
// Toggle switch
// ---------------------------------------------------------------------------

type ToggleHandler = Box<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Toggle {
    id: SharedString,
    checked: bool,
    disabled: bool,
    on_change: Option<ToggleHandler>,
}

impl Toggle {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            checked: false,
            disabled: false,
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let mut track = div()
            .flex()
            .items_center()
            .flex_none()
            .w(px(34.))
            .h(px(18.))
            .bg(if checked { c(CYAN) } else { c(0x2A3748) })
            .px(px(2.));
        track = if checked {
            track.justify_end()
        } else {
            track.justify_start()
        };
        let knob_color = if checked { on_accent() } else { c(0x8A99AC) };
        let mut el = div()
            .id(self.id)
            .flex()
            .items_center()
            .cursor(if self.disabled {
                CursorStyle::Arrow
            } else {
                CursorStyle::PointingHand
            })
            .child(track.child(div().size(px(14.)).bg(knob_color)));
        if self.disabled {
            el = el.opacity(0.38);
        } else if let Some(handler) = self.on_change {
            el = el.on_click(move |_event, window, cx| handler(&(!checked), window, cx));
        }
        el
    }
}

// ---------------------------------------------------------------------------
// Progress bar
// ---------------------------------------------------------------------------

pub fn bar(fraction: f32, color: Hsla) -> AnyElement {
    let frac = fraction.clamp(0.0, 1.0);
    div()
        .h(px(6.))
        .w_full()
        .bg(c(0x1A2534))
        .child(
            div()
                .h_full()
                .w(px(260. * frac))
                .bg(color),
        )
        .into_any_element()
}

/// A fixed-width bar, used inside cards where the width is known.
pub fn bar_w(fraction: f32, width: f32, color: Hsla) -> AnyElement {
    let frac = fraction.clamp(0.0, 1.0);
    div()
        .h(px(6.))
        .w(px(width))
        .bg(c(0x1A2534))
        .child(
            div()
                .h_full()
                .w(px(width * frac))
                .bg(color),
        )
        .into_any_element()
}

pub fn gradient_card() -> gpui::Div {
    card().bg(gradient(135.0, 0x0C2430, 0x0B1120))
}
