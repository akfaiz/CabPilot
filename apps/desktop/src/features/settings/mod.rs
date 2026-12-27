//! The Settings page: how the app behaves on this PC, what paired devices may do, each game's folders and plugin, and the
//! version of the app.
//!
//! The settings in force are one global ([`settings::current`]); this view reads them, and changes and saves them on
//! a click. The folder picker and its checks are here too.

use std::path::PathBuf;

use companion_service::{AdminStatus, CommandError, FoundFolders, Game, PluginState, UpdateState};
use gpui_kit::component::{
    IndexPath, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::Notification,
    radio::{Radio, RadioGroup},
    searchable_list::{SearchableListItem, SearchableVec},
    select::{Select, SelectEvent, SelectState},
    switch::Switch,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Entity, FocusHandle, PathPromptOptions, Role, ScrollHandle, SharedString,
    Subscription, TestSupportExt as _, Window, div,
};

use crate::i18n::{self, Language, tr};
use crate::model::ServiceModel;
use crate::settings::{
    self, CloseAction, FolderKind, GameFolder, RunningFolders, Settings, ThemePreference,
};
use crate::ui::confirm::{Question, confirm};
use crate::ui::feedback::inline_error;
use crate::ui::page::{page_title, scrollable_page, with_scrollbar};
use crate::ui::plugin::plugin_text;
use crate::ui::setting::{note, row, section};
use crate::ui::theme;
use crate::ui::update::{self, update_line, version_row};

/// Where the program's source is.
const SOURCE_CODE: &str = "https://github.com/akfaiz/CabPilot";

/// The cards of the page in their order, each with the place it has among the page's children: the title comes first.
#[derive(Clone, Copy)]
enum Section {
    General = 1,
    Devices,
    Ets2,
    Ats,
    About,
}

impl Section {
    const ALL: [Self; 5] = [
        Self::General,
        Self::Devices,
        Self::Ets2,
        Self::Ats,
        Self::About,
    ];
}

/// A choice for closing the window, in the words of one language.
#[derive(Clone)]
struct CloseChoice {
    action: CloseAction,
    name: SharedString,
}

impl CloseChoice {
    fn all(t: Language) -> Vec<Self> {
        CloseAction::ALL
            .map(|action| Self {
                action,
                name: match action {
                    CloseAction::Ask => tr!(t, "close_ask"),
                    CloseAction::Tray => tr!(t, "close_tray"),
                    CloseAction::Quit => tr!(t, "close_quit"),
                },
            })
            .to_vec()
    }
}

impl SearchableListItem for CloseChoice {
    type Value = CloseAction;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &CloseAction {
        &self.action
    }
}

/// What was last asked of a game's plugin here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PluginAction {
    Install,
    Remove,
}

pub struct SettingsPage {
    model: Entity<ServiceModel>,
    _status: Subscription,
    /// What came of the last click to install a plugin or remove it, and for which game, until the next one.
    plugin_result: Option<(Game, PluginAction, Result<(), CommandError>)>,
    /// Why the last change of the button box switch was not kept.
    button_box_error: Option<CommandError>,
    /// The same of the switch for the checkpoints of the game.
    checkpoints_error: Option<CommandError>,
    /// The same of the switch for looking for a newer version.
    update_error: Option<CommandError>,
    scroll: ScrollHandle,
    /// Each card, in [`Section::ALL`] order, to scroll to the one that gets the keyboard.
    section_focus: [FocusHandle; 5],
    _reveal: [Subscription; 5],
    language_select: Entity<SelectState<SearchableVec<Language>>>,
    _language_selection: Subscription,
    close_select: Entity<SelectState<SearchableVec<CloseChoice>>>,
    _close_selection: Subscription,
    _settings: Subscription,
}

impl SearchableListItem for Language {
    type Value = Self;

    fn title(&self) -> SharedString {
        self.name()
    }

