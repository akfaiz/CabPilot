//! The “Add a device” dialog: a pairing code to scan, then the administrator's
//! yes or no for the device that scanned it.
//!
//! One entity owns the dialog's content because the content changes with the
//! service's state: a code on offer with a countdown, a device waiting for
//! approval, the result. The shell owns the dialog itself (opening, closing and
//! what closing means) and, each poll, has this view take the model's status, so
//! the countdown moves while nothing else changes.
//!
//! The approval prompt lives here, not in a dialog of its own, because a device
//! can only ask after a code was shown, and one surface that moves from "scan
//! this" to "allow this device?" is easier to follow than two stacked ones.
//! Closing the dialog while a device waits denies it.

use std::net::Ipv4Addr;
use std::time::Instant;

use companion_service::{
    AdminStatus, ApprovalPrompt, PairingCode, PairingEnd, PairingState, ServerProblem, ServerState,
};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    h_flex,
    radio::RadioGroup,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{ClipboardItem, Entity, Role, SharedString, TestSupportExt as _, Window, div, px};

use crate::i18n::{self, Language, tr};
use crate::model::ServiceModel;
use crate::qr::{QrMatrix, qr_view};
use crate::time_text::countdown;
use crate::ui::server_problem::server_problem;

/// Side of the QR view in pixels. Scanners need the code large and still.
const QR_EDGE: f32 = 264.0;

pub struct AddDevice {
    model: Entity<ServiceModel>,
    pairing: PairingState,
    approval: Option<ApprovalPrompt>,
    addresses: Vec<Ipv4Addr>,
    problem: Option<ServerProblem>,
    qr: Option<(String, Option<QrMatrix>)>,
    now: Instant,
    /// The last command failed, in words the administrator can act on.
    error: Option<SharedString>,
    /// The link of the code on offer was copied; a new code starts afresh.
    link_copied: bool,
}

impl std::fmt::Debug for AddDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The pairing state prints without its secret.
        f.debug_struct("AddDevice")
            .field("pairing", &self.pairing)
            .field("approval", &self.approval)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

/// What the dialog is showing, for the accessibility tree and for tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A device waits for the administrator.
    Approve {
        device_name: String,
    },
    /// A code is on offer.
    Scan,
    Paired {
        device_name: String,
    },
    Expired,
    NotCompleted,
    /// No code could be made.
    Unavailable,
    Preparing,
}

impl AddDevice {
    pub fn new(model: Entity<ServiceModel>, now: Instant, cx: &mut Context<Self>) -> Self {
        let status = model.read(cx).status();
        let mut view = Self {
            model,
            pairing: PairingState::Idle,
            approval: None,
            addresses: Vec::new(),
            problem: None,
            qr: None,
            now,
            error: None,
            link_copied: false,
        };
        view.take(&status, now);
        view
    }

    /// The step the dialog is on.
    pub fn step(&self) -> Step {
        if let Some(prompt) = &self.approval {
            return Step::Approve {
                device_name: prompt.device_name.clone(),
            };
        }
        match &self.pairing {
            PairingState::Showing(_) => Step::Scan,
            PairingState::Ended(PairingEnd::Paired { device_name }) => Step::Paired {
                device_name: device_name.clone(),
            },
            PairingState::Ended(PairingEnd::Expired) => Step::Expired,
            PairingState::Ended(PairingEnd::NotCompleted) => Step::NotCompleted,
            PairingState::Idle if self.error.is_some() || self.problem.is_some() => {
                Step::Unavailable
            }
            PairingState::Idle => Step::Preparing,
        }
    }

    /// Ask the service for a code, on `address` or the default one.
    pub fn show_code(&mut self, address: Option<Ipv4Addr>, cx: &mut Context<Self>) {
        let api = self.model.read(cx).api();
        let t = i18n::current(cx);
        self.error = api
            .begin_pairing(address)
            .err()
            .map(|error| t.command_error(&error));
        self.reload(cx);
    }

