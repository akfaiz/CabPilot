//! The speed limits of the game's roads.
//!
//! A lane type says which speed class it belongs to
//! (`def/world/traffic_lane*.sii`: `traffic_lane.road.motorway` has
//! `speed_class: motorway`), and each country says what each class is for each
//! kind of vehicle (`def/country/<country>/speed_limits*.sii`). Together they
//! give the limit of a road: the lanes of its look, and the country of its node.
//!
//! Text that does not fit the shape is skipped, not an error: these files are
//! edited by hand and mods are not always tidy.

use crate::sii::{key_value, strip_comment, unit_name};

/// What a country allows on one speed class, in km/h. 0 means the file gives
/// none (no limit, or not set).
///
/// A country with `imperial_units` writes these in miles per hour; the parser
/// keeps the numbers of the file, and [`ClassLimit::from_mph`] converts them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClassLimit {
    pub limit_kmh: f32,
    /// Inside a built-up area.
    pub urban_kmh: f32,
    /// The most the vehicle may do there whatever the limit says.
    pub max_kmh: f32,
}

impl ClassLimit {
    /// The limit of a file that writes miles per hour, in km/h.
    #[must_use]
    pub fn from_mph(self) -> Self {
        const KMH_PER_MPH: f32 = 1.609_344;
        Self {
            limit_kmh: self.limit_kmh * KMH_PER_MPH,
            urban_kmh: self.urban_kmh * KMH_PER_MPH,
            max_kmh: self.max_kmh * KMH_PER_MPH,
        }
    }
}

/// The lane types of a definition file with the speed class of each: the full
/// name as roads name them (`traffic_lane.road.motorway`) and the class
/// (`motorway`). A lane with no `speed_class` is left out.
pub fn parse_traffic_lane_classes(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(after) = unit_name(line, "traffic_lane_data") {
            name = Some(format!("traffic_lane.{after}"));
            continue;
        }
        if let (Some(lane), Some(("speed_class", class))) = (&name, key_value(line))
            && !class.is_empty()
        {
            out.push((lane.clone(), class.to_owned()));
            name = None;
        }
    }
    out
}

/// The limits of one vehicle class (`car`, `truck`, `bus`) in a country's
/// definition file: for each lane speed class, in the order the file gives them.
pub fn parse_speed_limits(text: &str) -> Vec<(String, Vec<(String, ClassLimit)>)> {
    let mut out: Vec<(String, Vec<(String, ClassLimit)>)> = Vec::new();
    let mut open = false;
    let mut vehicle = String::new();
    let mut classes: Vec<(String, ClassLimit)> = Vec::new();
    let finish =
        |vehicle: &mut String, classes: &mut Vec<(String, ClassLimit)>, out: &mut Vec<_>| {
            if !vehicle.is_empty() && !classes.is_empty() {
                out.push((std::mem::take(vehicle), std::mem::take(classes)));
            }
            vehicle.clear();
            classes.clear();
        };
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("country_speed_limit") {
            finish(&mut vehicle, &mut classes, &mut out);
            open = true;
            continue;
        }
        if !open {
            continue;
        }
        if line.starts_with('}') {
            finish(&mut vehicle, &mut classes, &mut out);
            open = false;
            continue;
        }
        let Some((key, value)) = key_value(line) else {
            continue;
        };
        let number = || {
            value
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f32>().ok())
        };
        match key {
            "vehicle_speed_class" => vehicle = value.to_ascii_lowercase(),
            "lane_speed_class[]" => {
                classes.push((value.to_ascii_lowercase(), ClassLimit::default()))
            }
            "limit[]" => {
                if let (Some(last), Some(n)) = (classes.last_mut(), number()) {
                    last.1.limit_kmh = n;
                }
            }
            "urban_limit[]" => {
                if let (Some(last), Some(n)) = (classes.last_mut(), number()) {
                    last.1.urban_kmh = n;
                }
            }
            "max_limit[]" => {
                if let (Some(last), Some(n)) = (classes.last_mut(), number()) {
                    last.1.max_kmh = n;
                }
            }
            _ => {}
        }
    }
    finish(&mut vehicle, &mut classes, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lane_type_names_its_speed_class() {
        let text = "traffic_lane_data : traffic_lane.road.motorway.full_in\n{\n\t# note\n\tspeed_class: motorway\n\trank: 5\n}\ntraffic_lane_data : traffic_lane.no_class\n{\n\trank: 1\n}\ntraffic_lane_data : traffic_lane.slow_road\n{\n\tspeed_class: slow_road\n}\n";
        assert_eq!(
            parse_traffic_lane_classes(text),
            [
                (
                    "traffic_lane.road.motorway.full_in".to_owned(),
                    "motorway".to_owned()
                ),
                ("traffic_lane.slow_road".to_owned(), "slow_road".to_owned()),
            ]
        );
    }

    #[test]
    fn the_limits_of_each_vehicle_class_are_read_in_order() {
        let text = "country_speed_limit : .speed_limit.car {\n vehicle_speed_class: car\n lane_speed_class[]: local_road\n limit[]: 100\n urban_limit[]: 50\n lane_speed_class[]: motorway\n limit[]: 0\n urban_limit[]: 0\n}\ncountry_speed_limit : .speed_limit.truck {\n vehicle_speed_class: truck\n lane_speed_class[]: local_road\n limit[]: 60\n urban_limit[]: 50\n max_limit[]: 60\n lane_speed_class[]: motorway\n limit[]: 80\n urban_limit[]: 80\n max_limit[]: 80\n}\n";
        let all = parse_speed_limits(text);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].0, "car");
        assert_eq!(all[0].1[1].1.limit_kmh, 0.0);
        let (vehicle, classes) = &all[1];
        assert_eq!(vehicle, "truck");
        assert_eq!(classes[0].0, "local_road");
        assert_eq!(
            classes[0].1,
            ClassLimit {
                limit_kmh: 60.0,
                urban_kmh: 50.0,
                max_kmh: 60.0
            }
        );
        assert_eq!(classes[1].1.limit_kmh, 80.0);
    }

    #[test]
    fn text_that_does_not_fit_gives_nothing() {
        assert!(parse_traffic_lane_classes("garbage { }").is_empty());
        assert!(parse_speed_limits("limit[]: 5\nlane_speed_class[]: x\n").is_empty());
    }
}
