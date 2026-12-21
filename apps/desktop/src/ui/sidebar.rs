//! The sidebar: the app's name, one entry per page and, at the bottom, Quit.

use gpui_kit::component::{
    Icon, Selectable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, IntoElement, SharedString, div, px};

use crate::i18n::{self, Language, tr};
use crate::shell::{Page, Shell};
use crate::ui::icons;
use crate::ui::logo::logo;
use crate::ui::theme::{
    BODY_TEXT, CONTROL_RADIUS, SIDEBAR_WIDTH, SPACING, SPACING_LARGE, SPACING_SMALL, colour,
    palette,
};

impl Page {
    fn id(self) -> &'static str {
        match self {
            Self::Overview => "nav-overview",
            Self::Maps => "nav-maps",
            Self::Devices => "nav-devices",
            Self::Settings => "nav-settings",
        }
    }

    pub fn label(self, t: Language) -> SharedString {
        match self {
            Self::Overview => tr!(t, "nav_overview"),
            Self::Maps => tr!(t, "nav_maps"),
            Self::Devices => tr!(t, "nav_devices"),
            Self::Settings => tr!(t, "nav_settings"),
        }
    }
}

pub fn sidebar(current: Page, cx: &mut Context<Shell>) -> impl IntoElement {
    let t = i18n::current(cx);
    let colors = palette(cx);
    v_flex()
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .flex_none()
        .px(px(SPACING))
        .py(px(SPACING_LARGE))
        .gap(px(2.0))
        .bg(colour(colors.sidebar))
        .border_r_1()
        .border_color(colour(colors.border))
        .child(
            h_flex()
                .gap(px(SPACING))
                .items_center()
                .px(px(SPACING_SMALL))
                .pb(px(SPACING_LARGE))
                .child(logo(28.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("CabPilot"),
                ),
        )
        .children(Page::ALL.map(|page| entry(page, page == current, t, cx)))
        .child(div().flex_1())
        .child(quit(t, cx))
}

fn row(icon: Icon, label: SharedString, weight: FontWeight) -> impl IntoElement {
    h_flex()
        .w_full()
        .justify_start()
        .items_center()
        .gap(px(10.0))
        .child(icon.size_4())
        .child(
            div()
                .text_size(px(BODY_TEXT))
                .font_weight(weight)
                .child(label),
        )
}

/// One entry. The chosen page is shown by the entry's own fill, and its words are heavier. The words are given as
/// content, not as the button's label, because a label is centred.
fn entry(page: Page, chosen: bool, t: Language, cx: &mut Context<Shell>) -> Button {
    let label = page.label(t);
    Button::new(page.id())
        .ghost()
        .selected(chosen)
        .accessibility_label(label.clone())
        .w_full()
        .h(px(36.0))
        .rounded(px(CONTROL_RADIUS))
        .child(row(
            icons::of(page),
            label,
            if chosen {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            },
        ))
        .on_click(cx.listener(move |shell, _, window, cx| shell.navigate(page, window, cx)))
}

fn quit(t: Language, cx: &mut Context<Shell>) -> Button {
    Button::new("nav-quit")
        .ghost()
        .accessibility_label(tr!(t, "nav_quit"))
        .w_full()
        .h(px(36.0))
        .rounded(px(CONTROL_RADIUS))
        .child(row(icons::quit(), tr!(t, "nav_quit"), FontWeight::NORMAL))
        .on_click(cx.listener(|shell, _, window, cx| shell.confirm_exit(window, cx)))
}
