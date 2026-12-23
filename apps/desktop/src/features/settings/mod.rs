//! The Settings page: how the app looks on this PC and where the game is.
//!
//! The settings in force are one global ([`settings::current`]); this view reads them, and changes and saves them on
//! a click. The folder picker and its checks are here too.

use std::path::PathBuf;

use companion_service::Game;
use gpui_kit::component::{
    ActiveTheme as _, IndexPath, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::Notification,
    searchable_list::{SearchableListItem, SearchableVec},
    select::{Select, SelectEvent, SelectState},
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Entity, FocusHandle, FontWeight, PathPromptOptions, Role, ScrollHandle, SharedString,
    Subscription, TestSupportExt as _, Window, div, px,
};

use crate::i18n::{self, Language, tr};
use crate::settings::{
    self, CloseAction, FolderKind, GameFolder, RunningFolders, Settings, ThemePreference,
};
use crate::ui::card::card;
use crate::ui::page::{page_title, scrollable_page};
use crate::ui::theme::{self, CONTENT_WIDTH, colour, palette};

pub struct SettingsPage {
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

fn theme_name(choice: ThemePreference, t: Language) -> SharedString {
    match choice {
        ThemePreference::System => tr!(t, "theme_system"),
        ThemePreference::Light => tr!(t, "theme_light"),
        ThemePreference::Dark => tr!(t, "theme_dark"),
    }
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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
                // The game folder cards, one per game of two folders with two buttons each, follow the title and
                // appearance controls.
                page.scroll.scroll_to_item(2 + index / 4);
                cx.notify();
            })
        });
        Self {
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
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let colors = palette(cx);
        let settings = settings::current(cx);

        let theme_choices = h_flex()
            .id("theme-choices")
            .role(Role::RadioGroup)
            .test_support()
            .aria_label(tr!(t, "theme_label"))
            .gap_2()
            .children(ThemePreference::ALL.map(|choice| {
                let chosen = settings.theme == choice;
                let button = Button::new(format!("theme-{}", choice.key()))
                    .label(theme_name(choice, t))
                    .on_click(
                        cx.listener(move |page, _, window, cx| page.set_theme(choice, window, cx)),
                    );
                if chosen {
                    button.primary()
                } else {
                    button.outline()
                }
            }));

        let appearance = card(cx)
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
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(tr!(t, "theme_note")),
                    )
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

        // The service reads the folders at start only, so a change waits for one.
        let restart_due = cx
            .try_global::<RunningFolders>()
            .is_some_and(|running| *running != RunningFolders::of(&settings));

        let game_folders = Game::ALL.map(|game| {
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
                            tr!(t, "game_user_dir_automatic"),
                        ),
                    };
                    let id = format!("{}-{id}", game.code());
                    let path = folder.path(&settings);
                    v_flex()
                        .gap_1()
                        .child(div().child(heading))
                        .child(div().text_color(colour(colors.quiet)).child(
                            path.as_ref().map_or_else(
                                || automatic,
                                |path| path.display().to_string().into(),
                            ),
                        ))
                        .child(
                            h_flex()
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
                                            .ghost()
                                            .label(tr!(t, "game_dir_reset"))
                                            .on_click(cx.listener(move |page, _, window, cx| {
                                                page.set_game_folder(folder, None, window, cx);
                                            })),
                                    )
                                }),
                        )
                });
            card(cx)
                .max_w(px(CONTENT_WIDTH))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(tr!(
                    t,
                    "game_dirs_heading",
                    game = game.name()
                )))
                .children(rows.collect::<Vec<_>>())
        });
        // Under the last game's card: what a change needs.
        let [ets2_folders, ats_folders] = game_folders;
        let ats_folders = ats_folders
            .child(
                div()
                    .text_color(colour(colors.quiet))
                    .child(tr!(t, "game_dir_restart")),
            )
            .when(restart_due, |card| {
                card.child(
                    h_flex().child(
                        Button::new("restart-app")
                            .primary()
                            .label(tr!(t, "restart_button"))
                            .on_click(|_, _, _| crate::platform::request_restart()),
                    ),
                )
            });

        let close_choices = h_flex()
            .id("close-choices")
            .role(Role::RadioGroup)
            .test_support()
            .aria_label(tr!(t, "close_heading"))
            .gap_2()
            .flex_wrap()
            .children(CloseAction::ALL.map(|choice| {
                let label = match choice {
                    CloseAction::Ask => tr!(t, "close_ask"),
                    CloseAction::Tray => tr!(t, "close_tray"),
                    CloseAction::Quit => tr!(t, "close_quit"),
                };
                let button = Button::new(format!("close-{}", choice.key()))
                    .label(label)
                    .on_click(cx.listener(move |page, _, window, cx| {
                        page.set_close_action(choice, window, cx);
                    }));
                if settings.close == choice {
                    button.primary()
                } else {
                    button.outline()
                }
            }));

        let closing = card(cx)
            .max_w(px(CONTENT_WIDTH))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!(t, "close_heading")),
            )
            .child(
                div()
                    .text_color(colour(colors.quiet))
                    .child(tr!(t, "close_note")),
            )
            .child(close_choices);

        let about = card(cx)
            .max_w(px(CONTENT_WIDTH))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!(t, "about_heading")),
            )
            .child(div().text_color(colour(colors.quiet)).child(tr!(
                t,
                "version_line",
                version = env!("CARGO_PKG_VERSION")
            )));

        scrollable_page("settings")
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
            .child(appearance)
            .child(ets2_folders)
            .child(ats_folders)
            .child(closing)
            .child(about)
    }
}
