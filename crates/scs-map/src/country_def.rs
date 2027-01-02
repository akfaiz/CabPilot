//! Country definitions: the name of a country and where its label goes.
//!
//! ```text
//! country_data : country.data.germany
//! {
//!     name: "Deutschland"
//!     iso_country_code: deu
//!     pos: (-2770, 0, -370)
//!     imperial_units: true     (only where signs are in miles)
//! }
//! ```
//!
//! They live in `def/country/*.sui`, one file per country, and in
//! `def/country*.sii` for mods.

use crate::sii::{key_value, quoted, strip_comment};

/// One country definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CountryDef {
    /// The `country_id` the nodes of the map carry.
    pub id: u32,
    /// The country's key: the folder of its definitions in `def/country`
    /// (`germany`), from the name of the unit.
    pub key: String,
    /// The country's name in its own language (`name`).
    pub name: String,
    /// The key of its name in the locale files (`name_localized`, without the `@@` marks), if it has one.
    pub name_key: Option<String>,
    /// `iso_country_code`: `deu` for a country, `usnv` for a state of the USA, in
    /// lower case, if it has one.
    pub iso_code: Option<String>,
    /// Its name in English by that code, if it was looked up ([`crate::name_by_iso_code`]).
    pub english_name: Option<&'static str>,
    /// Where the label goes, in world meters `[x east, z south]`.
    pub position: [f64; 2],
    /// `imperial_units`: the country's speed limits are in miles per hour (the
    /// US states, the United Kingdom).
    pub imperial_units: bool,
}

impl CountryDef {
    /// The name to show in English: the text of the localization key (`l10n`: the game's `locale/en_us` texts, by
    /// key), else the English name by its code, else the country's own name.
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
            .or(self.english_name)
            .unwrap_or(&self.name)
    }
}

/// Reads every `country_data` block of a definition file. A block with no
/// name or no position is skipped.
pub fn parse_country_defs(text: &str) -> Vec<CountryDef> {
    let mut out = Vec::new();
    let mut open = false;
    let mut name: Option<String> = None;
    let mut position: Option<[f64; 2]> = None;
    let mut id: Option<u32> = None;
    let mut name_key: Option<String> = None;
    let mut iso_code: Option<String> = None;
    let mut imperial_units = false;
    let mut key = String::new();
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("country_data") {
            open = true;
            name = None;
            position = None;
            id = None;
            name_key = None;
            iso_code = None;
            imperial_units = false;
            // `country_data : country.data.germany {`: the part after the last dot.
            key = line
                .split(':')
                .nth(1)
                .map(|u| u.trim().trim_end_matches('{').trim())
                .and_then(|u| u.rsplit('.').next())
                .unwrap_or("")
                .to_ascii_lowercase();
            continue;
        }
        if open && let Some((key, value)) = key_value(line) {
            match key {
                "country_id" => id = value.trim().parse().ok(),
                "name" => name = quoted(&format!(":{value}")).map(str::to_owned),
                "name_localized" => {
                    name_key = quoted(&format!(":{value}"))
                        .map(|k| k.trim_start_matches("@@").trim_end_matches("@@"))
                        .filter(|k| !k.is_empty())
                        .map(str::to_owned);
                }
                "iso_country_code" => {
                    iso_code = Some(value.trim().trim_matches('"').to_ascii_lowercase())
                        .filter(|code| !code.is_empty());
                }
                "imperial_units" => imperial_units = value.trim() == "true",
                "pos" => {
                    let parts: Vec<f64> = value
                        .trim()
                        .trim_start_matches('(')
                        .trim_end_matches(')')
                        .split(',')
                        .filter_map(|p| p.trim().parse().ok())
                        .collect();
                    if let [x, _, z] = parts[..] {
                        position = Some([x, z]);
                    }
                }
                _ => {}
            }
        }
        if open
            && line.contains('}')
            && let (Some(name), Some(position)) = (name.take(), position.take())
            && !name.trim().is_empty()
        {
            out.push(CountryDef {
                id: id.take().unwrap_or(u32::MAX),
                key: std::mem::take(&mut key),
                name,
                name_key: name_key.take(),
                iso_code: iso_code.take(),
                english_name: None,
                position,
                imperial_units,
            });
            open = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_country_has_a_name_and_a_label_position() {
        let text = "country_data : country.data.germany\n{\n\tcountry_id: 5\n\n\tname: \"Deutschland\"\n\tname_localized: \"@@germany@@\"\n\tiso_country_code: deu\n\tpos: (-2770, 0, -370)\n\tfuel_price: 2.244\n}\n";
        assert_eq!(
            parse_country_defs(text),
            [CountryDef {
                id: 5,
                key: "germany".into(),
                name: "Deutschland".into(),
                name_key: Some("germany".into()),
                iso_code: Some("deu".into()),
                english_name: None,
                position: [-2770.0, -370.0],
                imperial_units: false
            }]
        );
        let l10n = [("germany".to_owned(), "Germany".to_owned())].into();
        let germany = &parse_country_defs(text)[0];
        assert_eq!(germany.display_name(&l10n), "Germany");
        assert_eq!(germany.display_name(&Default::default()), "Deutschland");
        let states = parse_country_defs(
            "country_data : country.data.california\n{\n name: \"California\"\n iso_country_code: \"USCA\"\n imperial_units: true\n pos: (1, 0, 2)\n}\ncountry_data : country.data.germany\n{\n name: \"Deutschland\"\n pos: (3, 0, 4)\n}\n",
        );
        assert_eq!(
            states.iter().map(|c| c.imperial_units).collect::<Vec<_>>(),
            [true, false]
        );
        assert_eq!(states[0].iso_code.as_deref(), Some("usca"));
        assert_eq!(states[1].iso_code, None);
        assert!(
            parse_country_defs("country_data : country.data.x\n{\n name: \"X\"\n}\n").is_empty()
        );
    }
}
