use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, px};

use super::theme::{CARD_PADDING, CARD_RADIUS};

pub(crate) fn card(cx: &App) -> Div {
    v_flex()
        .gap_3()
        .p(px(CARD_PADDING))
        .border_1()
        .border_color(cx.theme().border)
        .rounded(px(CARD_RADIUS))
}
