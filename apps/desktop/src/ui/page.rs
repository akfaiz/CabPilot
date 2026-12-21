use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{Div, FontWeight, SharedString, Stateful, div, px};

use super::theme::{PAGE_PADDING, TITLE_SIZE};

pub(crate) fn scrollable_page(id: &'static str) -> Stateful<Div> {
    v_flex()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .p(px(PAGE_PADDING))
}

pub(crate) fn page_title(title: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(TITLE_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.into())
}
