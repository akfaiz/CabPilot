//! The preview as the administrator sees it: the map over all of the room there
//! is, with the search field and the buttons on top of it.
//!
//! It is the content of a window of its own. In the Steam Deck's Game Mode,
//! which shows one window at a time, it takes the place of the Maps page.

use std::path::PathBuf;
use std::sync::Arc;

use companion_service::MapPart;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::{ListEvent, ListState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, Entity, EventEmitter, Focusable as _, KeyDownEvent, Role,
    SharedString, Subscription, Task, TestSupportExt as _, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, px, rems, size,
};

use super::MapPreview;
use super::places::{Answer, FoundPlace, PlaceList, Places};
use crate::i18n::{self, Language, tr};
use crate::settings::{self, MapType};
use crate::ui::{icons, theme, title_bar};

/// The first size of the preview's window, and the smallest it can have.
const WINDOW_SIZE: (f32, f32) = (1100.0, 760.0);
const WINDOW_MIN_SIZE: (f32, f32) = (480.0, 360.0);
/// How much of the screen the window takes at most.
const SCREEN_SHARE: f32 = 0.9;

/// Where the preview is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A window of its own, which can fill the screen.
    Window,
    /// The room of the Maps page. It has a button to leave it.
    Page,
}

/// What the preview asks of whoever shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewEvent {
    /// Leave the preview (only on [`Place::Page`]; a window is closed as any other).
    Close,
}

/// A map to preview.
#[derive(Clone, Debug)]
pub struct PreviewedMap {
    /// Where its package is.
    pub path: PathBuf,
    /// The profile it was built for.
    pub profile: String,
    /// What it was built without.
    pub left_out: Vec<MapPart>,
}

pub struct PreviewScreen {
    place: Place,
    shown: Shown,
    search: Entity<InputState>,
    /// The search that Enter started.
    picking: Task<()>,
    /// What the window's title bar was last told, which is the system's.
    dark: Option<bool>,
    _subscriptions: [Subscription; 2],
}

/// What belongs to one map, and goes with it.
struct Shown {
    profile: String,
    map: Entity<MapPreview>,
    places: Arc<Places>,
    list: Entity<ListState<PlaceList>>,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<PreviewEvent> for PreviewScreen {}

impl std::fmt::Debug for PreviewScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewScreen").finish_non_exhaustive()
    }
}

