//! The Settings page: how the app looks on this PC. Stateless: the shell owns the settings and what a change
//! does (painting the theme, saving the file); this draws the current choice and reports clicks.

use std::rc::Rc;

use gpui_kit::component::{
    ActiveTheme as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, Role, TestSupportExt as _, Window, div, px};

use crate::i18n::{self, Catalog, Language};
use crate::settings::{Settings, ThemePreference};
use crate::ui::theme::{
    CARD_PADDING, CARD_RADIUS, CONTENT_WIDTH, PAGE_PADDING, SPACING, TITLE_SIZE, colour, palette,
};

/// Reports a click on a theme choice.
pub type ThemeHandler = Rc<dyn Fn(ThemePreference, &mut Window, &mut App)>;
/// Reports a click on a language choice.
pub type LanguageHandler = Rc<dyn Fn(Language, &mut Window, &mut App)>;

/// What the page asks the shell to do.
pub struct SettingsActions {
    pub set_theme: ThemeHandler,
    pub set_language: LanguageHandler,
}

impl std::fmt::Debug for SettingsActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsActions").finish_non_exhaustive()
    }
}

fn theme_name(choice: ThemePreference, t: &Catalog) -> &'static str {
    match choice {
        ThemePreference::System => t.theme_system,
        ThemePreference::Light => t.theme_light,
        ThemePreference::Dark => t.theme_dark,
    }
}

pub fn settings_page(settings: &Settings, actions: &SettingsActions, cx: &App) -> impl IntoElement {
    let t = i18n::t(cx);
    let colors = palette(cx);

    let theme_choices = h_flex()
        .id("theme-choices")
        .role(Role::RadioGroup)
        .test_support()
        .aria_label(t.theme_label)
        .gap_2()
        .children(ThemePreference::ALL.map(|choice| {
            let chosen = settings.theme == choice;
            let handler = Rc::clone(&actions.set_theme);
            let button = Button::new(format!("theme-{}", choice.key()))
                .label(theme_name(choice, t))
                .on_click(move |_, window, cx| handler(choice, window, cx));
            if chosen {
                button.primary()
            } else {
                button.outline()
            }
        }));

    let mut appearance = card(cx)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(t.appearance_heading),
        )
        .child(
            v_flex()
                .gap_1()
                .child(div().child(t.theme_label))
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(t.theme_note),
                )
                .child(div().pt_2().child(theme_choices)),
        );

    // A language row only makes sense once there is a second language to choose.
    if Language::ALL.len() > 1 {
        appearance = appearance.child(v_flex().gap_2().child(div().child(t.language_label)).child(
            h_flex().gap_2().children(Language::ALL.map(|language| {
                let handler = Rc::clone(&actions.set_language);
                let button = Button::new(format!("language-{}", language.key()))
                    .label(language.name())
                    .on_click(move |_, window, cx| handler(language, window, cx));
                if settings.language == language {
                    button.primary()
                } else {
                    button.outline()
                }
            })),
        ));
    }

    let about = card(cx)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(t.about_heading),
        )
        .child(
            div()
                .text_color(colour(colors.quiet))
                .child((t.version_line)(env!("CARGO_PKG_VERSION"))),
        );

    v_flex()
        .id("settings")
        .size_full()
        .overflow_y_scroll()
        .p(px(PAGE_PADDING))
        .gap_6()
        .child(
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_size(px(TITLE_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t.settings_title),
                )
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(t.settings_subtitle),
                ),
        )
        .child(
            v_flex()
                .gap(px(SPACING))
                .max_w(px(CONTENT_WIDTH))
                .child(appearance)
                .child(about),
        )
}

fn card(cx: &App) -> gpui_kit::Div {
    v_flex()
        .gap_3()
        .p(px(CARD_PADDING))
        .border_1()
        .border_color(cx.theme().border)
        .rounded(px(CARD_RADIUS))
}
