//! Desktop locale selection. The translations are embedded by rust-i18n from `locales/`.

use gpui_kit::{App, Global, SharedString};

mod problems;

/// Translate with an explicit locale so each GPUI app context can select its own language.
macro_rules! tr {
    ($language:expr, $key:expr $(, $arg:ident = $value:expr)* $(,)?) => {
        gpui_kit::SharedString::from(
            rust_i18n::t!($key, locale = $language.key() $(, $arg = $value)*)
        )
    };
}

pub(crate) use tr;

/// A language the app can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Indonesian,
    German,
    BrazilianPortuguese,
}

impl Language {
    pub const ALL: [Self; 4] = [
        Self::English,
        Self::Indonesian,
        Self::German,
        Self::BrazilianPortuguese,
    ];

    /// The locale identifier kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Indonesian => "id",
            Self::German => "de",
            Self::BrazilianPortuguese => "pt-BR",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|language| language.key() == key)
            .unwrap_or_default()
    }

    /// The name in the language itself, whatever the current setting.
    pub fn name(self) -> SharedString {
        tr!(self, "language_name")
    }

    pub fn app_name(self) -> SharedString {
        tr!(self, "app_name")
    }

    /// `value` with one decimal, written with this language's separator.
    pub(crate) fn one_decimal(self, value: f64) -> String {
        format!("{value:.1}").replace('.', &tr!(self, "decimal_separator"))
    }

    pub(crate) fn count(self, key: &str, n: u64) -> SharedString {
        let form = if n == 1 { "one" } else { "other" };
        tr!(self, format!("{key}.{form}"), n = n)
    }
}

impl Global for Language {}

/// The key of a text that differs by system: Linux has its own (`..._linux`)
/// where the Windows one is about Windows.
pub(crate) fn system_key(key: &str) -> String {
    if cfg!(windows) {
        key.to_owned()
    } else {
        format!("{key}_linux")
    }
}

/// The language in force. English if none was chosen.
pub fn current(cx: &App) -> Language {
    cx.try_global::<Language>().copied().unwrap_or_default()
}

/// Make `language` the one every view reads from now on. Views redraw when asked to.
pub fn set_language(language: Language, cx: &mut App) {
    cx.set_global(language);
}

/// A problem in words: what happened and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explanation {
    pub what: SharedString,
    pub recovery: SharedString,
}

impl std::fmt::Display for Explanation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.what, self.recovery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn a_language_is_found_by_its_key_and_keys_are_unique() {
        for language in Language::ALL {
            assert_eq!(Language::from_key(language.key()), language);
        }
        assert_eq!(Language::from_key("nonsense"), Language::default());
        let keys: BTreeSet<_> = Language::ALL
            .iter()
            .map(|language| language.key())
            .collect();
        assert_eq!(keys.len(), Language::ALL.len());
        assert_eq!(
            rust_i18n::available_locales!()
                .into_iter()
                .collect::<BTreeSet<_>>(),
            keys.into_iter().map(std::borrow::Cow::Borrowed).collect(),
        );
    }

    #[test]
    fn a_decimal_is_written_as_the_language_writes_it() {
        assert_eq!(Language::English.one_decimal(13.84), "13.8");
        for language in [
            Language::Indonesian,
            Language::German,
            Language::BrazilianPortuguese,
        ] {
            assert_eq!(language.one_decimal(13.84), "13,8", "{}", language.key());
        }
    }

    #[test]
    fn the_locales_have_matching_keys_and_placeholders() {
        fn load(contents: &str) -> BTreeMap<String, String> {
            let mut values: BTreeMap<String, serde_json::Value> =
                serde_json::from_str(contents).unwrap();
            assert_eq!(values.remove("_version").unwrap(), 1);
            values
                .into_iter()
                .map(|(key, value)| (key, value.as_str().unwrap().to_owned()))
                .collect()
        }
        fn placeholders(value: &str) -> BTreeSet<&str> {
            value
                .split("%{")
                .skip(1)
                .map(|tail| tail.split_once('}').unwrap().0)
                .collect()
        }

        let english = load(include_str!("../../locales/en.json"));
        for (language, contents) in [
            (Language::Indonesian, include_str!("../../locales/id.json")),
            (Language::German, include_str!("../../locales/de.json")),
            (
                Language::BrazilianPortuguese,
                include_str!("../../locales/pt-BR.json"),
            ),
        ] {
            let key_of_language = language.key();
            let translation = load(contents);
            assert!(english.keys().eq(translation.keys()), "{key_of_language}");
            for (key, text) in &english {
                let translated = &translation[key];
                assert!(
                    !text.trim().is_empty() && !translated.trim().is_empty(),
                    "{key_of_language}: {key}"
                );
                assert_eq!(
                    placeholders(text),
                    placeholders(translated),
                    "{key_of_language}: {key}"
                );
                assert_eq!(tr!(Language::English, key).as_ref(), text);
                assert_eq!(tr!(language, key).as_ref(), translated);
            }
        }
    }
}
