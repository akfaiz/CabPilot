//! Maps page: build the map of a game profile for the tablet, watch the build, and delete maps.
//!
//! Primary task: get a current map onto the tablet. Each game profile has one block with its state, its Build button
//! and its own maps, so nothing on screen has to be matched to a choice made elsewhere. The build's progress and
//! result are above the profiles. Maps whose profile is no longer found are listed last.

use companion_service::{AdminStatus, MapBuildState, PublishedMap};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName,
    button::{Button, ButtonVariants as _},
    h_flex,
    progress::Progress,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Entity, Role, ScrollHandle, SharedString, Subscription, TestSupportExt as _, Window, div, px,
};

use crate::i18n;
use crate::model::ServiceModel;
use crate::ui::server_problem::server_problem;
use crate::ui::theme::{CARD_PADDING, CARD_RADIUS, CONTENT_WIDTH, PAGE_PADDING, TITLE_SIZE};

mod preview;
mod state;
mod text;
pub use preview::MapPreview;
use state::{ProfileRow, is_other_map, no_profiles_note, profile_rows};
use text::{map_build_text, package_line};

/// Where the preview panel is among the page's children, to scroll to it.
const PREVIEW_CHILD: usize = 2;

pub struct Maps {
    model: Entity<ServiceModel>,
    /// Why the last Build map click was refused, until the next click.
    map_error: Option<SharedString>,
    /// The map the administrator is being asked to confirm deleting.
    confirm_delete: Option<String>,
    /// The profile whose build was last started here (its id), so its block can
    /// show that it is building, or offer to try again.
    building: Option<String>,
    scroll: ScrollHandle,
    /// The map being looked at, if the administrator opened a preview.
    preview: Option<OpenPreview>,
    _status: Subscription,
}

/// A map whose preview is open.
struct OpenPreview {
    /// The map's ID.
    id: String,
    /// The profile it was built for, for the panel's title.
    profile: String,
    view: Entity<MapPreview>,
}

impl std::fmt::Debug for Maps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Maps").finish_non_exhaustive()
    }
}

impl Maps {
    pub fn new(model: Entity<ServiceModel>, cx: &mut Context<Self>) -> Self {
        let status = cx.observe(&model, Self::status_changed);
        Self {
            model,
            map_error: None,
            confirm_delete: None,
            building: None,
            scroll: ScrollHandle::new(),
            preview: None,
            _status: status,
        }
    }

    /// The open preview, if the administrator opened one.
    #[must_use]
    pub fn preview(&self) -> Option<&Entity<MapPreview>> {
        self.preview.as_ref().map(|open| &open.view)
    }

    /// A map that is gone, or about to be replaced by a build, is not previewed: the preview holds its file open, and
    /// a file in use cannot be deleted on Windows.
    fn status_changed(&mut self, model: Entity<ServiceModel>, cx: &mut Context<Self>) {
        let status = model.read(cx).status();
        let still_there = self
            .preview
            .as_ref()
            .is_none_or(|open| status.map_packages.iter().any(|map| map.id == open.id));
        if !still_there || status.map_build.is_running() {
            self.preview = None;
        }
        cx.notify();
    }

    /// Opens the preview of the map `id` on this PC.
    fn open_preview(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let status = self.model.read(cx).status();
        let Some(package) = status.map_packages.iter().find(|map| map.id == id) else {
            return;
        };
        let profile = package.profile.name.clone();
        let path = self.model.read(cx).api().map_package_path(&id);
        let Some(path) = path else {
            self.map_error = Some(i18n::t(cx).map_gone.into());
            cx.notify();
            return;
        };
        self.map_error = None;
        let view = cx.new(|cx| MapPreview::open(path, cx));
        let focus = view.read(cx).focus_handle();
        window.focus(&focus, cx);
        self.preview = Some(OpenPreview { id, profile, view });
        // The panel is below the list: bring it into view.
        self.scroll.scroll_to_top_of_item(PREVIEW_CHILD);
        cx.notify();
    }

    fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = None;
        cx.notify();
    }

    fn start_map_build(&mut self, profile: String, cx: &mut Context<Self>) {
        match self.model.read(cx).api().start_map_build(profile.clone()) {
            Ok(()) => {
                self.building = Some(profile);
                self.map_error = None;
            }
            Err(error) => self.map_error = Some((i18n::t(cx).command_error)(&error).into()),
        }
        cx.notify();
    }

    fn ask_to_delete(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.confirm_delete = id;
        cx.notify();
    }

    fn delete_map(&mut self, id: &str, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        if self.preview.as_ref().is_some_and(|open| open.id == id) {
            // Let go of the file first: a file that is open cannot be deleted on Windows.
            self.preview = None;
        }
        let t = i18n::t(cx);
        self.map_error = self
            .model
            .read(cx)
            .api()
            .delete_map(id)
            .err()
            .map(|error| (t.command_error)(&error).into());
        cx.notify();
    }

    fn cancel_map_build(&mut self, cx: &mut Context<Self>) {
        self.model.read(cx).api().cancel_map_build();
        cx.notify();
    }

    /// What the build is doing or how it ended. Nothing while no build has run.
    fn build_status(
        &self,
        status: &AdminStatus,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if matches!(status.map_build, MapBuildState::Idle) {
            return None;
        }
        let t = i18n::t(cx);
        let (headline, detail) = map_build_text(&status.map_build, t);
        let running = status.map_build.is_running();
        let percent = status.map_build_percent;
        Some(
            card(cx)
                .child(
                    v_flex()
                        .id("map-build-status")
                        .role(Role::Status)
                        .test_support()
                        .aria_label(headline.clone())
                        .gap_1()
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(headline.clone()),
                        )
                        .child(div().text_color(cx.theme().muted_foreground).child(detail)),
                )
                .when(running, |card| {
                    card.child(Self::progress_bar(&headline, percent, cx))
                        .child(
                            h_flex().child(
                                Button::new("cancel-map-build")
                                    .outline()
                                    .label(t.cancel)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.cancel_map_build(cx)),
                                    ),
                            ),
                        )
                })
                .into_any_element(),
        )
    }

    /// How far the running build is: a bar and the percentage beside it.
    fn progress_bar(step: &str, percent: u8, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let percent = percent.min(100);
        let label = SharedString::from((t.map_progress)(percent));
        h_flex()
            .id("map-build-progress")
            .role(Role::ProgressIndicator)
            .test_support()
            .aria_label(SharedString::from(format!("{step}: {label}")))
            .gap_3()
            .items_center()
            .child(
                div().flex_1().child(
                    Progress::new("map-build-bar")
                        .value(f32::from(percent))
                        .accessibility_label(label.clone()),
                ),
            )
            .child(
                div()
                    .w(px(72.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(label),
            )
            .into_any_element()
    }

    /// One game profile: what is known of it, its Build button and its maps.
    fn profile_card(
        &self,
        status: &AdminStatus,
        row: ProfileRow,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let maps = self.map_rows(status, |map| map.profile.id == row.id, false, cx);
        let id = row.id.clone();
        let button = Button::new(SharedString::from(format!("build-map-{}", row.id)))
            .label(row.build.shown)
            .accessibility_label(row.build.spoken)
            .icon(IconName::Play)
            .loading(row.build.busy)
            .disabled(!row.build.enabled)
            .on_click(cx.listener(move |this, _, _, cx| this.start_map_build(id.clone(), cx)));
        let button = if row.build.primary {
            button.primary()
        } else {
            button.outline()
        };
        card(cx)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_3()
                    .items_start()
                    .justify_between()
                    .child(
                        v_flex()
                            .id(SharedString::from(format!("profile-detail-{}", row.id)))
                            .role(Role::Status)
                            .test_support()
                            .aria_label(row.detail.clone())
                            .flex_1()
                            .min_w(gpui_kit::rems(12.0))
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(row.name),
                            )
                            .child(
                                div()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(row.detail),
                            )
                            .children(row.hint.map(|hint| div().child(hint))),
                    )
                    .child(div().flex_none().child(button)),
            )
            .when(!maps.is_empty(), |card| {
                card.child(
                    v_flex()
                        .gap_2()
                        .pt_3()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .children(maps),
                )
            })
            .into_any_element()
    }

    /// The maps `wanted` picks, newest first, each with Preview and a Delete
    /// that asks once more. `name_profile` says whose map each is, for a list
    /// that is not already under its profile.
    fn map_rows(
        &self,
        status: &AdminStatus,
        wanted: impl Fn(&PublishedMap) -> bool,
        name_profile: bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let now = now_ms();
        let t = i18n::t(cx);
        // A build replaces map files, and a file in use cannot be deleted.
        let running = status.map_build.is_running();
        status
            .map_packages
            .iter()
            .filter(|package| wanted(package))
            .map(|package| {
                let line = package_line(package, now, true, t);
                let shown = package_line(package, now, name_profile, t);
                let id = package.id.clone();
                let asking = self.confirm_delete.as_deref() == Some(package.id.as_str());
                let actions = if asking {
                    let id = id.clone();
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new(SharedString::from(format!(
                                "confirm-delete-map-{}",
                                package.id
                            )))
                            .danger()
                            .label(t.delete_it)
                            .disabled(running)
                            .on_click(cx.listener(move |this, _, _, cx| this.delete_map(&id, cx))),
                        )
                        .child(
                            Button::new(SharedString::from(format!("keep-map-{}", package.id)))
                                .outline()
                                .label(t.keep)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.ask_to_delete(None, cx)),
                                ),
                        )
                } else {
                    let preview_id = id.clone();
                    let previewing = self
                        .preview
                        .as_ref()
                        .is_some_and(|open| open.id == package.id);
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new(SharedString::from(format!("preview-map-{}", package.id)))
                                .outline()
                                .label(t.preview)
                                .disabled(previewing || running)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_preview(preview_id.clone(), window, cx);
                                })),
                        )
                        .child(
                            Button::new(SharedString::from(format!("delete-map-{}", package.id)))
                                .ghost()
                                .label(t.delete)
                                .disabled(running)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.ask_to_delete(Some(id.clone()), cx);
                                })),
                        )
                };
                h_flex()
                    .id(SharedString::from(format!("map-row-{}", package.id)))
                    .role(Role::ListItem)
                    .test_support()
                    .aria_label(line)
                    .flex_wrap()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .child(div().flex_1().min_w(gpui_kit::rems(12.0)).child(if asking {
                        SharedString::from(t.delete_question)
                    } else {
                        shown
                    }))
                    .child(div().flex_none().child(actions))
                    .into_any_element()
            })
            .collect()
    }

    /// The build's state, then one block per profile, then any other maps.
    fn content(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let status = self.model.read(cx).status();
        if let Some(problem) = &status.startup_problem {
            return server_problem("maps-startup-problem", problem, cx).into_any_element();
        }
        let t = i18n::t(cx);
        let build = self.build_status(&status, cx);
        let profiles: Vec<_> = profile_rows(&status, self.building.as_deref(), t)
            .into_iter()
            .map(|row| self.profile_card(&status, row, cx))
            .collect();
        let others = self.map_rows(&status, |map| is_other_map(&status, map), true, cx);
        let note = no_profiles_note(&status, t);
        v_flex()
            .gap_3()
            .children(build)
            .when_some(self.map_error.clone(), |page, error| {
                page.child(
                    div()
                        .id("map-build-error")
                        .role(Role::Alert)
                        .test_support()
                        .aria_label(error.clone())
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .when_some(note, |page, (headline, detail)| {
                page.child(
                    card(cx).child(
                        v_flex()
                            .id("no-profiles")
                            .role(Role::Status)
                            .test_support()
                            .aria_label(headline.clone())
                            .gap_1()
                            .child(div().child(headline))
                            .children(detail.map(|detail| {
                                div().text_color(cx.theme().muted_foreground).child(detail)
                            })),
                    ),
                )
            })
            .children(profiles)
            .when(!others.is_empty(), |page| {
                page.child(
                    card(cx)
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(t.other_maps_heading),
                        )
                        .children(others),
                )
            })
            .into_any_element()
    }
}

impl Render for Maps {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::t(cx);
        let content = self.content(cx);
        v_flex()
            .id("maps")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(PAGE_PADDING))
            .gap_6()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                column()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(TITLE_SIZE))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(t.nav_maps),
                    )
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(t.maps_subtitle),
                    ),
            )
            .child(column().child(content))
            .children(self.preview_panel(cx))
    }
}

