//! Maps page: build the map of a game profile for the tablet, watch the build, and delete maps.
//!
//! Primary task: get a current map onto the tablet. Each game profile has one block with its state, its Build button
//! and its own maps, so nothing on screen has to be matched to a choice made elsewhere. The build's progress and
//! result are above the profiles. Maps whose profile is no longer found are listed last.

use std::sync::Arc;

use companion_service::{AdminApi, AdminStatus, MapBuildState, ProfileStatus, PublishedMap};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName,
    button::{Button, ButtonVariants as _},
    h_flex,
    progress::Progress,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{Entity, Role, ScrollHandle, SharedString, TestSupportExt as _, Window, div, px};

use crate::i18n::{self, Catalog};
use crate::ui::server_problem::server_problem;
use crate::ui::theme::{CARD_PADDING, CARD_RADIUS, CONTENT_WIDTH, PAGE_PADDING, TITLE_SIZE};

mod preview;
mod text;
pub use preview::MapPreview;
use text::{can_build, map_build_text, package_line, profile_blocked, profile_detail};

/// Where the preview panel is among the page's children, to scroll to it.
const PREVIEW_CHILD: usize = 2;

pub struct Maps {
    status: AdminStatus,
    /// Where the Build map button sends its commands. Absent in views that only show status.
    api: Option<Arc<dyn AdminApi>>,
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
        f.debug_struct("Maps")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl Maps {
    pub fn new(status: AdminStatus) -> Self {
        Self {
            status,
            api: None,
            map_error: None,
            confirm_delete: None,
            building: None,
            scroll: ScrollHandle::new(),
            preview: None,
        }
    }

    /// Let the Build map button command the service.
    #[must_use]
    pub fn with_api(mut self, api: Arc<dyn AdminApi>) -> Self {
        self.api = Some(api);
        self
    }

    /// The open preview, if the administrator opened one.
    #[must_use]
    pub fn preview(&self) -> Option<&Entity<MapPreview>> {
        self.preview.as_ref().map(|open| &open.view)
    }

    /// Show a newer status. Redraws only when something changed.
    pub fn set_status(&mut self, status: AdminStatus, cx: &mut Context<Self>) {
        if self.status != status {
            self.status = status;
            // A map that is gone, or about to be replaced by a build, is not previewed: the
            // preview holds its file open, and a file in use cannot be deleted on Windows.
            let still_there = self
                .preview
                .as_ref()
                .is_none_or(|open| self.status.map_packages.iter().any(|map| map.id == open.id));
            if !still_there || self.status.map_build.is_running() {
                self.preview = None;
            }
            cx.notify();
        }
    }

    /// Opens the preview of the map `id` on this PC.
    fn open_preview(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(package) = self.status.map_packages.iter().find(|map| map.id == id) else {
            return;
        };
        let profile = package.profile.name.clone();
        let path = self.api.as_ref().and_then(|api| api.map_package_path(&id));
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
        let Some(api) = &self.api else {
            return;
        };
        match api.start_map_build(profile.clone()) {
            Ok(()) => {
                self.building = Some(profile);
                self.map_error = None;
            }
            Err(error) => self.map_error = Some(error.message().to_owned().into()),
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
        self.map_error = self
            .api
            .as_ref()
            .and_then(|api| api.delete_map(id).err())
            .map(|error| error.message().to_owned().into());
        cx.notify();
    }

    fn cancel_map_build(&mut self, cx: &mut Context<Self>) {
        if let Some(api) = &self.api {
            api.cancel_map_build();
        }
        cx.notify();
    }

    /// What the build is doing or how it ended. Nothing while no build has run.
    fn build_status(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        if matches!(self.status.map_build, MapBuildState::Idle) {
            return None;
        }
        let t = i18n::t(cx);
        let (headline, detail) = map_build_text(&self.status.map_build, t);
        let running = self.status.map_build.is_running();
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
                    card.child(self.progress_bar(&headline, cx)).child(
                        h_flex().child(
                            Button::new("cancel-map-build")
                                .outline()
                                .label(t.cancel)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_map_build(cx))),
                        ),
                    )
                })
                .into_any_element(),
        )
    }

    /// How far the running build is: a bar and the percentage beside it.
    fn progress_bar(&self, step: &str, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let percent = self.status.map_build_percent.min(100);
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

    /// The button that builds, or builds again, the map of one profile.
    fn build_button(&self, i: usize, profile: &ProfileStatus, cx: &mut Context<Self>) -> Button {
        let t = i18n::t(cx);
        let running = self.status.map_build.is_running();
        let started_here = self.building.as_deref() == Some(profile.id.as_str());
        let BuildLabel { shown, spoken } =
            build_label(&self.status.map_build, profile, started_here, t);
        // At most one button stands out: the one for the profile being played,
        // or for the only profile, while it has no current map.
        let wanted = can_build(profile)
            && !profile.map.as_ref().is_some_and(|map| map.up_to_date)
            && (profile.active || self.status.map_profiles.len() == 1);
        let id = profile.id.clone();
        let button = Button::new(SharedString::from(format!("build-map-{i}")))
            .label(shown)
            .accessibility_label(spoken)
            .icon(IconName::Play)
            .loading(running && started_here)
            .disabled(running || !can_build(profile))
            .on_click(cx.listener(move |this, _, _, cx| this.start_map_build(id.clone(), cx)));
        if wanted {
            button.primary()
        } else {
            button.outline()
        }
    }

    /// One game profile: what is known of it, its Build button and its maps.
    fn profile_card(
        &self,
        i: usize,
        profile: &ProfileStatus,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let line = profile_detail(profile, t);
        let hint = profile_blocked(profile);
        let button = self.build_button(i, profile, cx);
        let maps = self.map_rows(|map| map.profile.id == profile.id, false, cx);
        card(cx)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_3()
                    .items_start()
                    .justify_between()
                    .child(
                        v_flex()
                            .id(SharedString::from(format!("profile-detail-{i}")))
                            .role(Role::Status)
                            .test_support()
                            .aria_label(line.clone())
                            .flex_1()
                            .min_w(gpui_kit::rems(12.0))
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(SharedString::from(profile.name.clone())),
                            )
                            .child(div().text_color(cx.theme().muted_foreground).child(line))
                            .children(hint.map(|hint| div().child(hint))),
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
        wanted: impl Fn(&PublishedMap) -> bool,
        name_profile: bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let now = now_ms();
        let t = i18n::t(cx);
        // A build replaces map files, and a file in use cannot be deleted.
        let running = self.status.map_build.is_running();
        self.status
            .map_packages
            .iter()
            .enumerate()
            .filter(|(_, package)| wanted(package))
            .map(|(i, package)| {
                let line = package_line(package, now, true, t);
                let shown = package_line(package, now, name_profile, t);
                let id = package.id.clone();
                let asking = self.confirm_delete.as_deref() == Some(package.id.as_str());
                let actions = if asking {
                    let id = id.clone();
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new(SharedString::from(format!("confirm-delete-map-{i}")))
                                .danger()
                                .label(t.delete_it)
                                .disabled(running)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.delete_map(&id, cx)),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!("keep-map-{i}")))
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
                            Button::new(SharedString::from(format!("delete-map-{i}")))
                                .ghost()
                                .label(t.delete)
                                .disabled(running)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.ask_to_delete(Some(id.clone()), cx);
                                })),
                        )
                };
                h_flex()
                    .id(SharedString::from(format!("map-row-{i}")))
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
        if let Some(problem) = &self.status.startup_problem {
            return server_problem("maps-startup-problem", problem, cx).into_any_element();
        }
        let t = i18n::t(cx);
        let status = self.build_status(cx);
        let profiles: Vec<_> = self
            .status
            .map_profiles
            .iter()
            .enumerate()
            .map(|(i, profile)| self.profile_card(i, profile, cx))
            .collect();
        let others = self.map_rows(
            |map| {
                !self
                    .status
                    .map_profiles
                    .iter()
                    .any(|profile| profile.id == map.profile.id)
            },
            true,
            cx,
        );
        v_flex()
            .gap_3()
            .children(status)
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
            .when(profiles.is_empty(), |page| {
                page.child(
                    card(cx).child(
                        v_flex()
                            .id("no-profiles")
                            .role(Role::Status)
                            .test_support()
                            .aria_label(t.profiles_none)
                            .gap_1()
                            .child(div().child(t.profiles_none))
                            .child(
                                div()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(t.game_user_dir_help),
                            ),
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

/// What a profile's Build button says on screen, and to a screen reader, which
/// does not see which block the button is in.
struct BuildLabel {
    shown: SharedString,
    spoken: SharedString,
}

/// Only this profile's own map makes it "again". `started_here` says the last
/// build started on this page was this profile's.
fn build_label(
    state: &MapBuildState,
    profile: &ProfileStatus,
    started_here: bool,
    t: &Catalog,
) -> BuildLabel {
    let name = &profile.name;
    let label = |shown: &'static str, spoken: String| BuildLabel {
        shown: shown.into(),
        spoken: spoken.into(),
    };
    // A build that just finished may not be in the profile list yet.
    let just_built = matches!(state, MapBuildState::Succeeded(done) if done.profile == *name);
    match state {
        MapBuildState::Running(_) if started_here => label(t.building, t.building.to_owned()),
        MapBuildState::Failed(_) if started_here => label(t.try_again, t.try_again.to_owned()),
        _ if just_built || profile.map.is_some() => label(t.build_again, (t.build_again_for)(name)),
        _ => label(t.build_map, (t.build_map_for)(name)),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}
