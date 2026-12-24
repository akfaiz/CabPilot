use gpui_kit::component::{
    scroll::{Scrollbar, ScrollbarMode},
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{Div, FontWeight, ScrollHandle, SharedString, Stateful, div, px};

use super::theme::{PAGE_PADDING, TITLE_SIZE};

pub(crate) fn scrollable_page(id: &'static str) -> Stateful<Div> {
    v_flex()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .p(px(PAGE_PADDING))
}

/// `page`, which tracks `scroll`, with a bar at its edge that stays in sight while there is more than the window shows.
pub(crate) fn with_scrollbar(page: impl IntoElement, scroll: &ScrollHandle) -> Div {
    div()
        .relative()
        .size_full()
        .child(page)
        .child(Scrollbar::vertical(scroll).mode(ScrollbarMode::Always))
}

pub(crate) fn page_title(title: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(TITLE_SIZE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.into())
}
