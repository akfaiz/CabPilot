//! An error and the next step, with both lines free to wrap.

use companion_service::ServerProblem;

use crate::i18n;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, Role, TestSupportExt as _, div};

pub fn server_problem(id: &'static str, problem: &ServerProblem, cx: &App) -> impl IntoElement {
    let problem = i18n::current(cx).server_problem(problem);
    v_flex()
        .id(id)
        .role(Role::Alert)
        .test_support()
        .aria_label(problem.what.clone())
        .w_full()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(super::theme::colour(super::theme::palette(cx).danger))
                .child(problem.what.clone()),
        )
        .child(
            div()
                .text_color(cx.theme().muted_foreground)
                .child(problem.recovery),
        )
}
