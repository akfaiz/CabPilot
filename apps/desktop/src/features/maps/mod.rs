//! Maps page: build the map of a game profile for the tablet, watch the build, and delete maps.
//!
//! Primary task: get a current map onto the tablet. Each game profile has one block with its state, its Build button
//! and its own maps, so nothing on screen has to be matched to a choice made elsewhere. The blocks are in one section
//! per game, each ending with the maps whose profile is no longer found. The build's progress and result are above
//! the sections.

use companion_service::{
    AdminStatus, CommandError, Game, MapBuildState, MapPart, ProfileListing, PublishedMap,
};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    progress::Progress,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Entity, EventEmitter, Role, ScrollHandle, SharedString, Subscription,
    TestSupportExt as _, Window, WindowId, div, px,
};

use crate::i18n::{self, Language, tr};
use crate::model::ServiceModel;
use crate::platform::game_mode::InGameMode;
use crate::ui::card::card;
use crate::ui::confirm::{Question, confirm};
use crate::ui::feedback::{inline_error, status_text};
use crate::ui::page::{page_title, scrollable_page, with_scrollbar};
use crate::ui::server_problem::server_problem;
use crate::ui::setting::note;
use crate::ui::theme::{CONTENT_WIDTH, SECTION_TITLE_SIZE};

mod build_dialog;
mod preview;
mod state;
mod text;
use build_dialog::ask_what_to_build;
pub use preview::{MapPreview, PreviewScreen};
use preview::{Place, PreviewEvent, PreviewedMap};
use state::{
    ProfileRow, ProfilesNote, building_name, game_of, games_in_order, is_map_of, is_other_map,
    profile_rows, profiles_notes,
};
use text::{map_build_text, package_line};

/// What the page asks the shell for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapsEvent {
    /// Show the folders of this game in Settings.
    OpenFolders(Game),
}

impl EventEmitter<MapsEvent> for Maps {}

pub struct Maps {
    model: Entity<ServiceModel>,
    /// Why the last map action failed.
    map_error: Option<CommandError>,
    /// The profile whose build was last started here (its game and id), so its
    /// block can show that it is building, or offer to try again.
    building: Option<(Game, String)>,
    scroll: ScrollHandle,
    /// The map being looked at, if the administrator opened a preview.
    preview: Option<OpenPreview>,
    _subscriptions: [Subscription; 2],
}

/// A map whose preview is open.
struct OpenPreview {
    /// The map's ID.
    id: String,
    at: PreviewAt,
}

enum PreviewAt {
    /// Its window is being made.
    Opening,
    Window(AnyWindowHandle, Entity<PreviewScreen>),
    /// In place of this page.
    Page {
        screen: Entity<PreviewScreen>,
        _left: Subscription,
    },
}

impl std::fmt::Debug for Maps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Maps").finish_non_exhaustive()
    }
}

impl Maps {
    pub fn new(model: Entity<ServiceModel>, cx: &mut Context<Self>) -> Self {
        let page = cx.entity().downgrade();
        let subscriptions = [
            cx.observe(&model, Self::status_changed),
            cx.on_window_closed(move |cx, closed| {
                // Later: the page may be what closes the window right now.
                let page = page.clone();
                cx.defer(move |cx| {
                    let _ = page.update(cx, |page, cx| page.window_closed(closed, cx));
                });
            }),
        ];
        // The preview's window does not outlive the page: nothing else would close it before its map is deleted.
        cx.on_release(|page: &mut Self, cx| page.leave_preview(cx))
            .detach();
        Self {
            model,
            map_error: None,
            building: None,
            scroll: ScrollHandle::new(),
            preview: None,
            _subscriptions: subscriptions,
        }
    }

    /// The open preview, if the administrator opened one.
    #[must_use]
    pub fn preview(&self) -> Option<&Entity<PreviewScreen>> {
        match &self.preview.as_ref()?.at {
            PreviewAt::Opening => None,
            PreviewAt::Window(_, screen) | PreviewAt::Page { screen, .. } => Some(screen),
        }
    }

    /// A map that is gone, or about to be replaced by a build, is not previewed: the preview would show what is no
    /// longer there, from a file it keeps open.
    fn status_changed(&mut self, model: Entity<ServiceModel>, cx: &mut Context<Self>) {
        let status = model.read(cx).status();
        let still_there = self
            .preview
            .as_ref()
            .is_none_or(|open| status.map_packages.iter().any(|map| map.id == open.id));
        if !still_there || status.map_build.is_running() {
            self.leave_preview(cx);
        }
        cx.notify();
    }

