//! Maps page: build the map of a game profile for the tablet, watch the build, and delete maps.
//!
//! Primary task: get a current map onto the tablet. The page shows the profiles a map can be built for, the build's
//! progress while it runs, and the maps on offer.

use std::sync::Arc;

use companion_service::{AdminApi, AdminStatus, MapBuildState, ProfileStatus};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName,
    button::{Button, ButtonVariants as _},
    h_flex,
    progress::Progress,
    radio::Radio,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Axis, Entity, Role, SharedString, TestSupportExt as _, Window, base::RadioGroup, div, px,
};

use crate::i18n::{self};
use crate::ui::server_problem::server_problem;
use crate::ui::theme::{CARD_PADDING, CARD_RADIUS, PAGE_PADDING, TITLE_SIZE};

mod preview;
mod text;
pub use preview::MapPreview;
use text::{
    can_build, map_build_text, on_offer_text, package_line, profile_blocked, profile_detail,
};

pub struct Maps {
    status: AdminStatus,
    /// Where the Build map button sends its commands. Absent in views that only show status.
    api: Option<Arc<dyn AdminApi>>,
    /// Why the last Build map click was refused, until the next click.
    map_error: Option<SharedString>,
    /// The map the administrator is being asked to confirm deleting.
    confirm_delete: Option<String>,
    /// The profile the administrator picked to build a map for (its id). Until
    /// one is picked, or if it is gone, the profile in the game is meant.
    chosen_profile: Option<String>,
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
            chosen_profile: None,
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
        cx.notify();
    }

    fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = None;
        cx.notify();
    }

    /// The profile a build is for: the one picked, else the one in the game,
    /// else the first the service lists (those CabPilot knows come first).
    fn selected_profile(&self) -> Option<&ProfileStatus> {
        let profiles = &self.status.map_profiles;
        self.chosen_profile
            .as_deref()
            .and_then(|id| profiles.iter().find(|p| p.id == id))
            .or_else(|| profiles.first())
    }

    fn choose_profile(&mut self, id: String, cx: &mut Context<Self>) {
        self.chosen_profile = Some(id);
        self.map_error = None;
        cx.notify();
    }

    fn start_map_build(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.selected_profile().map(|p| p.id.clone()) else {
            return;
        };
        self.map_error = self
            .api
            .as_ref()
            .and_then(|api| api.start_map_build(profile).err())
            .map(|error| error.message().to_owned().into());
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

    fn map_card(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        if let Some(problem) = &self.status.startup_problem {
            return server_problem("maps-startup-problem", problem, cx).into_any_element();
        }
        let on_offer = matches!(self.status.map_build, MapBuildState::Idle)
            && !self.status.map_packages.is_empty();
        let (headline, detail) = if on_offer {
            on_offer_text(&self.status.map_packages, t)
        } else {
            map_build_text(&self.status.map_build, t)
        };
        let running = self.status.map_build.is_running();
        let profile = self.selected_profile();
        let show_build_status = !matches!(self.status.map_build, MapBuildState::Idle) || on_offer;
        let buildable = profile.is_some_and(can_build);
        let button = if running {
            Button::new("cancel-map-build")
                .outline()
                .label(t.cancel)
                .on_click(cx.listener(|this, _, _, cx| this.cancel_map_build(cx)))
        } else {
            let again = on_offer || matches!(self.status.map_build, MapBuildState::Succeeded(_));
            let label: SharedString = match (&self.status.map_build, profile) {
                (MapBuildState::Failed(_), _) => t.try_again.into(),
                (_, Some(p)) if again || p.map.is_some() => (t.build_again_for)(&p.name).into(),
                (_, Some(p)) => (t.build_map_for)(&p.name).into(),
                (_, None) => t.build_map.into(),
            };
            Button::new("build-map")
                .primary()
                .label(label)
                .icon(IconName::Play)
                .disabled(!buildable)
                .on_click(cx.listener(|this, _, _, cx| this.start_map_build(cx)))
        };
        v_flex()
            .gap_3()
            .p(px(CARD_PADDING))
            .border_1()
            .border_color(cx.theme().border)
            .rounded(px(CARD_RADIUS))
            .when(show_build_status, |card| {
                card.child(
                    v_flex()
                        .id("map-build-status")
                        .role(Role::Status)
                        .test_support()
                        .aria_label(headline.clone())
                        .gap_1()
                        .child(
                            div()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(headline),
                        )
                        .child(div().text_color(cx.theme().muted_foreground).child(detail)),
                )
            })
            .when(running, |card| {
                card.child(self.progress_bar(&headline_for_bar(&self.status, t), cx))
            })
            .when(!self.status.map_profiles.is_empty(), |card| {
                card.child(self.profile_picker(running, cx))
            })
            .when(self.status.map_profiles.is_empty(), |card| {
                card.child(
                    v_flex()
                        .id("no-profiles")
                        .role(Role::Status)
                        .test_support()
                        .aria_label(t.profiles_none)
                        .text_color(cx.theme().muted_foreground)
                        .gap_1()
                        .child(div().child(t.profiles_none))
                        .child(div().child(t.game_user_dir_help)),
                )
            })
            .when_some(self.map_error.clone(), |card, error| {
                card.child(
                    div()
                        .id("map-build-error")
                        .role(Role::Alert)
                        .test_support()
                        .aria_label(error.clone())
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .when(!running && !self.status.map_packages.is_empty(), |card| {
                card.child(self.map_rows(cx))
            })
            .child(h_flex().gap_3().child(button))
            .into_any_element()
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

    /// The profiles a map can be built for, as a choice, and what is known of
    /// the one chosen: where it is, its mods and whether its map is current.
    fn profile_picker(&self, running: bool, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::t(cx);
        let chosen = self.selected_profile().map(|p| p.id.clone());
        let radios = self
            .status
            .map_profiles
            .iter()
            .enumerate()
            .map(|(i, profile)| {
                let id = profile.id.clone();
                Radio::new(SharedString::from(format!("profile-{i}")))
                    .label(SharedString::from(profile.name.clone()))
                    .checked(chosen.as_deref() == Some(profile.id.as_str()))
                    .disabled(running)
                    .px_2()
                    .py_1()
                    .on_change(
                        cx.listener(move |this, _, _, cx| this.choose_profile(id.clone(), cx)),
                    )
            });
        let detail = self.selected_profile().map(|profile| {
            let line = profile_detail(profile, t);
            let hint = profile_blocked(profile);
            v_flex()
                .id("profile-detail")
                .role(Role::Status)
                .test_support()
                .aria_label(line.clone())
                .gap_1()
                .child(div().child(line))
                .children(
                    hint.map(|hint| div().text_color(cx.theme().muted_foreground).child(hint)),
                )
        });
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(t.profile_heading),
            )
            .child(
                RadioGroup::new("profile-choices")
                    .axis(Axis::Horizontal)
                    .aria_label(t.profile_heading)
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(radios),
            )
            .children(detail)
            .into_any_element()
    }

    /// The maps on offer, newest first, each with a Delete button that asks once more.
    fn map_rows(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let now = now_ms();
        let t = i18n::t(cx);
        v_flex()
            .gap_2()
            .children(
                self.status
                    .map_packages
                    .iter()
                    .enumerate()
                    .map(|(i, package)| {
                        let line = package_line(package, now, t);
                        let id = package.id.clone();
                        let asking = self.confirm_delete.as_deref() == Some(package.id.as_str());
                        let actions = if asking {
                            let id = id.clone();
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "confirm-delete-map-{i}"
                                    )))
                                    .label(t.delete_it)
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.delete_map(&id, cx)),
                                    ),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("keep-map-{i}")))
                                        .outline()
                                        .label(t.keep)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.ask_to_delete(None, cx)
                                        })),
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
                                    Button::new(SharedString::from(format!(
                                        "preview-map-{}",
                                        package.id
                                    )))
                                    .outline()
                                    .label(t.preview)
                                    .disabled(previewing)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_preview(preview_id.clone(), window, cx);
                                    })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("delete-map-{i}")))
                                        .outline()
                                        .label(t.delete)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.ask_to_delete(Some(id.clone()), cx);
                                        })),
                                )
                        };
                        h_flex()
                            .id(SharedString::from(format!("map-row-{i}")))
                            .role(Role::ListItem)
                            .test_support()
                            .aria_label(line.clone())
                            .gap_3()
                            .items_center()
                            .justify_between()
                            .child(div().flex_1().min_w_0().child(if asking {
                                SharedString::from(t.delete_question)
                            } else {
                                line
                            }))
                            .child(div().flex_none().child(actions))
                    }),
            )
            .into_any_element()
    }
}

impl Render for Maps {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::t(cx);
        let map_card = self.map_card(cx);
        v_flex()
            .id("maps")
            .size_full()
            .overflow_y_scroll()
            .p(px(PAGE_PADDING))
            .gap_6()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                v_flex()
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
            .child(map_card)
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
            v_flex()
                .id("map-preview-panel")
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

/// The step the build is at, for the progress bar's accessible name.
fn headline_for_bar(status: &AdminStatus, t: &crate::i18n::Catalog) -> String {
    map_build_text(&status.map_build, t).0.to_string()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}