    fn value(&self) -> &Self {
        self
    }
}

impl std::fmt::Debug for SettingsPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsPage").finish_non_exhaustive()
    }
}

fn theme_name(choice: ThemePreference, t: Language) -> SharedString {
    match choice {
        ThemePreference::System => tr!(t, "theme_system"),
        ThemePreference::Light => tr!(t, "theme_light"),
        ThemePreference::Dark => tr!(t, "theme_dark"),
    }
}

impl SettingsPage {
    pub fn new(model: Entity<ServiceModel>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = cx.observe(&model, |_, _, cx| cx.notify());
        let language = settings::current(cx).language;
        let selected = Language::ALL
            .iter()
            .position(|&choice| choice == language)
            .map(IndexPath::new);
        let language_select = cx.new(|cx| {
            SelectState::new(SearchableVec::new(Language::ALL), selected, window, cx)
                .searchable(false)
        });
        let language_selection =
            cx.subscribe_in(&language_select, window, |page, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(language)) = event {
                    page.set_language(*language, window, cx);
                }
            });
        let settings = settings::current(cx);
        let close_select = cx.new(|cx| {
            let selected = Self::close_index(settings.close);
            let choices = SearchableVec::new(CloseChoice::all(settings.language));
            SelectState::new(choices, selected, window, cx).searchable(false)
        });
        let close_selection =
            cx.subscribe_in(&close_select, window, |page, _, event, window, cx| {
                if let SelectEvent::Confirm(Some(close)) = event {
                    page.set_close_action(*close, window, cx);
                }
            });
        // The question at closing can keep the choice too, and another language has other words for it.
        let settings = cx.observe_global_in::<Settings>(window, |page, window, cx| {
            let settings = settings::current(cx);
            page.close_select.update(cx, |select, cx| {
                let choices = SearchableVec::new(CloseChoice::all(settings.language));
                select.set_items(choices, window, cx);
                select.set_selected_index(Self::close_index(settings.close), window, cx);
            });
        });
        let section_focus = std::array::from_fn(|_| cx.focus_handle());
        let reveal = Section::ALL.map(|section| {
            let focus = &section_focus[section as usize - 1];
            cx.on_focus_in(focus, window, move |page, window, cx| {
                // Under the pointer the page must not move: the click would miss.
                if window.last_input_was_keyboard() {
                    page.scroll.scroll_to_item(section as usize);
                    cx.notify();
                }
            })
        });
        Self {
            model,
            _status: status,
            plugin_result: None,
            button_box_error: None,
            checkpoints_error: None,
            update_error: None,
            scroll: ScrollHandle::new(),
            section_focus,
            _reveal: reveal,
            language_select,
            _language_selection: language_selection,
            close_select,
            _close_selection: close_selection,
            _settings: settings,
        }
    }

    /// Bring the card of `game` into view.
    pub fn show_game(&self, game: Game, cx: &mut Context<Self>) {
        let section = match game {
            Game::Ets2 => Section::Ets2,
            Game::Ats => Section::Ats,
        };
        self.scroll.scroll_to_top_of_item(section as usize);
        cx.notify();
    }

    fn close_index(close: CloseAction) -> Option<IndexPath> {
        CloseAction::ALL
            .iter()
            .position(|&choice| choice == close)
            .map(IndexPath::new)
    }

    /// Paint the app in the chosen theme and keep the choice.
    pub fn set_theme(
        &mut self,
        preference: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut settings = settings::current(cx);
        settings.theme = preference;
        theme::set(preference, Some(window), cx);
        Self::keep(settings, window, cx);
    }

    fn set_close_action(
        &mut self,
        close: CloseAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut settings = settings::current(cx);
        if settings.close == close {
            return;
        }
        settings.close = close;
        Self::keep(settings, window, cx);
    }

    /// Show every view in the chosen language and keep the choice.
    fn set_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        let mut settings = settings::current(cx);
        if settings.language == language {
            return;
        }
        settings.language = language;
        i18n::set_language(language, cx);
        Self::keep(settings, window, cx);
    }

    fn keep(settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        if settings::change(settings, cx).is_err() {
            let text = tr!(i18n::current(cx), "settings_save_failed");
            window.push_notification(Notification::warning(text), cx);
        }
        // The whole window reads the theme and the language.
        window.refresh();
        cx.notify();
    }

    fn choose_game_folder(
        &mut self,
        folder: GameFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = i18n::current(cx);
        let heading = match folder.kind {
            FolderKind::Installation => tr!(t, "game_install_heading"),
            FolderKind::UserData => tr!(t, "game_user_dir_heading"),
        };
        let prompt = SharedString::from(format!("{}: {heading}", folder.game.name()));
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = selected.await;
            let _ = this.update_in(cx, |page, window, cx| {
                let t = i18n::current(cx);
                match result {
                    Ok(Ok(Some(paths))) => {
                        let Some(path) = paths.into_iter().next() else {
                            return;
                        };
                        let invalid = match folder.kind {
                            FolderKind::Installation => {
                                (!companion_service::paths::is_game_dir(folder.game, &path))
                                    .then_some(tr!(
                                        t,
                                        "game_install_invalid",
                                        game = folder.game.name(),
                                        exe = folder.game.executable()
                                    ))
                            }
                            FolderKind::UserData => (!path.is_absolute() || !path.is_dir())
                                .then_some(tr!(
                                    t,
                                    "game_user_dir_invalid",
                                    game = folder.game.name()
                                )),
                        };
                        if let Some(message) = invalid {
                            window.push_notification(Notification::warning(message), cx);
                        } else {
                            page.set_game_folder(folder, Some(path), window, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => window.push_notification(
                        Notification::warning(tr!(t, "game_dir_picker_failed")),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// A folder takes effect at the next start, so the change is kept only once it is saved.
    fn set_game_folder(
        &mut self,
        folder: GameFolder,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut settings = settings::current(cx);
        if folder.path(&settings) == &path {
            return;
        }
        folder.set(&mut settings, path);
        let t = i18n::current(cx);
        if let Err(error) = settings::store(&settings, cx) {
            eprintln!("cabpilot: could not save game folder setting ({error})");
            window.push_notification(Notification::warning(tr!(t, "game_dir_save_failed")), cx);
            return;
        }
        cx.set_global(settings);
        window.push_notification(Notification::info(tr!(t, "game_dir_restart")), cx);
        cx.notify();
    }

    fn set_button_box(&mut self, on: bool, cx: &mut Context<Self>) {
        self.button_box_error = self.model.read(cx).api().set_button_box(on).err();
        self.model.update(cx, |model, cx| model.refresh(cx));
        cx.notify();
    }

    fn set_checkpoints(&mut self, on: bool, cx: &mut Context<Self>) {
        self.checkpoints_error = self.model.read(cx).api().set_game_checkpoints(on).err();
        self.model.update(cx, |model, cx| model.refresh(cx));
        cx.notify();
    }

    fn set_update_check(&mut self, on: bool, cx: &mut Context<Self>) {
        self.update_error = self.model.read(cx).api().set_update_check(on).err();
        self.model.update(cx, |model, cx| model.refresh(cx));
        cx.notify();
    }

    fn ask_to_remove(&mut self, game: Game, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        confirm(
            window,
            cx,
            move |t| Question {
                title: tr!(t, "plugin_remove_title", game = game.name()),
                description: tr!(t, "plugin_remove_description", game = game.name()),
                action: tr!(t, "plugin_remove"),
            },
            move |_, cx| {
                let _ = page.update(cx, |page, cx| page.remove_plugin(game, cx));
            },
        );
    }

    fn remove_plugin(&mut self, game: Game, cx: &mut Context<Self>) {
        let result = self.model.read(cx).api().remove_plugin(game);
        self.plugin_result = Some((game, PluginAction::Remove, result));
        self.model.update(cx, ServiceModel::refresh);
        cx.notify();
    }

    fn install_plugin(&mut self, game: Game, cx: &mut Context<Self>) {
        let result = self.model.read(cx).api().install_plugin(game);
        self.plugin_result = Some((game, PluginAction::Install, result));
        self.model.update(cx, ServiceModel::refresh);
        cx.notify();
    }

    /// Whether the game has the plugin, and the buttons that put it there and take it out. Removing asks first.
    fn plugin_row(&self, status: &AdminStatus, game: Game, cx: &mut Context<Self>) -> AnyElement {
        let t = i18n::current(cx);
        let plugin = status.plugins.get(game);
        let (headline, _, install) = plugin_text(game.name(), plugin, t);
        let result = self
            .plugin_result
            .as_ref()
            .filter(|(of, ..)| *of == game)
            .map(|(_, action, result)| (*action, result));
        let state = match (plugin, result) {
            (PluginState::NotInstalled, Some((PluginAction::Remove, Ok(())))) => {
                tr!(t, "plugin_removed_detail", game = game.name())
            }
            (PluginState::Current, Some((PluginAction::Install, Ok(())))) => {
                tr!(t, "plugin_installed_now_detail", game = game.name())
            }
            _ => headline,
        };
        let (status_id, error_id, install_id, remove_id) = match game {
            Game::Ets2 => (
                "plugin-ets2",
                "plugin-error-ets2",
                "install-plugin-ets2",
                "remove-plugin-ets2",
            ),
            Game::Ats => (
                "plugin-ats",
                "plugin-error-ats",
                "install-plugin-ats",
                "remove-plugin-ats",
            ),
        };
        let installed = matches!(plugin, PluginState::Current | PluginState::Outdated);
        let words = note(cx)
            .id(status_id)
            .role(Role::Status)
            .test_support()
            .aria_label(state.clone())
            .child(state);
        let buttons = h_flex()
            .gap_2()
            .flex_wrap()
            .children(install.map(|label| {
                Button::new(install_id)
                    .outline()
                    .label(label)
                    .on_click(cx.listener(move |page, _, _, cx| page.install_plugin(game, cx)))
            }))
            .when(installed, |buttons| {
                buttons.child(
                    Button::new(remove_id)
                        .outline()
                        .label(tr!(t, "plugin_remove_ask"))
                        .on_click(cx.listener(move |page, _, window, cx| {
                            page.ask_to_remove(game, window, cx);
                        })),
                )
            });
        v_flex()
            .gap_2()
            .child(row(
                tr!(t, "plugin_card_title"),
                Some(words.into_any_element()),
                Some(buttons.into_any_element()),
            ))
            .children(
                result
                    .and_then(|(_, result)| result.as_ref().err())
                    .map(|error| inline_error(error_id, t.command_error(error), cx)),
            )
            .into_any_element()
    }

    /// One folder of a game: the one in use, and the buttons that choose another.
    fn folder_row(
        &self,
        status: &AdminStatus,
        settings: &Settings,
        folder: GameFolder,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = i18n::current(cx);
        let game = folder.game;
        // The service reads the folders at start only: until then it tells of the one before.
        let waiting = cx
            .try_global::<RunningFolders>()
            .is_some_and(|running| running.folder_differs(settings, folder));
        let looked = !waiting && status.plugins.get(game) != PluginState::Unknown;
        let FoundFolders {
            installation,
            user_data,
        } = status.folders(game);
        let (kind, title, found, looking, missing) = match folder.kind {
            FolderKind::Installation => (
                "install",
                tr!(t, "game_install_heading"),
                installation,
                tr!(t, "game_install_automatic"),
                tr!(t, "game_install_missing"),
            ),
            FolderKind::UserData => (
                "user-dir",
                tr!(t, "game_user_dir_heading"),
                user_data,
                tr!(t, crate::i18n::system_key("game_user_dir_automatic")),
                tr!(t, crate::i18n::system_key("game_user_dir_missing")),
            ),
        };
        let id = format!("{}-{kind}", game.code());
        let chosen = folder.path(settings);
        let place: SharedString = match (chosen, found) {
            (Some(path), _) => path.display().to_string().into(),
            (None, _) if !looked => looking,
            (None, Some(path)) => tr!(t, "game_dir_found", path = path.display()),
            (None, None) => missing,
        };
        let named = |action: &str| format!("{}, {title}: {action}", game.name());
        let choose = tr!(t, "game_dir_choose");
        let reset = tr!(t, "game_dir_reset");
        let buttons = h_flex()
            .gap_2()
            .flex_wrap()
            .when(chosen.is_some(), |buttons| {
                buttons.child(
                    Button::new(format!("reset-{id}"))
                        .outline()
                        .accessibility_label(named(&reset))
                        .label(reset)
                        .on_click(cx.listener(move |page, _, window, cx| {
                            page.set_game_folder(folder, None, window, cx);
                        })),
                )
            })
            .child(
                Button::new(format!("choose-{id}"))
                    .outline()
                    .accessibility_label(named(&choose))
                    .label(choose)
                    .on_click(cx.listener(move |page, _, window, cx| {
                        page.choose_game_folder(folder, window, cx);
                    })),
            );
        let place = note(cx)
            .id(SharedString::from(format!("folder-{id}")))
            .test_support()
            .aria_label(place.clone())
            .child(place);
        row(
            title,
            Some(place.into_any_element()),
            Some(buttons.into_any_element()),
        )
        .into_any_element()
    }

    fn general(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = i18n::current(cx);
        let theme_choices = RadioGroup::horizontal("theme-choices")
            .selected_index(
                ThemePreference::ALL
                    .iter()
                    .position(|&choice| choice == settings.theme),
            )
            .children(ThemePreference::ALL.map(|choice| {
                Radio::new(format!("theme-{}", choice.key())).label(theme_name(choice, t))
            }))
            .on_change(cx.listener(|page, &index: &usize, window, cx| {
                page.set_theme(ThemePreference::ALL[index], window, cx);
            }));
        let language = Select::new(&self.language_select)
            .id("settings-language")
            .accessibility_label(tr!(t, "language_label"))
            .w_full();
        let close = Select::new(&self.close_select)
            .id("settings-close")
            .accessibility_label(tr!(t, "close_heading"))
            .w_full();
        let theme_note = tr!(t, crate::i18n::system_key("theme_note"));
        vec![
            row(
                tr!(t, "theme_label"),
                Some(note(cx).child(theme_note).into_any_element()),
                Some(theme_choices.into_any_element()),
            )
            .into_any_element(),
            row(
                tr!(t, "language_label"),
                None,
                Some(div().w_56().child(language).into_any_element()),
            )
            .into_any_element(),
            row(
                tr!(t, "close_heading"),
                Some(note(cx).child(tr!(t, "close_note")).into_any_element()),
                Some(div().w_56().child(close).into_any_element()),
            )
            .into_any_element(),
        ]
    }

    fn devices(&self, status: &AdminStatus, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = i18n::current(cx);
        vec![
            Self::switch_row(
                ("button-box", "button-box-error"),
                tr!(t, "button_box_heading"),
                tr!(t, "button_box_note"),
                status.button_box,
                self.button_box_error.as_ref(),
                Self::set_button_box,
                cx,
            ),
            Self::switch_row(
                ("game-checkpoints", "game-checkpoints-error"),
                tr!(t, "checkpoints_heading"),
                tr!(t, "checkpoints_note"),
                status.game_checkpoints,
                self.checkpoints_error.as_ref(),
                Self::set_checkpoints,
                cx,
            ),
        ]
    }

    /// A setting that is on or off, and why it was not kept if so.
    fn switch_row(
        (id, error_id): (&'static str, &'static str),
        title: SharedString,
        words: SharedString,
        on: bool,
        error: Option<&CommandError>,
        set: fn(&mut Self, bool, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = i18n::current(cx);
        let switch = Switch::new(id)
            .checked(on)
            .accessibility_label(title.clone())
            .on_change(cx.listener(move |page, &on: &bool, _, cx| set(page, on, cx)));
        v_flex()
            .gap_2()
            .child(row(
                title,
                Some(note(cx).child(words).into_any_element()),
                Some(switch.into_any_element()),
            ))
            .children(error.map(|error| inline_error(error_id, t.command_error(error), cx)))
            .into_any_element()
    }

    fn game(
        &self,
        status: &AdminStatus,
        settings: &Settings,
        game: Game,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = i18n::current(cx);
        let mut rows: Vec<_> = GameFolder::ALL
            .into_iter()
            .filter(|folder| folder.game == game)
            .map(|folder| self.folder_row(status, settings, folder, cx))
            .collect();
        let restart_due = cx
            .try_global::<RunningFolders>()
            .is_some_and(|running| running.differ(settings, game));
        if restart_due {
            let restart = Button::new(format!("restart-app-{}", game.code()))
                .primary()
                .label(tr!(t, "restart_button"))
                .on_click(|_, _, _| crate::platform::request_restart());
            rows.push(
                row(
                    tr!(t, "game_dir_restart"),
                    None,
                    Some(restart.into_any_element()),
                )
                .into_any_element(),
            );
        }
        rows.push(self.plugin_row(status, game, cx));
        rows
    }

    fn about(&self, status: &AdminStatus, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = i18n::current(cx);
        let mut rows = vec![version_row(&self.model, status, cx).into_any_element()];
        if update::concerns(&status.update.state) {
            rows.push(update_line(&self.model, status, cx).into_any_element());
        }
        if status.update.state != UpdateState::Unsupported {
            rows.push(Self::switch_row(
                ("update-check", "update-check-error"),
                tr!(t, "update_label"),
                tr!(t, "update_note"),
                status.update.automatic,
                self.update_error.as_ref(),
                Self::set_update_check,
                cx,
            ));
        }
        let open = Button::new("open-source-code")
            .outline()
            .label(tr!(t, "source_open"))
            .on_click(|_, _, cx| cx.open_url(SOURCE_CODE));
        rows.push(
            row(
                tr!(t, "source_heading"),
                Some(note(cx).child(tr!(t, "source_note")).into_any_element()),
                Some(open.into_any_element()),
            )
            .into_any_element(),
        );
        rows
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let settings = settings::current(cx);
        let status = self.model.read(cx).status();
        // What is changed more often comes first; the folders are found by themselves on most PCs.
        let sections = Section::ALL.map(|kind| {
            let (heading, rows) = match kind {
                Section::General => (tr!(t, "general_heading"), self.general(&settings, cx)),
                Section::Devices => (tr!(t, "paired_heading"), self.devices(&status, cx)),
                Section::Ets2 => (
                    Game::Ets2.name().into(),
                    self.game(&status, &settings, Game::Ets2, cx),
                ),
                Section::Ats => (
                    Game::Ats.name().into(),
                    self.game(&status, &settings, Game::Ats, cx),
                ),
                Section::About => (tr!(t, "about_heading"), self.about(&status, cx)),
            };
            section(heading, rows, cx).track_focus(&self.section_focus[kind as usize - 1])
        });
        let page = scrollable_page("settings")
            .track_scroll(&self.scroll)
            .gap_3()
            .child(div().pb_1().child(page_title(tr!(t, "settings_title"))))
            .children(sections);
        with_scrollbar(page, &self.scroll)
    }
}
