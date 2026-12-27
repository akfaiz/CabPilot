//! A newer version of the app in words, with what can be done about it: on the Overview while there is something to
//! do, and always in Settings.

use companion_service::{AdminStatus, UpdateState, release_page};
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::Notification,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, SharedString};

use crate::i18n::{self, Language, tr};
use crate::model::ServiceModel;
use crate::ui::feedback::status_text;

const DOWNLOADS: &str = "https://github.com/akfaiz/CabPilot/releases/latest";

/// Whether the Overview should speak of it: a version was found, and is not installed yet.
pub(crate) fn concerns(state: &UpdateState) -> bool {
    matches!(
        state,
        UpdateState::Available { .. }
            | UpdateState::Downloading { .. }
            | UpdateState::Restarting { .. }
            | UpdateState::Failed {
                version: Some(_),
                ..
            }
    )
}

/// What the state is, and what more there is to say of it.
fn words(status: &AdminStatus, t: Language) -> (SharedString, Option<SharedString>) {
    match &status.update.state {
        UpdateState::Unsupported => (tr!(t, "update_unsupported"), None),
        UpdateState::Unknown => (tr!(t, "update_unknown"), None),
        UpdateState::Checking => (tr!(t, "update_checking"), None),
        UpdateState::Current => (tr!(t, "update_current"), None),
        UpdateState::Available { version } => (
            tr!(t, "update_available", version = version),
            Some(tr!(t, "update_available_detail")),
        ),
        UpdateState::Downloading { version, percent } => (
            tr!(
                t,
                "update_downloading",
                version = version,
                percent = percent
            ),
            None,
        ),
        UpdateState::Restarting { version } => (
            tr!(t, "update_restarting", version = version),
            status
                .map_build
                .is_running()
                .then(|| tr!(t, "update_after_build")),
        ),
        UpdateState::Failed { version, problem } => (
            match version {
                Some(version) => tr!(t, "update_failed", version = version),
                None => tr!(t, "update_check_failed"),
            },
            Some(t.update_problem(problem)),
        ),
    }
}

/// The state in words and its buttons.
pub(crate) fn update_line(
    model: &Entity<ServiceModel>,
    status: &AdminStatus,
    cx: &App,
) -> impl IntoElement {
    let t = i18n::current(cx);
    let (headline, detail) = words(status, t);
    let install = |label| {
        let model = model.clone();
        Button::new("install-update")
            .primary()
            .label(label)
            .on_click(move |_, window, cx| {
                if let Err(error) = model.read(cx).api().install_update() {
                    let text = i18n::current(cx).command_error(&error);
                    window.push_notification(Notification::error(text), cx);
                }
                model.update(cx, ServiceModel::refresh);
            })
    };
    let look = |label| {
        let model = model.clone();
        Button::new("check-update")
            .outline()
            .label(label)
            .on_click(move |_, _, cx| {
                model.read(cx).api().check_for_update();
                model.update(cx, ServiceModel::refresh);
            })
    };
    let open = |id: &'static str, label, address: String| {
        Button::new(id)
            .outline()
            .label(label)
            .on_click(move |_, _, cx| cx.open_url(&address))
    };
    let notes = |version: &str| {
        open(
            "update-notes",
            tr!(t, "update_notes"),
            release_page(version),
        )
    };
    let downloads = || {
        open(
            "update-downloads",
            tr!(t, "update_downloads"),
            DOWNLOADS.to_owned(),
        )
    };
    let buttons = match &status.update.state {
        UpdateState::Unsupported => vec![downloads()],
        UpdateState::Unknown | UpdateState::Current => vec![look(tr!(t, "update_check"))],
        UpdateState::Available { version } => {
            vec![install(tr!(t, "update_install")), notes(version)]
        }
        UpdateState::Failed {
            version: Some(_), ..
        } => vec![install(tr!(t, "update_retry")), downloads()],
        UpdateState::Failed { version: None, .. } => {
            vec![look(tr!(t, "update_retry")), downloads()]
        }
        UpdateState::Checking
        | UpdateState::Downloading { .. }
        | UpdateState::Restarting { .. } => Vec::new(),
    };
    v_flex()
        .gap_3()
        .child(status_text("update-status", headline, detail, cx))
        .when(!buttons.is_empty(), |line| {
            line.child(h_flex().gap_2().flex_wrap().children(buttons))
        })
}
