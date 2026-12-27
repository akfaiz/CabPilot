//! The Settings page: how the app looks on this PC, where each game is, and taking the plugin out of it.
//!
//! The settings in force are one global ([`settings::current`]); this view reads them, and changes and saves them on
//! a click. The folder picker and its checks are here too.

use std::path::PathBuf;

use companion_service::{AdminStatus, CommandError, Game, PluginState, UpdateState};
use gpui_kit::component::{
    ActiveTheme as _, IndexPath, WindowExt as _,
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
    App, Div, Entity, FocusHandle, FontWeight, PathPromptOptions, Role, ScrollHandle, SharedString,
    Subscription, TestSupportExt as _, Window, div, px,
};

use crate::i18n::{self, Language, tr};
use crate::model::ServiceModel;
use crate::settings::{
    self, CloseAction, FolderKind, GameFolder, RunningFolders, Settings, ThemePreference,
};
use crate::ui::card::card;
use crate::ui::confirm::{Question, confirm};
use crate::ui::feedback::inline_error;
use crate::ui::page::{page_title, scrollable_page, with_scrollbar};
use crate::ui::plugin::plugin_text;
use crate::ui::theme::{self, CONTENT_WIDTH};
use crate::ui::update::update_line;

/// Where the games' cards start on the page: after the title, the appearance, the closing and the two switches.
const FIRST_GAME_CARD: usize = 5;

pub struct SettingsPage {
    model: Entity<ServiceModel>,
    _status: Subscription,
    /// What came of the last confirmed click to remove a plugin, and from which game, until the next one.
    removal: Option<(Game, Result<(), CommandError>)>,
    /// Why the last change of the button box switch was not kept.
    button_box_error: Option<CommandError>,
    /// The same of the switch for the checkpoints of the game.
    checkpoints_error: Option<CommandError>,
    /// The same of the switch for looking for a newer version.
    update_error: Option<CommandError>,
    /// Each game's Remove button, to scroll to the one that gets the keyboard.
    remove_focus: [FocusHandle; 2],
    _reveal_remove: [Subscription; 2],
    scroll: ScrollHandle,
    language_select: Entity<SelectState<SearchableVec<Language>>>,
    _language_selection: Subscription,
    /// The choose and reset buttons of each game folder, to scroll to the one that gets the keyboard.
    folder_focus: [FocusHandle; 8],
    _reveal: [Subscription; 8],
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

/// Words that explain a setting: quieter and smaller than its name, as large as its choices.
fn note(cx: &App) -> Div {
    div().text_sm().text_color(cx.theme().muted_foreground)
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
        let folder_focus = std::array::from_fn(|_| cx.focus_handle());
        let reveal = std::array::from_fn(|index| {
            cx.on_focus(&folder_focus[index], window, move |page, _, cx| {
                // A card per game, of two folders with two buttons each.
                page.scroll.scroll_to_item(FIRST_GAME_CARD + index / 4);
                cx.notify();
            })
        });
        let remove_focus = std::array::from_fn(|_| cx.focus_handle());
        let reveal_remove = std::array::from_fn(|index| {
            cx.on_focus(&remove_focus[index], window, move |page, _, cx| {
                page.scroll.scroll_to_item(FIRST_GAME_CARD + index);
                cx.notify();
            })
        });
        Self {
            model,
            _status: status,
            removal: None,
            button_box_error: None,
            checkpoints_error: None,
            update_error: None,
            remove_focus,
            _reveal_remove: reveal_remove,
            scroll: ScrollHandle::new(),
            language_select,
            _language_selection: language_selection,
            folder_focus,
            _reveal: reveal,
        }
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
        self.removal = Some((game, result));
        cx.notify();
    }