impl PreviewScreen {
    pub fn new(
        place: Place,
        map: PreviewedMap,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!(i18n::current(cx), "preview_search"))
        });
        let subscriptions = [
            cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.pick_first(window, cx),
                InputEvent::Change => this.typed(cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }),
            cx.observe_global_in::<Language>(window, |this, window, cx| {
                let placeholder = tr!(i18n::current(cx), "preview_search");
                this.search.update(cx, |search, cx| {
                    search.set_placeholder(placeholder, window, cx);
                });
                this.name_window(window, cx);
                cx.notify();
            }),
        ];
        let shown = Self::start(map, window, cx);
        Self {
            place,
            shown,
            search,
            picking: Task::ready(()),
            dark: None,
            _subscriptions: subscriptions,
        }
    }

    /// Shows another map in the same place.
    pub fn show(&mut self, map: PreviewedMap, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = Self::start(map, window, cx);
        self.picking = Task::ready(());
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.name_window(window, cx);
        cx.notify();
    }

    /// The map itself.
    #[must_use]
    pub fn map(&self) -> &Entity<MapPreview> {
        &self.shown.map
    }

    fn start(map: PreviewedMap, window: &mut Window, cx: &mut Context<Self>) -> Shown {
        let places = Arc::new(Places::beside(&map.path));
        // Read ahead, so that the first search finds it done.
        let read = places.clone();
        cx.background_spawn(async move {
            read.index();
        })
        .detach();
        let map_type = settings::current(cx).map_type;
        let view = cx.new(|cx| {
            let mut view = MapPreview::open(map.path, &map.left_out, cx);
            view.set_map_type(map_type, cx);
            view
        });
        window.focus(&view.read(cx).focus_handle(), cx);
        let list = cx.new(|cx| ListState::new(PlaceList::new(places.clone()), window, cx));
        Shown {
            profile: map.profile,
            _subscriptions: [
                // The zoom buttons follow the map.
                cx.observe(&view, |_, _, cx| cx.notify()),
                cx.observe(&list, |_, _, cx| cx.notify()),
                cx.subscribe_in(&list, window, |this, list, event, window, cx| {
                    if let ListEvent::Confirm(row) = event
                        && let Some(place) = list.read(cx).delegate().place(row.row).cloned()
                    {
                        this.go_to(place, window, cx);
                    }
                }),
            ],
            map: view,
            places,
            list,
        }
    }

    fn name_window(&self, window: &mut Window, cx: &App) {
        if self.place == Place::Window {
            window.set_window_title(&window_title(&self.shown.profile, cx));
        }
    }

    /// The query as it stands in the field.
    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    /// The text changed. The list searches by itself; an empty field takes the mark off the map.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.picking = Task::ready(());
        if self.query(cx).is_empty() {
            self.shown.map.update(cx, MapPreview::unmark);
        }
        cx.notify();
    }

    /// Enter with no row chosen: go to the best match, also when the list has not got that far.
    fn pick_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query(cx);
        if query.is_empty() {
            return;
        }
        let places = self.shown.places.clone();
        self.picking = cx.spawn_in(window, async move |this, cx| {
            let (query, answer) = cx
                .background_spawn(async move {
                    let answer = places.find(&query);
                    (query, answer)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let best = match &answer {
                    Answer::Found(places) => places.first().cloned(),
                    _ => None,
                };
                this.shown.list.update(cx, |list, cx| {
                    list.delegate_mut().answered(query, answer);
                    cx.notify();
                });
                if let Some(best) = best {
                    this.go_to(best, window, cx);
                }
            });
        });
    }

    fn go_to(&mut self, place: FoundPlace, window: &mut Window, cx: &mut Context<Self>) {
        let name = place.name();
        self.search
            .update(cx, |search, cx| search.set_value(name, window, cx));
        self.shown.map.update(cx, |map, cx| map.mark(place, cx));
        // The arrow keys move the map from here.
        window.focus(&self.shown.map.read(cx).focus_handle(), cx);
        cx.notify();
    }

    /// Draws the ground so from now on, also in the next preview.
    fn choose_type(&mut self, map_type: MapType, cx: &mut Context<Self>) {
        self.shown
            .map
            .update(cx, |map, cx| map.set_map_type(map_type, cx));
        let mut settings = settings::current(cx);
        if settings.map_type != map_type {
            settings.map_type = map_type;
            // If it cannot be written it lasts until the app closes.
            if let Err(error) = settings::change(settings, cx) {
                eprintln!("cabpilot: could not save the map type of the preview ({error})");
            }
        }
        cx.notify();
    }

    fn toggle_full_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.place == Place::Window {
            window.toggle_fullscreen();
            cx.notify();
        }
    }

    fn press(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "f" if modifiers.secondary(cx) && modifiers.number_of_modifiers() == 1 => {
                self.search.update(cx, |search, cx| {
                    search.focus(window, cx);
                });
            }
            "f11" if !modifiers.modified() => self.toggle_full_screen(window, cx),
            // One step out at a time: the field, the full screen, the preview.
            "escape" if self.search.focus_handle(cx).is_focused(window) => {
                window.focus(&self.shown.map.read(cx).focus_handle(), cx);
            }
            "escape" if self.place == Place::Page => cx.emit(PreviewEvent::Close),
            "escape" if window.is_fullscreen() => self.toggle_full_screen(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The search field, and under it what there is to say of a search without a result.
    fn search_field(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let query = self.query(cx);
        let list = self.shown.list.read(cx);
        let said = match list.delegate().answer_to(&query) {
            Some(Answer::Nothing) => Some(tr!(t, "preview_search_nothing")),
            Some(Answer::Unsearchable) => Some(tr!(t, "preview_search_unavailable")),
            Some(Answer::Found(_)) | None => None,
        };
        v_flex()
            .flex_1()
            .min_w_0()
            .max_w(rems(22.0))
            .gap_1()
            .child(
                div()
                    .occlude()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().popover)
                    .shadow_md()
                    .child(
                        Input::new(&self.search)
                            .id("preview-search")
                            .aria_label(tr!(t, "preview_search"))
                            .prefix(
                                Icon::new(IconName::Search).text_color(cx.theme().muted_foreground),
                            )
                            .cleanable(true)
                            .list(&self.shown.list),
                    ),
            )
            .when_some(said, |field, said| {
                field.child(
                    div()
                        .id("preview-search-status")
                        .role(Role::Status)
                        .test_support()
                        .aria_label(said.clone())
                        .occlude()
                        .px_3()
                        .py_2()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().popover)
                        .shadow_md()
                        .text_color(cx.theme().muted_foreground)
                        .child(said),
                )
            })
    }

    /// The types of the map. One that the map was built without is off, and says why.
    fn type_choice(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let map = self.shown.map.read(cx);
        let chosen = map.map_type();
        div()
            .id("preview-map-type")
            .role(Role::Group)
            .test_support()
            .aria_label(tr!(t, "map_type"))
            .flex_none()
            .occlude()
            .rounded(cx.theme().radius)
            .bg(cx.theme().popover)
            .shadow_md()
            .child(
                ButtonGroup::new("preview-map-types")
                    .children(MapType::ALL.map(|map_type| {
                        let (id, name) = match map_type {
                            MapType::Plain => ("preview-type-plain", tr!(t, "map_type_plain")),
                            MapType::Elevation => {
                                ("preview-type-elevation", tr!(t, "map_type_elevation"))
                            }
                            MapType::Terrain => {
                                ("preview-type-terrain", tr!(t, "map_type_terrain"))
                            }
                        };
                        Button::new(id)
                            .label(name)
                            .selected(map_type == chosen)
                            // The mere tint of a selected outline button is lost over a map.
                            .map(|button| {
                                if map_type == chosen {
                                    button.primary()
                                } else {
                                    button.outline()
                                }
                            })
                            .when(!map.has_type(map_type), |button| {
                                button.disabled(true).tooltip(match map_type {
                                    MapType::Terrain => tr!(t, "map_type_no_terrain"),
                                    _ => tr!(t, "map_type_no_elevation"),
                                })
                            })
                    }))
                    .on_click(cx.listener(|this, chosen: &Vec<usize>, _, cx| {
                        if let Some(map_type) = chosen.first().and_then(|at| MapType::ALL.get(*at))
                        {
                            this.choose_type(*map_type, cx);
                        }
                    })),
            )
    }

    /// Zoom, the whole map and the full screen: one narrow group in the corner. It blocks the mouse, so that
    /// pressing a button neither drags the map nor, twice over, zooms it.
    fn controls(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let (can_zoom_in, can_zoom_out) = self.shown.map.read(cx).can_zoom();
        let button = |id: &'static str, icon: Icon, name: SharedString| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .tooltip(name.clone())
                .accessibility_label(name)
        };
        let map = |change: fn(&mut MapPreview, &mut Context<MapPreview>)| {
            cx.listener(move |this: &mut Self, _, _, cx| this.shown.map.update(cx, change))
        };
        v_flex()
            .id("preview-controls")
            .absolute()
            .right_3()
            .bottom_3()
            .p_0p5()
            .gap_0p5()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow_md()
            .occlude()
            .child(
                button(
                    "preview-zoom-in",
                    IconName::Plus.into(),
                    tr!(t, "preview_zoom_in"),
                )
                .disabled(!can_zoom_in)
                .on_click(map(MapPreview::zoom_in)),
            )
            .child(
                button(
                    "preview-zoom-out",
                    IconName::Minus.into(),
                    tr!(t, "preview_zoom_out"),
                )
                .disabled(!can_zoom_out)
                .on_click(map(MapPreview::zoom_out)),
            )
            .child(div().h_px().mx_1().bg(cx.theme().border))
            .child(
                button(
                    "preview-fit",
                    IconName::Maximize.into(),
                    tr!(t, "preview_fit"),
                )
                .on_click(map(MapPreview::show_whole_map)),
            )
            .when(self.place == Place::Window, |group| {
                let (icon, name) = if window.is_fullscreen() {
                    (icons::shrink(), tr!(t, "preview_leave_full_screen"))
                } else {
                    (icons::expand(), tr!(t, "preview_full_screen"))
                };
                group.child(button("preview-full-screen", icon, name).on_click(
                    cx.listener(|this, _, window, cx| this.toggle_full_screen(window, cx)),
                ))
            })
    }
}

