//! The places the game's map marks with an icon, found the way the game's data
//! gives them: the spawn points and trigger points inside placed
//! prefabs (gas pumps, service bays, weigh stations, dealers, rest areas), and
//! the overlay and trigger items that sit on their own.

use std::collections::{HashMap, HashSet};

use scs_map::{
    OVERLAY_LANDMARK, OVERLAY_PARKING, SPAWN_BUS_STATION, SPAWN_BUY_GARAGE, SPAWN_GAS,
    SPAWN_RECRUITMENT, SPAWN_SERVICE, SPAWN_TRUCK_DEALER, SPAWN_WEIGH_STATION, string_to_token,
    token_to_string,
};

use crate::{Library, Sectors, place};

/// What a facility is. [`FacilityKind::name`] is the `kind` of the `pois` layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FacilityKind {
    Gas,
    Service,
    WeighStation,
    Dealer,
    Garage,
    Recruitment,
    /// A place to park and sleep: the bed icon.
    Parking,
    Landmark,
    BusStation,
    Viewpoint,
}

impl FacilityKind {
    pub const ALL: [Self; 10] = [
        Self::Gas,
        Self::Service,
        Self::WeighStation,
        Self::Dealer,
        Self::Garage,
        Self::Recruitment,
        Self::Parking,
        Self::Landmark,
        Self::BusStation,
        Self::Viewpoint,
    ];

    /// The name in the tiles and the package.
    pub fn name(self) -> &'static str {
        match self {
            Self::Gas => "gas",
            Self::Service => "service",
            Self::WeighStation => "weigh",
            Self::Dealer => "dealer",
            Self::Garage => "garage",
            Self::Recruitment => "recruitment",
            Self::Parking => "parking",
            Self::Landmark => "landmark",
            Self::BusStation => "bus",
            Self::Viewpoint => "viewpoint",
        }
    }

    /// The material under `material/ui/map` that holds the game's icon.
    pub fn icon_material(self) -> &'static str {
        match self {
            Self::Gas => "gas_ico",
            Self::Service => "service_ico",
            Self::WeighStation => "weigh_station_ico",
            Self::Dealer => "dealer_ico",
            Self::Garage => "garage_large_ico",
            Self::Recruitment => "recruitment_ico",
            Self::Parking => "parking_ico",
            Self::Landmark => "photo_sight_not_captured",
            Self::BusStation => "bus_ico",
            Self::Viewpoint => "viewpoint",
        }
    }

    fn of_spawn(kind: u32) -> Option<Self> {
        match kind {
            SPAWN_GAS => Some(Self::Gas),
            SPAWN_SERVICE => Some(Self::Service),
            SPAWN_WEIGH_STATION => Some(Self::WeighStation),
            SPAWN_TRUCK_DEALER => Some(Self::Dealer),
            SPAWN_BUY_GARAGE => Some(Self::Garage),
            SPAWN_RECRUITMENT => Some(Self::Recruitment),
            SPAWN_BUS_STATION => Some(Self::BusStation),
            _ => None,
        }
    }
}

/// A facility's kind, place in world meters (x east, z south) and name.
#[derive(Clone, Debug, PartialEq)]
pub struct Facility {
    pub kind: FacilityKind,
    pub position: [f64; 2],
    /// The name the map writes beside the icon (dealers, viewpoints and
    /// landmarks); empty when there is none.
    pub label: String,
}

/// Two facilities of one kind closer than this are one: a rest area is marked
/// by several trigger points and a gas station has several pumps, each a spawn
/// point, but the map draws one icon.
const MERGE_METERS: f64 = 25.0;

/// Every facility of the sectors. Hidden prefabs are not on the game's map and
/// give none. Sorted, so the same input gives the same list.
pub fn facilities(library: &Library, sectors: &Sectors) -> Vec<Facility> {
    let parking_action = string_to_token("hud_parking");
    let mut out: Vec<Facility> = Vec::new();

    for prefab in sectors.prefabs.iter().filter(|p| !p.hidden) {
        let Some(descriptor) = library.descriptors.get(&prefab.token) else {
            continue;
        };
        if descriptor.spawn_points.is_empty() && descriptor.trigger_points.is_empty() {
            continue;
        }
        let Some(world) = sectors.nodes_of(prefab, descriptor) else {
            continue;
        };
        let Some(placement) = place(descriptor, &world, prefab.origin) else {
            continue;
        };
        for spawn in &descriptor.spawn_points {
            if let Some(kind) = FacilityKind::of_spawn(spawn.kind) {
                let label = if kind == FacilityKind::Dealer {
                    library
                        .defs
                        .get(&prefab.token)
                        .and_then(|d| dealer_label(&d.descriptor))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                out.push(Facility {
                    kind,
                    position: placement.apply(spawn.position),
                    label,
                });
            }
        }
        for trigger in &descriptor.trigger_points {
            if Some(trigger.action) == parking_action {
                out.push(Facility {
                    kind: FacilityKind::Parking,
                    position: placement.apply(trigger.position),
                    label: String::new(),
                });
            }
        }
    }

    for overlay in &sectors.overlays {
        let kind = match overlay.kind {
            OVERLAY_PARKING => FacilityKind::Parking,
            OVERLAY_LANDMARK => FacilityKind::Landmark,
            _ => continue,
        };
        // A landmark is named by the key `landmark_<token>`, or by the album.
        let label = if kind == FacilityKind::Landmark {
            let key = format!("landmark_{}", token_to_string(overlay.token));
            library
                .l10n
                .get(&key)
                .or_else(|| {
                    library
                        .album
                        .get(&overlay.uid)
                        .and_then(|key| library.l10n.get(key))
                })
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };
        out.push(Facility {
            kind,
            position: [
                f64::from(overlay.position[0]),
                f64::from(overlay.position[2]),
            ],
            label,
        });
    }
    for (uid, position) in &sectors.viewpoints {
        let label = library
            .album
            .get(uid)
            .and_then(|key| library.l10n.get(key))
            .cloned()
            .unwrap_or_default();
        out.push(Facility {
            kind: FacilityKind::Viewpoint,
            position: [f64::from(position[0]), f64::from(position[2])],
            label,
        });
    }
    for trigger in &sectors.triggers {
        if parking_action.is_some_and(|a| trigger.actions.contains(&a)) {
            out.push(Facility {
                kind: FacilityKind::Parking,
                position: [
                    f64::from(trigger.position[0]),
                    f64::from(trigger.position[2]),
                ],
                label: String::new(),
            });
        }
    }

    out.retain(|f| f.position.iter().all(|v| v.is_finite()));
    merge_close(&mut out);
    out.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then(a.position[0].total_cmp(&b.position[0]))
            .then(a.position[1].total_cmp(&b.position[1]))
    });
    out
}

