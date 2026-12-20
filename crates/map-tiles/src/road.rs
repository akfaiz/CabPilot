//! Road classes: what the `class` attribute of the `roads` layer says. How a
//! class looks is the Android style's business, not this crate's.

/// A road's class, from the lanes of its look. Declared in drawing order:
/// later variants are drawn over earlier ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoadClass {
    /// Roads and prefab roads the game flags as hidden: not on its map, drawn
    /// faintly and only from zoom 12, under everything else.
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
            let class = if lane.contains("motorway") {
                Self::Motorway
            } else if lane.contains("expressway") {
                Self::Main
            } else {
                Self::Local
            };
            found = found.max(Some(class));
        }
        found
    }

    /// The first zoom level that carries this class: hidden roads are many and
    /// only worth their bytes close up.
    #[must_use]
    pub fn min_zoom(self) -> u8 {
        match self {
            Self::Hidden => 12,
            _ => 0,
        }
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
