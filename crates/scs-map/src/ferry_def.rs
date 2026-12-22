//! The text definitions of ferry and train lines, in `def/ferry`:
//!
//! ```text
//! ferry_data: ferry.calais              # def/ferry/calais.sui
//! {
//!     ferry_name: "Calais"
//! }
//!
//! ferry_connection : conn.ancona.trieste {   # def/ferry/connection/*.sii
//!     time: 1980                                   # game minutes
//!     distance: 850                                # km
//!     connection_positions[0]: (2818304, 0, 9998336)   # 1/256 m
//!     connection_directions[0]: (-0.24, 0, -0.97)
//! }
//! ```
//!
//! A ferry item on the map names its port by the token of `calais`. A
//! connection joins two ports and may route around land through points that
//! each have a position and a direction.

use crate::sii::{quoted, strip_comment};
use crate::token::string_to_token;

/// The name of a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FerryName {
    /// Token of the port, as ferry items name it.
    pub token: u64,
    pub name: String,
}

/// A line between two ports.
#[derive(Clone, Debug, PartialEq)]
pub struct FerryConnection {
    pub from: u64,
    pub to: u64,
    /// Points between the ports, in world meters `[x east, z south]`, each with
    /// the direction the line passes it in (a vector, not normalized).
    pub via: Vec<([f64; 2], [f64; 2])>,
    /// How long the crossing takes on the game's clock, in minutes.
    pub time_min: Option<f32>,
    /// How far the game says the crossing is, in kilometers of its roads.
    pub distance_km: Option<f32>,
}

/// Reads the `ferry_data` block of a definition file: the port's token and name.
pub fn parse_ferry_name(text: &str) -> Option<FerryName> {
    let mut token = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if let Some(rest) = line.strip_prefix("ferry_data") {
            let unit = rest.trim_start().strip_prefix(':')?.trim();
            let unit = unit.trim_end_matches('{').trim();
            token = unit.strip_prefix("ferry.").and_then(string_to_token);
        } else if let Some(rest) = line.strip_prefix("ferry_name")
            && let Some(name) = quoted(rest)
            && !name.is_empty()
        {
            return Some(FerryName {
                token: token?,
                name: name.to_owned(),
            });
        }
    }
    None
}

/// `(a, b, c)` as three numbers.
fn triple(value: &str) -> Option<[f64; 3]> {
    let inner = value.trim().strip_prefix('(')?.strip_suffix(')')?;
    let mut parts = inner.split(',').map(|p| p.trim().parse::<f64>().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// A figure of a crossing; one that cannot be is as good as none.
fn figure(value: &str) -> Option<f32> {
    let figure = value.trim().parse::<f32>().ok()?;
    (figure.is_finite() && figure >= 0.0).then_some(figure)
}

/// Reads the `ferry_connection` block of a definition file. A connection whose
/// points or directions do not pair up, or that has no readable names, gives `None`.
pub fn parse_ferry_connection(text: &str) -> Option<FerryConnection> {
    let mut ports = None;
    let (mut time_min, mut distance_km) = (None, None);
    let mut positions: Vec<(usize, [f64; 3])> = Vec::new();
    let mut directions: Vec<(usize, [f64; 3])> = Vec::new();
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if let Some(rest) = line.strip_prefix("ferry_connection") {
            let unit = rest.trim_start().strip_prefix(':')?.trim();
            let unit = unit.trim_end_matches('{').trim().strip_prefix("conn.")?;
            let (from, to) = unit.split_once('.')?;
            ports = Some((string_to_token(from)?, string_to_token(to)?));
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        match key {
            "time" => time_min = figure(value),
            "distance" => distance_km = figure(value),
            _ => {}
        }
        for (prefix, list) in [
            ("connection_positions[", &mut positions),
            ("connection_directions[", &mut directions),
        ] {
            if let Some(index) = key
                .strip_prefix(prefix)
                .and_then(|k| k.strip_suffix(']'))
                .and_then(|k| k.parse::<usize>().ok())
                && let Some(v) = triple(value)
            {
                list.push((index, v));
            }
        }
    }
    let (from, to) = ports?;
    positions.sort_by_key(|(i, _)| *i);
    directions.sort_by_key(|(i, _)| *i);
    let indexes = |l: &[(usize, [f64; 3])]| l.iter().map(|(i, _)| *i).collect::<Vec<_>>();
    if positions.len() != directions.len() || indexes(&positions) != indexes(&directions) {
        return None;
    }
    let via = positions
        .iter()
        .zip(&directions)
        .map(|((_, p), (_, d))| ([p[0] / 256.0, p[2] / 256.0], [d[0], d[2]]))
        .collect();
    Some(FerryConnection {
        from,
        to,
        via,
        time_min,
        distance_km,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_has_a_token_and_a_name() {
        let text = "ferry_data: ferry.calais\n{\n\tferry_name: \"Calais\"\n\tferry_name_localized: \"@@calais@@\"\n}\n";
        let name = parse_ferry_name(text).unwrap();
        assert_eq!(name.token, string_to_token("calais").unwrap());
        assert_eq!(name.name, "Calais");
        assert!(parse_ferry_name("nothing here").is_none());
    }

    #[test]
    fn a_connection_gives_its_ports_and_its_points_in_meters() {
        let text = "SiiNunit\n{\nferry_connection : conn.ancona.trieste {\n price: 335\n time: 1980\n distance: 850\n\
            connection_positions[0]: (2818304, 0, 9998336)\n\
            connection_positions[1]: (2348544, 0, 8771584)\n\
            connection_directions[0]: (-0.24, 0 , -0.97)\n\
            connection_directions[1]: (-0.47, 0 , -0.88)\n}\n}";
        let c = parse_ferry_connection(text).unwrap();
        assert_eq!(c.from, string_to_token("ancona").unwrap());
        assert_eq!(c.to, string_to_token("trieste").unwrap());
        assert_eq!((c.time_min, c.distance_km), (Some(1980.0), Some(850.0)));
        assert_eq!(c.via.len(), 2);
        assert_eq!(c.via[0].0, [11009.0, 39056.0]);
        assert_eq!(c.via[0].1, [-0.24, -0.97]);
    }

    #[test]
    fn a_connection_with_no_points_is_a_straight_line_and_a_mismatch_is_dropped() {
        let plain = "ferry_connection : conn.calais.dover {\n price: 384\n}\n";
        let c = parse_ferry_connection(plain).unwrap();
        assert!(c.via.is_empty());
        assert_eq!((c.time_min, c.distance_km), (None, None));
        let odd = "ferry_connection : conn.calais.dover {\n time: -5\n distance: far\n}\n";
        let c = parse_ferry_connection(odd).unwrap();
        assert_eq!((c.time_min, c.distance_km), (None, None));
        let odd = "ferry_connection : conn.a.b {\n connection_positions[0]: (1, 0, 2)\n}\n";
        assert!(parse_ferry_connection(odd).is_none());
    }
}
