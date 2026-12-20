//! Country definitions: the name of a country and where its label goes.
//!
//! ```text
//! country_data : country.data.germany
//! {
//!     name: "Deutschland"
//!     pos: (-2770, 0, -370)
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
    /// Where the label goes, in world meters `[x east, z south]`.
    pub position: [f64; 2],
}

/// Reads every `country_data` block of a definition file. A block with no
/// name or no position is skipped.
pub fn parse_country_defs(text: &str) -> Vec<CountryDef> {
    let mut out = Vec::new();
    let mut open = false;
    let mut name: Option<String> = None;
    let mut position: Option<[f64; 2]> = None;
    let mut id: Option<u32> = None;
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
                position,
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
        let text = "country_data : country.data.germany\n{\n\tcountry_id: 5\n\n\tname: \"Deutschland\"\n\tpos: (-2770, 0, -370)\n\tfuel_price: 2.244\n}\n";
        assert_eq!(
            parse_country_defs(text),
            [CountryDef {
                id: 5,
                key: "germany".into(),
                name: "Deutschland".into(),
                position: [-2770.0, -370.0]
            }]
        );
        assert!(
            parse_country_defs("country_data : country.data.x\n{\n name: \"X\"\n}\n").is_empty()
        );
    }
}
