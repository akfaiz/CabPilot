use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, Role, SharedString, TestSupportExt as _, div};

pub(crate) fn status_text(
    id: &'static str,
    headline: SharedString,
    detail: Option<SharedString>,
    cx: &App,
) -> impl IntoElement {
    v_flex()
        .id(id)
        .role(Role::Status)
        .test_support()
        .aria_label(headline.clone())
        .gap_1()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(headline))
        .children(detail.map(|detail| div().text_color(cx.theme().muted_foreground).child(detail)))
}

pub(crate) fn inline_error(id: &'static str, message: SharedString, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Alert)
        .test_support()
        .aria_label(message.clone())
        .text_color(cx.theme().danger)
        .child(message)
}