    /// Take the status the service has now, after a command of this view.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.model.update(cx, ServiceModel::refresh);
        let status = self.model.read(cx).status();
        self.take(&status, Instant::now());
        cx.notify();
    }

    /// Take the model's status. Redraws only if something visible changed,
    /// including the countdown's displayed second.
    pub fn sync(&mut self, now: Instant, cx: &mut Context<Self>) {
        let status = self.model.read(cx).status();
        let before = self.signature();
        self.take(&status, now);
        if self.signature() != before {
            cx.notify();
        }
    }

    /// Withdraw the code and deny a device that is waiting. Safe to call twice.
    pub fn dismiss(&self, cx: &gpui_kit::App) {
        let api = self.model.read(cx).api();
        if let Some(prompt) = &self.approval {
            api.answer_approval(prompt.id, false);
        }
        api.cancel_pairing();
    }

    fn take(&mut self, status: &AdminStatus, now: Instant) {
        self.now = now;
        self.pairing = status.pairing.clone();
        self.approval = status.approval.clone();
        match &status.server {
            ServerState::Running { addresses, .. } => {
                self.addresses = addresses.clone();
                self.problem = None;
            }
            ServerState::Failed(problem) => {
                self.addresses.clear();
                self.problem = Some(problem.clone());
            }
            ServerState::Stopped | ServerState::Starting => {
                self.addresses.clear();
                self.problem = None;
            }
        }
        if let PairingState::Showing(code) = &self.pairing {
            if self.qr.as_ref().is_none_or(|(link, _)| link != code.link()) {
                self.qr = Some((code.link().to_owned(), QrMatrix::encode(code.link())));
                self.link_copied = false;
            }
        } else {
            self.qr = None; // the secret is not kept once the code is gone
            self.link_copied = false;
        }
    }

    /// Everything that changes what is drawn.
    fn signature(
        &self,
    ) -> (
        Step,
        Option<u64>,
        Vec<Ipv4Addr>,
        Option<u64>,
        Option<SharedString>,
    ) {
        let seconds = match &self.pairing {
            PairingState::Showing(code) => Some(self.remaining_seconds(code)),
            _ => None,
        };
        let approval_seconds = self.approval.as_ref().map(|prompt| {
            prompt
                .expires_at
                .saturating_duration_since(self.now)
                .as_secs()
        });
        (
            self.step(),
            seconds,
            self.addresses.clone(),
            approval_seconds,
            self.error.clone(),
        )
    }

    fn remaining_seconds(&self, code: &PairingCode) -> u64 {
        code.expires_at()
            .saturating_duration_since(self.now)
            .as_secs()
    }

    fn label(&self, t: Language) -> SharedString {
        match self.step() {
            Step::Approve { device_name } => tr!(t, "step_approve", name = &device_name),
            Step::Scan => tr!(t, "step_scan"),
            Step::Paired { device_name } => tr!(t, "step_paired", name = &device_name),
            Step::Expired => tr!(t, "step_expired"),
            Step::NotCompleted => tr!(t, "step_not_completed"),
            Step::Unavailable => tr!(t, "step_unavailable"),
            Step::Preparing => tr!(t, "step_preparing"),
        }
    }

    // ---- pieces

    fn heading(&self, text: impl Into<SharedString>, cx: &Context<Self>) -> impl IntoElement {
        div()
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(cx.theme().foreground)
            .child(text.into())
    }

    fn muted(&self, text: impl Into<SharedString>, cx: &Context<Self>) -> gpui_kit::Div {
        div()
            .text_color(cx.theme().muted_foreground)
            .child(text.into())
    }

    fn close_button(
        &self,
        id: &'static str,
        label: SharedString,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .outline()
            .label(label)
            .on_click(cx.listener(|this, _, window, cx| this.finish(window, cx)))
    }

    /// For a device without a camera: the same link the code holds, to be entered on it. It is as secret and as
    /// short-lived as the code, so it goes to the clipboard only when asked for and is never shown.
    fn copy_link_button(&self, t: Language, cx: &mut Context<Self>) -> Button {
        let (icon, label) = if self.link_copied {
            (IconName::Check, tr!(t, "link_copied"))
        } else {
            (IconName::Copy, tr!(t, "copy_link"))
        };
        Button::new("pairing-copy-link")
            .ghost()
            .icon(icon)
            .label(label)
            .on_click(cx.listener(|this, _, _, cx| {
                if let PairingState::Showing(code) = &this.pairing {
                    cx.write_to_clipboard(ClipboardItem::new_string(code.link().to_owned()));
                    this.link_copied = true;
                    cx.notify();
                }
            }))
    }

    /// Close the dialog. The shell's close handler withdraws the code and denies a waiting device.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        self.dismiss(cx);
        window.close_dialog(cx);
    }

    fn scan(&self, code: &PairingCode, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let remaining = code.expires_at().saturating_duration_since(self.now);
        let qr = match self.qr.as_ref().and_then(|(_, matrix)| matrix.as_ref()) {
            Some(matrix) => div()
                .id("pairing-qr")
                .role(Role::Image)
                .test_support()
                .aria_label(tr!(t, "pairing_code_label"))
                .child(qr_view(matrix, px(QR_EDGE)))
                .into_any_element(),
            None => {
                Alert::error("pairing-qr-failed", tr!(t, "pairing_qr_failed")).into_any_element()
            }
        };

        // The code on the left, what to do with it on the right: one row, so the
        // dialog fits a small window and the Cancel button is never scrolled out of reach.
        // `min_w_0` lets the text column shrink to the dialog and wrap instead of running off its edge.
        let mut steps = v_flex()
            .gap_3()
            .flex_1()
            .min_w_0()
            .child(self.heading(tr!(t, "scan_heading"), cx))
            .child(self.muted(tr!(t, "scan_instructions"), cx));

        if self.addresses.len() > 1 {
            let selected = self
                .addresses
                .iter()
                .position(|address| *address == code.address());
            let options: Vec<SharedString> = self
                .addresses
                .iter()
                .map(|address| tr!(t, "through_address", address = &address.to_string()))
                .collect();
            steps = steps.child(
                v_flex()
                    .gap_2()
                    .child(self.muted(tr!(t, "network_hint"), cx))
                    .child(
                        div()
                            .id("pairing-address")
                            .test_support()
                            .aria_label(tr!(t, "network_label"))
                            .child(
                                RadioGroup::new("pairing-address-options")
                                    .children(options)
                                    .selected_index(selected)
                                    .on_change(cx.listener(|this, index: &usize, _, cx| {
                                        if let Some(address) = this.addresses.get(*index).copied() {
                                            this.show_code(Some(address), cx);
                                        }
                                    })),
                            ),
                    ),
            );
        }

        steps = steps.child(
            self.muted(tr!(t, crate::i18n::system_key("firewall_hint")), cx)
                .text_sm(),
        );

        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_6()
                    .items_start()
                    .child(
                        v_flex().flex_none().gap_2().items_center().child(qr).child(
                            div()
                                .id("pairing-countdown")
                                .role(Role::Timer)
                                .test_support()
                                .aria_label(tr!(t, "code_ends_in", time = &countdown(remaining)))
                                .text_color(cx.theme().muted_foreground)
                                .child(tr!(t, "code_ends_in", time = &countdown(remaining))),
                        ),
                    )
                    .child(steps),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(self.copy_link_button(t, cx))
                    .child(self.close_button("pairing-cancel", tr!(t, "cancel"), cx)),
            )
            .into_any_element()
    }

    fn approve(&self, prompt: &ApprovalPrompt, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let id = prompt.id;
        let remaining = prompt.expires_at.saturating_duration_since(self.now);
        v_flex()
            .gap_4()
            .child(self.heading(tr!(t, "approve_heading", name = &prompt.device_name), cx))
            .child(self.muted(
                tr!(t, "approve_detail", peer = &prompt.peer.to_string()),
                cx,
            ))
            .child(self.muted(
                tr!(t, "approve_countdown", time = &countdown(remaining)),
                cx,
            ))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("approval-deny")
                            .outline()
                            .label(tr!(t, "deny"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.model.read(cx).api().answer_approval(id, false);
                                this.finish(window, cx);
                            })),
                    )
                    .child(
                        Button::new("approval-allow")
                            .primary()
                            .label(tr!(t, "allow"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model.read(cx).api().answer_approval(id, true);
                                this.reload(cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn result(
        &self,
        icon: IconName,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        actions: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .items_start()
                    .child(Icon::new(icon).large())
                    .child(
                        v_flex()
                            .id("pairing-result")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(self.heading(title, cx))
                            .child(self.muted(detail, cx)),
                    ),
            )
            .child(h_flex().w_full().justify_end().gap_2().child(actions))
            .into_any_element()
    }
}

impl Render for AddDevice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let body = match self.step() {
            Step::Approve { .. } => match self.approval.clone() {
                Some(prompt) => self.approve(&prompt, cx),
                None => div().into_any_element(),
            },
            Step::Scan => match self.pairing.clone() {
                PairingState::Showing(code) => self.scan(&code, cx),
                _ => div().into_any_element(),
            },
            Step::Paired { device_name } => {
                let done = Button::new("pairing-done")
                    .primary()
                    .label(tr!(t, "done"))
                    .on_click(cx.listener(|this, _, window, cx| this.finish(window, cx)));
                self.result(
                    IconName::CircleCheck,
                    tr!(t, "step_paired", name = &device_name),
                    tr!(t, "paired_detail"),
                    done,
                    cx,
                )
            }
            Step::Expired | Step::NotCompleted => {
                let (title, detail) = if self.step() == Step::Expired {
                    (tr!(t, "step_expired"), tr!(t, "expired_detail"))
                } else {
                    (
                        tr!(t, "not_completed_title"),
                        tr!(t, "not_completed_detail"),
                    )
                };
                let actions = h_flex()
                    .gap_2()
                    .child(self.close_button("pairing-close", tr!(t, "close"), cx))
                    .child(
                        Button::new("pairing-new-code")
                            .primary()
                            .label(tr!(t, "show_new_code"))
                            .on_click(cx.listener(|this, _, _, cx| this.show_code(None, cx))),
                    );
                self.result(IconName::CircleAlert, title, detail, actions, cx)
            }
            Step::Unavailable => {
                // An `Alert` cuts its title to one line, and a server problem can be longer than that.
                let (what, words) = match (&self.problem, &self.error) {
                    (Some(problem), _) => (
                        t.server_problem(problem).what,
                        server_problem("pairing-unavailable-problem", problem, cx)
                            .into_any_element(),
                    ),
                    (None, error) => {
                        let what = tr!(t, "code_unavailable");
                        let alert = Alert::error(
                            "pairing-unavailable-alert",
                            error.clone().unwrap_or_default(),
                        )
                        .title(what.clone());
                        (what, alert.into_any_element())
                    }
                };
                v_flex()
                    .gap_4()
                    .child(
                        div()
                            .id("pairing-unavailable")
                            .test_support()
                            .aria_label(what)
                            .child(words),
                    )
                    .child(h_flex().w_full().justify_end().child(self.close_button(
                        "pairing-close",
                        tr!(t, "close"),
                        cx,
                    )))
                    .into_any_element()
            }
            Step::Preparing => self.muted(tr!(t, "preparing_code"), cx).into_any_element(),
        };

        v_flex()
            .id("pairing-state")
            .role(Role::Status)
            .test_support()
            .aria_label(self.label(t))
            .w_full()
            .child(body)
    }
}
