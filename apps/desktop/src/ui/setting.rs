//! What the Settings page is made of: cards of rows, each with its name and explanation at the left and what changes it
//! at the right.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, SharedString, div, px};

use super::card::card;
use super::theme::CONTENT_WIDTH;

/// Words that explain a setting: quieter and smaller than its name.
pub(crate) fn note(cx: &App) -> Div {
    div().text_sm().text_color(cx.theme().muted_foreground)
}

/// One setting. The control goes under the words where both do not fit side by side.
pub(crate) fn row(
    title: impl Into<SharedString>,
    note: Option<AnyElement>,
    control: Option<AnyElement>,
) -> Div {
    h_flex()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap_x_4()
        .gap_y_2()
        .child(
            v_flex()
                .flex_1()
                .min_w_48()
                .gap_1()
                .child(div().child(title.into()))
                .children(note),
        )
        .children(control.map(|control| div().flex_shrink_0().max_w_full().child(control)))
}

/// Settings that belong together, with a line between one and the next.
pub(crate) fn section(heading: impl Into<SharedString>, rows: Vec<AnyElement>, cx: &App) -> Div {
    card(cx)
        .max_w(px(CONTENT_WIDTH))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(heading.into()),
        )
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            div()
                .when(index > 0, |line| {
                    line.pt_3().border_t_1().border_color(cx.theme().border)
                })
                .child(row)
        }))
}