impl Render for PreviewScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = theme::is_dark(cx);
        if self.place == Place::Window && self.dark != Some(dark) {
            self.dark = Some(dark);
            title_bar::follow(window, dark);
        }
        let t = i18n::current(cx);
        let is_ready = self.shown.map.read(cx).is_ready();
        div()
            .id("map-preview-screen")
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_key_down(cx.listener(Self::press))
            .child(self.shown.map.clone())
            .child(
                h_flex()
                    .absolute()
                    .top_3()
                    .left_3()
                    .right_3()
                    .gap_3()
                    .items_start()
                    .justify_between()
                    .child(self.search_field(cx))
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_3()
                            .when(is_ready, |bar| bar.child(self.type_choice(cx)))
                            .when(self.place == Place::Page, |bar| {
                                bar.child(
                                    div().flex_none().occlude().child(
                                        Button::new("close-preview")
                                            .outline()
                                            .label(tr!(t, "preview_close"))
                                            .on_click(cx.listener(|_, _, _, cx| {
                                                cx.emit(PreviewEvent::Close);
                                            })),
                                    ),
                                )
                            }),
                    ),
            )
            .when(is_ready, |screen| screen.child(self.controls(window, cx)))
    }
}

fn window_title(profile: &str, cx: &App) -> SharedString {
    tr!(i18n::current(cx), "preview_title", profile = profile)
}

/// Opens a window with the preview of `map`.
pub fn open_window(
    map: PreviewedMap,
    cx: &mut App,
) -> Task<gpui_kit::Result<(AnyWindowHandle, Entity<PreviewScreen>)>> {
    let (mut width, mut height) = WINDOW_SIZE;
    if let Some(screen) = cx.primary_display() {
        let screen = screen.bounds().size;
        width = width.min(f32::from(screen.width) * SCREEN_SHARE);
        height = height.min(f32::from(screen.height) * SCREEN_SHARE);
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        ))),
        window_min_size: Some(size(px(WINDOW_MIN_SIZE.0), px(WINDOW_MIN_SIZE.1))),
        titlebar: Some(TitlebarOptions {
            title: Some(window_title(&map.profile, cx)),
            ..TitlebarOptions::default()
        }),
        // The same as the main window's, for its icon.
        app_id: cfg!(target_os = "linux").then(|| "cabpilot".to_owned()),
        ..WindowOptions::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| PreviewScreen::new(Place::Window, map, window, cx))
    })
}
