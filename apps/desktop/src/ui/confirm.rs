//! The question before something is taken away: the same dialog everywhere, naming what goes and what follows.

use std::rc::Rc;

use gpui_kit::component::{WindowExt as _, button::ButtonVariant};
use gpui_kit::{App, SharedString, Window};

use crate::i18n::{self, Language, tr};

pub(crate) struct Question {
    pub title: SharedString,
    pub description: SharedString,
    /// The verb on the button that does it.
    pub action: SharedString,
}

/// Asks, and does `on_yes` once that button is pressed. `question` is worded anew with each frame, so it follows the
/// language.
pub(crate) fn confirm(
    window: &mut Window,
    cx: &mut App,
    question: impl Fn(Language) -> Question + 'static,
    on_yes: impl Fn(&mut Window, &mut App) + 'static,
) {
    let on_yes = Rc::new(on_yes);
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let t = i18n::current(cx);
        let question = question(t);
        let on_yes = Rc::clone(&on_yes);
        alert
            .title(question.title)
            .description(question.description)
            .confirm()
            .cancel_text(tr!(t, "cancel"))
            .ok_text(question.action)
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, window, cx| {
                on_yes(window, cx);
                true
            })
    });
}