/// The brand a dealer's prefab is named after: `.../truck_dealer/truck_dealer_mb.ppd`
/// or `.../truck_dealer/<brand>/...`. A name nobody knows is shown as is, with a
/// capital letter.
fn dealer_label(descriptor: &str) -> Option<String> {
    let rest = descriptor.split("/truck_dealer/").nth(1)?;
    let brand = match rest.strip_prefix("truck_dealer_") {
        Some(file) => file.split('.').next()?,
        None => rest.split('/').next()?,
    };
    Some(match brand {
        "" => return None,
        "mb" => "Mercedes-Benz".to_owned(),
        "westernstar" => "Western Star".to_owned(),
        "daf" | "man" => brand.to_ascii_uppercase(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())?
        }
    })
}

/// Drops a facility that has an earlier one of the same kind within
/// [`MERGE_METERS`].
fn merge_close(facilities: &mut Vec<Facility>) {
    let mut grid: HashMap<(i64, i64, FacilityKind), Vec<[f64; 2]>> = HashMap::new();
    let cell = |p: [f64; 2]| {
        (
            (p[0] / MERGE_METERS).floor() as i64,
            (p[1] / MERGE_METERS).floor() as i64,
        )
    };
    let mut dropped = HashSet::new();
    for (i, f) in facilities.iter().enumerate() {
        let (cx, cz) = cell(f.position);
        let near = (-1..=1).any(|dx| {
            (-1..=1).any(|dz| {
                grid.get(&(cx + dx, cz + dz, f.kind)).is_some_and(|points| {
                    points
                        .iter()
                        .any(|p| (p[0] - f.position[0]).hypot(p[1] - f.position[1]) < MERGE_METERS)
                })
            })
        });
        if near {
            dropped.insert(i);
        } else {
            grid.entry((cx, cz, f.kind)).or_default().push(f.position);
        }
    }
    let mut i = 0;
    facilities.retain(|_| {
        i += 1;
        !dropped.contains(&(i - 1))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parking(x: f64, z: f64) -> Facility {
        Facility {
            kind: FacilityKind::Parking,
            position: [x, z],
            label: String::new(),
        }
    }

    #[test]
    fn facilities_of_one_kind_within_a_few_meters_are_one() {
        let mut list = vec![
            parking(0.0, 0.0),
            parking(10.0, 0.0),
            parking(200.0, 0.0),
            Facility {
                kind: FacilityKind::Gas,
                position: [1.0, 0.0],
                label: String::new(),
            },
            Facility {
                kind: FacilityKind::Gas,
                position: [2.0, 0.0],
                label: String::new(),
            },
        ];
        merge_close(&mut list);
        let parked = list
            .iter()
            .filter(|f| f.kind == FacilityKind::Parking)
            .count();
        let gas = list.iter().filter(|f| f.kind == FacilityKind::Gas).count();
        assert_eq!((parked, gas), (2, 1));
    }

    #[test]
    fn a_dealer_is_named_after_its_brand() {
        assert_eq!(
            dealer_label("prefab/truck_dealer/truck_dealer_mb.ppd").as_deref(),
            Some("Mercedes-Benz")
        );
        assert_eq!(
            dealer_label("prefab/truck_dealer/volvo/dealer_01.ppd").as_deref(),
            Some("Volvo")
        );
        assert_eq!(
            dealer_label("prefab/truck_dealer/truck_dealer_man.ppd").as_deref(),
            Some("MAN")
        );
        assert_eq!(dealer_label("prefab/gas/gas_01.ppd"), None);
    }

    #[test]
    fn every_kind_has_its_own_name_and_icon() {
        let names: HashSet<_> = FacilityKind::ALL.iter().map(|k| k.name()).collect();
        let icons: HashSet<_> = FacilityKind::ALL
            .iter()
            .map(|k| k.icon_material())
            .collect();
        assert_eq!(names.len(), FacilityKind::ALL.len());
        assert_eq!(icons.len(), FacilityKind::ALL.len());
    }
}