    /// Whether the game has the plugin, and the button that takes it out, which asks first. Installing is a step
    /// of the Overview.
    fn plugin_row(
        &self,
        status: &AdminStatus,
        game: Game,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let plugin = status.plugins.get(game);
        let result = self
            .removal
            .as_ref()
            .filter(|(of, _)| *of == game)
            .map(|(_, result)| result);
        let removed = plugin == PluginState::NotInstalled && matches!(result, Some(Ok(())));
        let state = if removed {
            tr!(t, "plugin_removed_detail", game = game.name())
        } else {
            plugin_text(game.name(), plugin, t).0
        };
        let (status_id, error_id, remove_id, focus) = match game {
            Game::Ets2 => (
                "plugin-ets2",
                "plugin-error-ets2",
                "remove-plugin-ets2",
                &self.remove_focus[0],
            ),
            Game::Ats => (
                "plugin-ats",
                "plugin-error-ats",
                "remove-plugin-ats",
                &self.remove_focus[1],
            ),
        };
        let installed = matches!(plugin, PluginState::Current | PluginState::Outdated);
        v_flex()
            .gap_1()
            .child(div().child(tr!(t, "plugin_card_title")))
            .child(
                note(cx)
                    .id(status_id)
                    .role(Role::Status)
                    .test_support()
                    .aria_label(state.clone())
                    .child(state),
            )
            .children(
                result
                    .and_then(|result| result.as_ref().err())
                    .map(|error| inline_error(error_id, t.command_error(error), cx)),
            )
            .when(installed, |row| {
                row.child(
                    h_flex().pt_1().child(
                        Button::new(remove_id)
                            .track_focus(focus)
                            .outline()
                            .label(tr!(t, "plugin_remove"))
                            .on_click(cx.listener(move |page, _, window, cx| {
                                page.ask_to_remove(game, window, cx);
                            })),
                    ),
                )
            })
            .into_any_element()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let settings = settings::current(cx);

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

        let appearance = card(cx)
            .gap_5()
            .max_w(px(CONTENT_WIDTH))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!(t, "appearance_heading")),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(div().child(tr!(t, "theme_label")))
                    .child(note(cx).child(tr!(t, crate::i18n::system_key("theme_note"))))
                    .child(div().pt_2().child(theme_choices)),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(div().child(tr!(t, "language_label")))
                    .child(
                        div().w_full().max_w(px(240.)).child(
                            Select::new(&self.language_select)
                                .id("settings-language")
                                .accessibility_label(tr!(t, "language_label"))
                                .w_full(),
                        ),
                    ),
            );

        let status = self.model.read(cx).status();
        let games = Game::ALL.map(|game| {
            // The service reads the folders at start only, so a change waits for one.
            let restart_due = cx
                .try_global::<RunningFolders>()
                .is_some_and(|running| running.differ(&settings, game));
            let rows = GameFolder::ALL
                .into_iter()
                .enumerate()
                .filter(|(_, folder)| folder.game == game)
                .map(|(index, folder)| {
                    let (id, heading, automatic) = match folder.kind {
                        FolderKind::Installation => (
                            "install",
                            tr!(t, "game_install_heading"),
                            tr!(t, "game_install_automatic"),
                        ),
                        FolderKind::UserData => (
                            "user-dir",
                            tr!(t, "game_user_dir_heading"),
                            tr!(t, crate::i18n::system_key("game_user_dir_automatic")),
                        ),
                    };
                    let id = format!("{}-{id}", game.code());
                    let path = folder.path(&settings);
                    v_flex()
                        .gap_1()
                        .child(div().child(heading))
                        .child(note(cx).child(
                            path.as_ref().map_or_else(
                                || automatic,
                                |path| path.display().to_string().into(),
                            ),
                        ))
                        .child(
                            h_flex()
                                .pt_1()
                                .gap_2()
                                .flex_wrap()
                                .child(
                                    Button::new(format!("choose-{id}"))
                                        .track_focus(&self.folder_focus[index * 2])
                                        .outline()
                                        .label(tr!(t, "game_dir_choose"))
                                        .on_click(cx.listener(move |page, _, window, cx| {
                                            page.choose_game_folder(folder, window, cx);
                                        })),
                                )
                                .when(path.is_some(), |row| {
                                    row.child(
                                        Button::new(format!("reset-{id}"))
                                            .track_focus(&self.folder_focus[index * 2 + 1])
                                            .outline()
                                            .label(tr!(t, "game_dir_reset"))
                                            .on_click(cx.listener(move |page, _, window, cx| {
                                                page.set_game_folder(folder, None, window, cx);
                                            })),
                                    )
                                }),
                        )
                });
            card(cx)
                .gap_5()
                .max_w(px(CONTENT_WIDTH))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(game.name()))
                .children(rows.collect::<Vec<_>>())
                .when(restart_due, |card| {
                    card.child(div().child(tr!(t, "game_dir_restart"))).child(
                        h_flex().child(
                            Button::new(format!("restart-app-{}", game.code()))
                                .primary()
                                .label(tr!(t, "restart_button"))
                                .on_click(|_, _, _| crate::platform::request_restart()),
                        ),
                    )
                })
                .child(self.plugin_row(&status, game, cx))
        });

        let button_box = card(cx)
            .max_w(px(CONTENT_WIDTH))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!(t, "button_box_heading")),
            )
            .child(note(cx).child(tr!(t, "button_box_note")))
            .child(
                Switch::new("button-box")
                    .checked(status.button_box)
                    .label(tr!(t, "button_box_label"))
                    .on_change(cx.listener(|page, &on: &bool, _, cx| {
                        page.set_button_box(on, cx);
                    })),
            )
            .children(
                self.button_box_error
                    .as_ref()
                    .map(|error| inline_error("button-box-error", t.command_error(error), cx)),
            );

        let checkpoints =
            card(cx)
                .max_w(px(CONTENT_WIDTH))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr!(t, "checkpoints_heading")),
                )
                .child(note(cx).child(tr!(t, "checkpoints_note")))
                .child(
                    Switch::new("game-checkpoints")
                        .checked(status.game_checkpoints)
                        .label(tr!(t, "checkpoints_label"))
                        .on_change(cx.listener(|page, &on: &bool, _, cx| {
                            page.set_checkpoints(on, cx);
                        })),
                )
                .children(self.checkpoints_error.as_ref().map(|error| {
                    inline_error("game-checkpoints-error", t.command_error(error), cx)
                }));

        let close_choices = RadioGroup::vertical("close-choices")
            .selected_index(
                CloseAction::ALL
                    .iter()
                    .position(|&choice| choice == settings.close),
            )
            .children(CloseAction::ALL.map(|choice| {
                let label = match choice {
                    CloseAction::Ask => tr!(t, "close_ask"),
                    CloseAction::Tray => tr!(t, "close_tray"),
                    CloseAction::Quit => tr!(t, "close_quit"),
                };
                Radio::new(format!("close-{}", choice.key())).label(label)
            }))
            .on_change(cx.listener(|page, &index: &usize, window, cx| {
                page.set_close_action(CloseAction::ALL[index], window, cx);
            }));

        let closing = card(cx)
            .max_w(px(CONTENT_WIDTH))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!(t, "close_heading")),
            )
            .child(note(cx).child(tr!(t, "close_note")))
            .child(close_choices);

        let updates = card(cx)
            .max_w(px(CONTENT_WIDTH))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!(t, "update_heading")),
            )
            .when(status.update.state != UpdateState::Unsupported, |card| {
                card.child(note(cx).child(tr!(t, "update_note"))).child(
                    Switch::new("update-check")
                        .checked(status.update.automatic)
                        .label(tr!(t, "update_label"))
                        .on_change(cx.listener(|page, &on: &bool, _, cx| {
                            page.set_update_check(on, cx);
                        })),
                )
            })
            .children(
                self.update_error
                    .as_ref()
                    .map(|error| inline_error("update-check-error", t.command_error(error), cx)),
            )
            .child(update_line(&self.model, &status, cx));

        let about = card(cx)
            .max_w(px(CONTENT_WIDTH))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!(t, "about_heading")),
            )
            .child(note(cx).child(tr!(t, "version_line", version = env!("CARGO_PKG_VERSION"))));

        let page = scrollable_page("settings")
            .track_scroll(&self.scroll)
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .pb_3()
                    .child(page_title(tr!(t, "settings_title")))
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(tr!(t, "settings_subtitle")),
                    ),
            )
            // What is changed more often comes first; the folders are found by themselves on most PCs.
            .child(appearance)
            .child(closing)
            .child(button_box)
            .child(checkpoints)
            .children(games)
            .child(updates)
            .child(about);
        with_scrollbar(page, &self.scroll)
    }
}