    /// Shows the map `id` on this PC: in the preview's window, which is opened if there is none, or brought to the
    /// front.
    fn open_preview(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let status = self.model.read(cx).status();
        let Some(package) = status.map_packages.iter().find(|map| map.id == id) else {
            return;
        };
        let profile = package.profile.name.clone();
        let left_out = package.left_out.clone();
        let path = self.model.read(cx).api().map_package_path(&id);
        let Some(path) = path else {
            self.map_error = Some(CommandError::MapGone);
            cx.notify();
            return;
        };
        self.map_error = None;
        let map = PreviewedMap {
            path,
            profile,
            left_out,
        };
        if InGameMode::is_on(cx) {
            let screen = cx.new(|cx| PreviewScreen::new(Place::Page, map, window, cx));
            let left = cx.subscribe(&screen, |page, _, event, cx| match event {
                PreviewEvent::Close => {
                    page.leave_preview(cx);
                    cx.notify();
                }
            });
            self.preview = Some(OpenPreview {
                id,
                at: PreviewAt::Page {
                    screen,
                    _left: left,
                },
            });
            cx.notify();
            return;
        }
        match &mut self.preview {
            // A second press before the first has shown anything.
            Some(OpenPreview {
                at: PreviewAt::Opening,
                ..
            }) => {}
            Some(open) => {
                if let PreviewAt::Window(handle, screen) = &open.at {
                    let is_other = open.id != id;
                    let shown = handle.update(cx, |_, window, cx| {
                        if is_other {
                            screen.update(cx, |screen, cx| screen.show(map, window, cx));
                        }
                        window.activate_window();
                    });
                    if shown.is_ok() {
                        open.id = id;
                    }
                }
            }
            None => {
                self.preview = Some(OpenPreview {
                    id,
                    at: PreviewAt::Opening,
                });
                cx.spawn(async move |page, cx| {
                    let opened = cx.update(|cx| preview::open_window(map, cx)).await;
                    cx.update(|cx| {
                        let handle = opened.as_ref().ok().map(|(handle, _)| *handle);
                        let kept = page.update(cx, |page, cx| page.window_opened(opened, cx));
                        // The page has gone, or no longer wants it.
                        if let Some(handle) = handle
                            && !kept.unwrap_or(false)
                        {
                            close_window(handle, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// The preview's window is there, or could not be made. False when it is no longer wanted.
    fn window_opened(
        &mut self,
        opened: gpui_kit::Result<(AnyWindowHandle, Entity<PreviewScreen>)>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = self
            .preview
            .as_mut()
            .filter(|open| matches!(open.at, PreviewAt::Opening))
        else {
            return false;
        };
        match opened {
            Ok((handle, screen)) => open.at = PreviewAt::Window(handle, screen),
            Err(error) => {
                eprintln!("cabpilot: could not open the preview's window ({error})");
                self.preview = None;
            }
        }
        cx.notify();
        true
    }

    /// Some window was closed: forget the preview if it was that one's.
    fn window_closed(&mut self, closed: WindowId, cx: &mut Context<Self>) {
        if let Some(open) = &self.preview
            && let PreviewAt::Window(handle, _) = &open.at
            && handle.window_id() == closed
        {
            self.preview = None;
            cx.notify();
        }
    }

    /// Closes the preview, wherever it is.
    fn leave_preview(&mut self, cx: &mut App) {
        if let Some(open) = self.preview.take()
            && let PreviewAt::Window(handle, _) = open.at
        {
            close_window(handle, cx);
        }
    }

    /// Asks what goes into the map of a profile, and then builds it.
    fn ask_to_build(
        &mut self,
        game: Game,
        profile: String,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.entity().downgrade();
        ask_what_to_build(name, window, cx, move |left_out, cx| {
            let _ = page.update(cx, |page, cx| {
                page.start_map_build(game, profile.clone(), left_out, cx);
            });
        });
    }

    fn start_map_build(
        &mut self,
        game: Game,
        profile: String,
        left_out: Vec<MapPart>,
        cx: &mut Context<Self>,
    ) {
        match self
            .model
            .read(cx)
            .api()
            .start_map_build(game, profile.clone(), left_out)
        {
            Ok(()) => {
                self.building = Some((game, profile));
                self.map_error = None;
            }
            Err(error) => self.map_error = Some(error),
        }
        cx.notify();
    }

    fn ask_to_delete(
        &mut self,
        package: &PublishedMap,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.entity().downgrade();
        let id = package.id.clone();
        let package = package.clone();
        confirm(
            window,
            cx,
            move |t| {
                let map = package_line(&package, now_ms(), true, t);
                Question {
                    title: tr!(t, "delete_question"),
                    description: tr!(t, "delete_description", map = &map),
                    action: tr!(t, "delete"),
                }
            },
            move |_, cx| {
                let _ = page.update(cx, |page, cx| page.delete_map(&id, cx));
            },
        );
    }

    fn delete_map(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.preview.as_ref().is_some_and(|open| open.id == id) {
            self.leave_preview(cx);
        }
        self.map_error = self.model.read(cx).api().delete_map(id).err();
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
        let t = i18n::current(cx);
        let (headline, detail) = map_build_text(&status.map_build, t);
        let started = self
            .building
            .as_ref()
            .map(|(game, id)| (*game, id.as_str()));
        if status.map_build.is_running() {
            // Whose map comes first, then the step it is at.
            let (title, step) = match building_name(status, started) {
                Some(name) => (
                    tr!(t, "map_building_for", name = &name),
                    Some(headline.clone()),
                ),
                None => (headline.clone(), None),
            };
            let cancel = Button::new("cancel-map-build")
                .outline()
                .label(tr!(t, "cancel"))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_map_build(cx)));
            return Some(
                card(cx)
                    .child(status_text("map-build-status", title, step, cx))
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(div().flex_1().min_w_0().child(Self::progress_bar(
                                &headline,
                                status.map_build_percent,
                                cx,
                            )))
                            .child(div().flex_none().child(cancel)),
                    )
                    .child(note(cx).child(detail))
                    .into_any_element(),
            );
        }
        let folders = match (&status.map_build, started) {
            (MapBuildState::Failed(problem), Some((game, _)))
                if Language::is_fixed_in_settings(problem) =>
            {
                Some(game)
            }
            _ => None,
        };
        Some(
            card(cx)
                .child(status_text("map-build-status", headline, Some(detail), cx))
                .children(
                    folders
                        .map(|game| Self::settings_button("map-build-settings".into(), game, cx)),
                )
                .into_any_element(),
        )
    }

    /// How far the running build is: a bar and the percentage beside it.
    fn progress_bar(step: &str, percent: u8, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let percent = percent.min(100);
        let label = tr!(t, "map_progress", percent = percent);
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
                    .min_w(px(72.0))
                    .flex_none()
                    .whitespace_nowrap()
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
        let game = row.game;
        let maps = self.map_rows(status, |map| is_map_of(map, game, &row.id), false, cx);
        let (id, name) = (row.id.clone(), row.name.clone());
        let key = format!("{}-{}", game.code(), row.id);
        let button = Button::new(SharedString::from(format!("build-map-{key}")))
            .label(row.build.shown)
            .accessibility_label(row.build.spoken)
            .loading(row.build.busy)
            .disabled(!row.build.enabled)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask_to_build(game, id.clone(), name.clone(), window, cx);
            }));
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
                            .id(SharedString::from(format!("profile-detail-{key}")))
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
    /// that asks first. `name_profile` says whose map each is, for a list that is not already under its profile.
    fn map_rows(
        &self,
        status: &AdminStatus,
        wanted: impl Fn(&PublishedMap) -> bool,
        name_profile: bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let now = now_ms();
        let t = i18n::current(cx);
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
                let deleted = package.clone();
                let actions = h_flex()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("preview-map-{}", package.id)))
                            .outline()
                            .label(tr!(t, "preview"))
                            .disabled(running)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_preview(id.clone(), window, cx);
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("delete-map-{}", package.id)))
                            .ghost()
                            .label(tr!(t, "delete_ask"))
                            .disabled(running)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.ask_to_delete(&deleted, window, cx);
                            })),
                    );
                h_flex()
                    .id(SharedString::from(format!("map-row-{}", package.id)))
                    .role(Role::ListItem)
                    .test_support()
                    .aria_label(line)
                    .flex_wrap()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .child(div().flex_1().min_w(gpui_kit::rems(12.0)).child(shown))
                    .child(div().flex_none().child(actions))
                    .into_any_element()
            })
            .collect()
    }

    /// The way to the folders of `game`, for words that send the user there.
    fn settings_button(
        id: SharedString,
        game: Game,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        h_flex()
            .child(
                Button::new(id)
                    .outline()
                    .label(tr!(i18n::current(cx), "open_settings"))
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(MapsEvent::OpenFolders(game))),
                    ),
            )
            .into_any_element()
    }

    /// Something said in place of profiles that cannot be listed.
    fn note_card(note: ProfilesNote, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let settings = note.folders.map(|game| {
            Self::settings_button(
                SharedString::from(format!("{}-settings", note.id)),
                game,
                cx,
            )
        });
        // Read aloud, it is not seen to be under the game's heading.
        let spoken = match note.game {
            Some(game) => format!("{}: {}", game.name(), note.headline).into(),
            None => note.headline.clone(),
        };
        card(cx)
            .child(
                v_flex()
                    .id(note.id)
                    .role(Role::Status)
                    .test_support()
                    .aria_label(spoken)
                    .gap_1()
                    .child(div().child(note.headline))
                    .children(
                        note.detail.map(|detail| {
                            div().text_color(cx.theme().muted_foreground).child(detail)
                        }),
                    ),
            )
            .children(settings)
            .into_any_element()
    }

    /// The maps of `game` that belong to no profile on the page, if there are any. Without a game, those whose
    /// game is not known.
    fn other_maps(
        &self,
        status: &AdminStatus,
        game: Option<Game>,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let wanted = |map: &PublishedMap| game_of(map) == game && is_other_map(status, map);
        let maps = self.map_rows(status, wanted, true, cx);
        let t = i18n::current(cx);
        (!maps.is_empty()).then(|| {
            card(cx)
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(tr!(t, "other_maps_heading")),
                )
                // Only once the profiles are known can it be said that none has them.
                .when(status.profile_listing == ProfileListing::Ready, |card| {
                    card.child(note(cx).child(tr!(t, "other_maps_note")))
                })
                .children(maps)
                .into_any_element()
        })
    }

    /// One game's name over its `blocks`.
    fn game_section(game: Game, blocks: Vec<gpui_kit::AnyElement>) -> gpui_kit::AnyElement {
        v_flex()
            .gap_3()
            .child(
                div()
                    .id(SharedString::from(format!("maps-game-{}", game.code())))
                    .role(Role::Heading)
                    .test_support()
                    .aria_label(game.name())
                    .text_size(px(SECTION_TITLE_SIZE))
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(game.name()),
            )
            .children(blocks)
            .into_any_element()
    }

    /// The build's state, then a section for each game that has something to show, the one that runs first: its
    /// profiles, one block each, and its other maps.
    fn content(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let status = self.model.read(cx).status();
        if let Some(problem) = &status.startup_problem {
            return server_problem("maps-startup-problem", problem, cx).into_any_element();
        }
        let t = i18n::current(cx);
        let build = self.build_status(&status, cx);
        let building = self
            .building
            .as_ref()
            .map(|(game, id)| (*game, id.as_str()));
        let mut rows = profile_rows(&status, building, t);
        let mut notes = profiles_notes(&status, t);
        let mut sections = Vec::new();
        for game in games_in_order(&status) {
            let mut blocks: Vec<_> = notes
                .extract_if(.., |note| note.game == Some(game))
                .map(|note| Self::note_card(note, cx))
                .collect();
            blocks.extend(
                rows.extract_if(.., |row| row.game == game)
                    .map(|row| self.profile_card(&status, row, cx)),
            );
            blocks.extend(self.other_maps(&status, Some(game), cx));
            if !blocks.is_empty() {
                sections.push(Self::game_section(game, blocks));
            }
        }
        // What is left is about no single game.
        let notes: Vec<_> = notes
            .into_iter()
            .map(|note| Self::note_card(note, cx))
            .collect();
        let unknown = self.other_maps(&status, None, cx);
        v_flex()
            .gap_6()
            .children(build)
            .when_some(self.map_error.as_ref(), |page, error| {
                page.child(inline_error("map-build-error", t.command_error(error), cx))
            })
            .children(notes)
            .children(sections)
            .children(unknown)
            .into_any_element()
    }
}

impl Render for Maps {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(OpenPreview {
            at: PreviewAt::Page { screen, .. },
            ..
        }) = &self.preview
        {
            return screen.clone().into_any_element();
        }
        let t = i18n::current(cx);
        let content = self.content(cx);
        let page = scrollable_page("maps")
            .track_scroll(&self.scroll)
            .gap_6()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                column()
                    .gap_1()
                    .child(page_title(tr!(t, "nav_maps")))
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(tr!(t, "maps_subtitle")),
                    ),
            )
            .child(column().child(content));
        with_scrollbar(page, &self.scroll).into_any_element()
    }
}

fn close_window(handle: AnyWindowHandle, cx: &mut App) {
    // An error says that it is closed already.
    let _ = handle.update(cx, |_, window, _| window.remove_window());
}

/// The page's column: full width up to the shared content width.
fn column() -> gpui_kit::Div {
    v_flex().w_full().max_w(px(CONTENT_WIDTH))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}
