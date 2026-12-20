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
//! `city.`. `city_name` is the default display name; `city_name_localized`
//! is a key into the locale files, which are not read here.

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
    /// Inhabitants (`population`), if the definition gives a number.
    pub population: Option<u32>,
}

/// Reads every `city_data` block of a definition file. A block with no
/// `city_name`, an empty one, or a unit name that is no token is skipped.
pub fn parse_city_defs(text: &str) -> Vec<CityDef> {
    let mut cities = Vec::new();
    // (id, token, name and population so far) of the open `city_data` block.
    let mut current: Option<(String, u64, Option<String>, Option<u32>)> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(id) = unit_name(line, "city_data") {
            // A header while another block is open means that one never closed: drop it.
            current = string_to_token(id).map(|token| (id.to_ascii_lowercase(), token, None, None));
            continue;
        }
        if let Some((key, value)) = key_value(line)
            && let Some((_, _, name, population)) = current.as_mut()
        {
            match key {
                "city_name" => *name = quoted(&format!(":{value}")).map(str::to_owned),
                "population" => *population = value.parse().ok(),
                _ => {}
            }
        }
        if line.contains('}')
            && let Some((id, token, name, population)) = current.take()
            && let Some(name) = name.filter(|n| !n.trim().is_empty())
        {
            cities.push(CityDef {
                id,
                token,
                name,
                population,
            });
        }
    }
    cities
}
