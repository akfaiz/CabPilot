//! Road classes: what the `class` attribute of the `roads` layer says. How a
//! class looks is the Android style's business, not this crate's.

/// A road's class, from the lanes of its look. Declared in drawing order:
/// later variants are drawn over earlier ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoadClass {
    /// Roads and prefab roads the game flags as hidden: not on its map. They
    /// shape the land the roads imply, but no tile carries them (`chain`
    /// drops them). A hidden road that is also secret is not of this class.
    Hidden,
    /// Roads and streets of any other lane type.
    Local,
    /// Expressways and the like.
    Main,
    /// Motorways.
    Motorway,
    /// Prefab road shapes (junctions, exits, roundabouts), which carry no
    /// look of their own.
    Junction,
}

impl RoadClass {
    /// The class of a road whose lanes have these type names (for example
    /// `traffic_lane.road.motorway`). `None` when there are no lanes at all:
    /// such a road carries no traffic and is not drawn.
    #[must_use]
    pub fn of_lanes<'a>(lanes: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let mut found = None;
        for lane in lanes {
            // ETS2 names its highways motorway and expressway, ATS freeway and divided.
            let class = if lane.contains("motorway") || lane.contains("freeway") {
                Self::Motorway
            } else if lane.contains("expressway") || lane.contains("divided") {
                Self::Main
            } else {
                Self::Local
            };
            found = found.max(Some(class));
        }
        found
    }

    /// The value of the `class` attribute in the vector tiles (map package v2).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Local => "local",
            Self::Main => "main",
            Self::Motorway => "motorway",
            Self::Junction => "junction",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highways_of_both_games_are_told_from_their_local_roads() {
        let of = |lane| RoadClass::of_lanes([lane]).unwrap();
        for lane in [
            "traffic_lane.road.motorway",
            "traffic_lane.road.freeway.on_ramp",
        ] {
            assert_eq!(of(lane), RoadClass::Motorway, "{lane}");
        }
        for lane in [
            "traffic_lane.road.expressway",
            "traffic_lane.road.divided.full_in",
        ] {
            assert_eq!(of(lane), RoadClass::Main, "{lane}");
        }
        assert_eq!(of("traffic_lane.road.local"), RoadClass::Local);
    }
}
