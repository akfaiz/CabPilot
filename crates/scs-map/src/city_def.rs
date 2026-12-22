//! City definitions: the name a city is shown with.
//!
//! The definitions are text in `def/city/*.sui` (and `def/city*.sii` for mods):
//!
//! ```text
//! city_data : city.dusseldorf
//! {
//!     city_name: "Düsseldorf"
//!     city_name_localized: "@@dusseldorf@@"
//!     country: germany
//! }
//! ```
//!
//! A city item on the map names its city by the token of the part after
//! `city.`. `city_name` is the default display name (in the city's own
//! language: `København`); `city_name_localized` is a key into the locale
//! files, kept here without its `@@` marks (`dusseldorf`) for the caller to look up.

use crate::sii::{key_value, quoted, strip_comment, unit_name};
use crate::token::string_to_token;

/// One city definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CityDef {
    /// The part after `city.`, for example `dusseldorf`.
    pub id: String,
    /// Its token, which city items refer to.
    pub token: u64,
    /// The default display name (`city_name`).
    pub name: String,
    /// The key of the name in the locale files (`city_name_localized`, without
    /// the `@@` marks), if the definition has one.
    pub name_key: Option<String>,
    /// Inhabitants (`population`), if the definition gives a number.
    pub population: Option<u32>,
    /// The key of the country the city is in (`country`, lower case: `germany`), as in
    /// [`crate::CountryDef::key`]; `None` when the definition names none.
    pub country: Option<String>,
}

impl CityDef {
    /// The name to show: the English text of the localization key (`l10n`: the
    /// game's `locale/en_us` texts, by key), else the city's own name.
    #[must_use]
    pub fn display_name<'a>(
        &'a self,
        l10n: &'a std::collections::HashMap<String, String>,
    ) -> &'a str {
        self.name_key
            .as_ref()
            .and_then(|key| l10n.get(key))
            .map(String::as_str)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&self.name)
    }
}

/// Reads every `city_data` block of a definition file. A block with no
/// `city_name`, an empty one, or a unit name that is no token is skipped.
pub fn parse_city_defs(text: &str) -> Vec<CityDef> {
    let mut cities = Vec::new();
    // (id, token, name and population so far) of the open `city_data` block.
    type Open = (
        String,
        u64,
        Option<String>,
        Option<u32>,
        Option<String>,
        Option<String>,
    );
    let mut current: Option<Open> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(id) = unit_name(line, "city_data") {
            // A header while another block is open means that one never closed: drop it.
            current = string_to_token(id)
                .map(|token| (id.to_ascii_lowercase(), token, None, None, None, None));
            continue;
        }
        if let Some((key, value)) = key_value(line)
            && let Some((_, _, name, population, name_key, country)) = current.as_mut()
        {
            match key {
                "city_name" => *name = quoted(&format!(":{value}")).map(str::to_owned),
                "city_name_localized" => {
                    *name_key = quoted(&format!(":{value}"))
                        .map(|k| k.trim_start_matches("@@").trim_end_matches("@@"))
                        .filter(|k| !k.is_empty())
                        .map(str::to_owned);
                }
                "population" => *population = value.parse().ok(),
                "country" => {
                    *country = Some(value.trim().trim_matches('"').to_ascii_lowercase())
                        .filter(|k| !k.is_empty());
                }
                _ => {}
            }
        }
        if line.contains('}')
            && let Some((id, token, name, population, name_key, country)) = current.take()
            && let Some(name) = name.filter(|n| !n.trim().is_empty())
        {
            cities.push(CityDef {
                id,
                token,
                name,
                name_key,
                population,
                country,
            });
        }
    }
    cities
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_city_has_its_own_name_and_the_key_of_the_localized_one() {
        let text = "city_data : city.copenhagen\n{\n\tcity_name: \"København\"\n\tcity_name_localized: \"@@copenhagen@@\"\n\tpopulation: 600000\n\tcountry: denmark\n}\ncity_data : city.plain\n{\n\tcity_name: \"Plain\"\n}\n";
        let cities = parse_city_defs(text);
        assert_eq!(cities.len(), 2);
        assert_eq!(cities[0].name, "København");
        assert_eq!(cities[0].name_key.as_deref(), Some("copenhagen"));
        assert_eq!(cities[0].population, Some(600_000));
        assert_eq!(cities[0].country.as_deref(), Some("denmark"));
        assert_eq!(cities[1].country, None, "no country");
        assert_eq!(cities[1].name_key, None, "no localized name");
        let l10n = [("copenhagen".to_owned(), "Copenhagen".to_owned())].into();
        assert_eq!(cities[0].display_name(&l10n), "Copenhagen");
        assert_eq!(cities[1].display_name(&l10n), "Plain");
        assert_eq!(cities[0].display_name(&Default::default()), "København");
    }
}