impl Maps {
    /// The panel with the preview of one map, under the map card.
    fn preview_panel(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let open = self.preview.as_ref()?;
        let t = i18n::t(cx);
        let title = SharedString::from((t.preview_title)(&open.profile));
        Some(
            column()
                .id("map-preview-panel")
                .flex_none()
                .gap_3()
                .p(px(CARD_PADDING))
                .border_1()
                .border_color(cx.theme().border)
                .rounded(px(CARD_RADIUS))
                .child(
                    h_flex()
                        .gap_3()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            Button::new("close-preview")
                                .outline()
                                .label(t.preview_close)
                                .on_click(cx.listener(|this, _, _, cx| this.close_preview(cx))),
                        ),
                )
                .child(
                    // Cached: the map is repainted when it changes, not each time something else on the page does.
                    div().h(gpui_kit::rems(32.0)).child(
                        open.view
                            .clone()
                            .cached(gpui_kit::StyleRefinement::default().size_full()),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// The page's column: full width up to the shared content width.
fn column() -> gpui_kit::Div {
    v_flex().w_full().max_w(px(CONTENT_WIDTH))
}

/// A bordered block of the page.
fn card(cx: &gpui_kit::App) -> gpui_kit::Div {
    v_flex()
        .gap_3()
        .p(px(CARD_PADDING))
        .border_1()
        .border_color(cx.theme().border)
        .rounded(px(CARD_RADIUS))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}
