//! The land and its coast: the picture the game draws under its map, or what the roads imply,
//! and past the picture the rest of the real world.

use super::options::CoastMode;
use map_tiles::{
    Area, Backdrop, Box2, Building, Built, Country, HomeBox, LAND_CELL_M, Land, LandSettings, Line,
    Place, Placement, Route, Window, World, WorldLand, WorldPlacement, WorldProjection,
    road_networks,
};

/// The least share of the picture that is land and sea as in the real world, for
/// the world to go on past it. The pictures of the games agree to 95.2 (Europe) and
/// 97.7 percent (America): the rest is coast drawn a little apart, small lakes, and
/// islands the game moved.
const WORLD_AGREEMENT: f64 = 0.9;
/// The spacing of the places compared, in game meters.
const COMPARED_EVERY_M: f64 = 1000.0;
/// A country is not named again where a road is this near to its label, in meters:
/// it is part of the game's map, which has its own name for it or for its states.
const NAMED_WITHIN_M: f64 = 5000.0;
/// A country of the game whose label is at sea with no road this near, in meters, is not
/// named: it is no place of the real world (the winter event has one).
const ROADLESS_WITHIN_M: f64 = 50_000.0;
/// The first zoom with the countries of the game.
const GAME_COUNTRY_MIN_ZOOM: u8 = 5;
/// How far the zooms of this map are from those of an ordinary web map, on which
/// `Country::min_zoom` counts: the game's Earth is about 19 times smaller (4.3 levels),
/// less one, for the tiles of a map drawn at 512 pixels, and half a level more for the
/// largest countries to be named when the whole world is on screen.
const COUNTRY_ZOOM_OFFSET: f64 = 2.8;
/// The zooms that can be the first with a country's name: the style writes them below 9.
const COUNTRY_ZOOMS: (u8, u8) = (4, 8);

/// The land of a map.
pub(super) struct Ground {
    /// The land where the game's map is.
    pub(super) land: Land,
    /// The rest of the world, if the map is one of the real world.
    pub(super) world: Option<Rest>,
}

/// The real world round a game's map.
pub(super) struct Rest {
    /// The land of the whole world, in coarser cells.
    pub(super) land: Land,
    /// Where the land of the map is drawn and the world's is not.
    pub(super) seam: Box2,
    /// The game's own part: what its picture shows.
    pub(super) home: Box2,
    projection: WorldProjection,
    data: World,
    outline: WorldLand,
}

impl Rest {
    /// Fits the countries among `places` to the world: those of the game that are
    /// at sea and nowhere near its roads go, and those of the world that the game does not name
    /// (`named`, in every language there is) come. Tells how many of each.
    pub(super) fn name_countries(
        &self,
        places: &mut Vec<Place>,
        named: &[&str],
        lines: &[Line],
    ) -> (usize, usize) {
        let road_within = |at: [f64; 2], reach: f64| {
            lines
                .iter()
                .any(|l| (l.a[0] - at[0]).hypot(l.a[1] - at[1]) <= reach)
        };
        let before = places.len();
        let on_land = |at: [f64; 2]| {
            let corner = at.map(|v| v - LAND_CELL_M / 2.0);
            self.outline.cells(corner, LAND_CELL_M, 1, 1)[0]
        };
        places.retain(|p| {
            p.rank != 0 || on_land(p.position) || road_within(p.position, ROADLESS_WITHIN_M)
        });
        let dropped = before - places.len();
        for country in places.iter_mut().filter(|p| p.rank == 0) {
            country.min_zoom = country.min_zoom.min(GAME_COUNTRY_MIN_ZOOM);
        }
        let plain = |name: &str| -> String {
            name.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        };
        let named: Vec<String> = named.iter().map(|n| plain(n)).collect();
        let game = places.len();
        // The first of two names that do not fit side by side is the one drawn.
        let mut countries: Vec<&Country> = self.data.countries.iter().collect();
        countries.sort_by(|a, b| a.min_zoom.total_cmp(&b.min_zoom));
        for country in countries {
            let [lon, lat] = country.position;
            let position = self.projection.project(lon, lat);
            if named.contains(&plain(&country.name)) || road_within(position, NAMED_WITHIN_M) {
                continue;
            }
            let first = (country.min_zoom + COUNTRY_ZOOM_OFFSET).floor().max(0.0) as u8;
            places.push(Place {
                position,
                name: country.name.clone(),
                rank: 0,
                min_zoom: first.clamp(COUNTRY_ZOOMS.0, COUNTRY_ZOOMS.1),
            });
        }
        (dropped, places.len() - game)
    }
}

/// `HomeBox` of a box in game meters.
pub(super) fn home_box((lo, hi): Box2) -> HomeBox {
    HomeBox {
        min_x: lo[0],
        min_z: lo[1],
        max_x: hi[0],
        max_z: hi[1],
    }
}

/// What is built on the ground: buildings and paved or green areas.
pub(super) fn built_ground(buildings: &[Building], areas: &[Area]) -> Vec<Built> {
    const HECTARE_M2: f64 = 10_000.0;
    let middle = |ring: &[[f64; 2]]| {
        [0, 1].map(|k| ring.iter().map(|p| p[k]).sum::<f64>() / ring.len().max(1) as f64)
    };
    let size = |ring: &[[f64; 2]]| {
        let twice: f64 = ring
            .iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum();
        twice.abs() / 2.0
    };
    let houses = buildings.iter().map(|b| Built {
        position: middle(&b.ring),
        weight: 1.0,
    });
    let yards = areas.iter().map(|a| Built {
        position: middle(&a.ring),
        weight: (size(&a.ring) / HECTARE_M2) as f32,
    });
    houses
        .chain(yards)
        .filter(|b| b.position.iter().all(|v| v.is_finite()) && b.weight.is_finite())
        .collect()
}

/// The land of the map: the coast of the picture the game
/// draws under its map, else what the roads imply. With `beyond` a map of the real
/// world goes on past the picture.
pub(super) fn build_land(
    mode: CoastMode,
    lines: &[Line],
    routes: &[Route],
    backdrop: Option<&Result<GameBackdrop, String>>,
    built: &[Built],
    beyond: bool,
) -> Result<Option<Ground>, String> {
    let settings = LandSettings::default();
    if mode == CoastMode::Roads {
        println!("coast: from the roads");
    } else {
        match backdrop_land(lines, backdrop, &settings, built, beyond) {
            Ok(ground) => return Ok(Some(ground)),
            Err(why) if mode == CoastMode::Background => {
                return Err(format!("--coast background: {why}"));
            }
            Err(why) => println!("coast: from the roads (the game's picture: {why})"),
        }
    }
    let ferries: Vec<Vec<[f64; 2]>> = routes
        .iter()
        .filter(|r| r.kind == "ferry")
        .map(|r| r.points.clone())
        .collect();
    Ok(Land::from_lines(lines, &ferries, &settings).map(|land| Ground { land, world: None }))
}

/// The land from the picture the game draws under its map, or why
/// that cannot be: there is no picture of a kind that is read, or the roads do
/// not sit on it.
fn backdrop_land(
    lines: &[Line],
    backdrop: Option<&Result<GameBackdrop, String>>,
    settings: &LandSettings,
    built: &[Built],
    beyond: bool,
) -> Result<Ground, String> {
    let GameBackdrop {
        picture,
        editor_scale,
        world,
    } = match backdrop {
        Some(Ok(backdrop)) => backdrop,
        Some(Err(why)) => return Err(why.clone()),
        None => return Err("it was not read".to_owned()),
    };
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for point in lines.iter().flat_map(|l| [l.a, l.b]) {
        if point.iter().all(|v| v.is_finite()) {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(point[axis]);
                hi[axis] = hi[axis].max(point[axis]);
            }
        }
    }
    // The land is all of the picture, as far as the game draws it.
    let mut window = picture
        .window(lo, hi, 1.0e7)
        .ok_or("the roads are not on the picture")?;
    let points: Vec<[f64; 2]> = lines.iter().map(|l| l.a).collect();
    let mut shift = [0.0; 2];
    let mut settings = *settings;
    let mut rest = None;
    if *editor_scale {
        // The picture was made for these coordinates. Roads over water should
        // stay bridges instead of growing new strips of land.
        settings.geo_reach = 0.0;
    } else {
        shift = window.align(&points).shift_m;
        if beyond {
            match world
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|placement| real_world(*placement, &window, (lo, hi)))
            {
                Ok(found) => rest = Some(found),
                Err(why) => println!("coast: ends with the game's picture ({why})"),
            }
        }
        // A landmass the game draws at another scale (Britain) gets its own place.
        for landmass in window.fit_landmasses(&road_networks(lines)) {
            println!(
                "coast: a landmass round ({:.0}, {:.0}) of {} road points ({} px of land) drawn {:.2} times larger, turned {:.1} degrees and moved {:.1} km east, {:.1} km south; its roads on land: {:.1} percent, from {:.1}",
                landmass.centre[0],
                landmass.centre[1],
                landmass.road_points,
                landmass.land_pixels,
                landmass.scale,
                landmass.turn_deg,
                landmass.moved_m[0] / 1000.0,
                landmass.moved_m[1] / 1000.0,
                landmass.on_land_after * 100.0,
                landmass.on_land_before * 100.0
            );
        }
    }
    let on_land = window.on_land(&points);
    if on_land < 0.9 {
        return Err(format!(
            "only {:.0} percent of the road points are on its land",
            on_land * 100.0
        ));
    }
    let real = rest.as_ref().map(|found| (&found.land, found.shown));
    let (land, fit) = Land::from_backdrop(lines, &window, &settings, real, built)
        .ok_or("the roads do not make a grid of land")?;
    println!(
        "coast: the game's picture ({} x {} px, {:.1} percent land), shifted {:.0} m east and {:.0} m south; {:.1} percent of the road points on its land; {} of {} road cells are off it, the farthest 5 percent by {:.1} km or more",
        picture.size().0,
        picture.size().1,
        window.land_share() * 100.0,
        shift[0],
        shift[1],
        on_land * 100.0,
        fit.off_land_cells,
        fit.road_cells,
        fit.off_land_p95_m / 1000.0
    );
    let world = rest.and_then(|found| {
        Some(Rest {
            land: Land::from_world(&found.land, LAND_CELL_M)?,
            seam: land.inner_box(),
            home: found.shown,
            projection: found.projection,
            data: found.data,
            outline: found.land,
        })
    });
    Ok(Ground { land, world })
}

/// A real world found under a game's picture.
struct Found {
    projection: WorldProjection,
    data: World,
    land: WorldLand,
    /// The part of the picture that shows it.
    shown: Box2,
}

/// The real world on the plane of the game, if the game's picture shows that world.
fn real_world(placement: WorldPlacement, picture: &Window, roads: Box2) -> Result<Found, String> {
    let projection =
        WorldProjection::new(placement).ok_or("the projection of the game is not one of ours")?;
    let data = World::built_in();
    let land = data.on(&projection);
    let compared = Compared::new(picture, &land);
    let shown = compared.shown(roads);
    let agreement = compared.agreement(shown);
    let [low, high] = shown;
    println!(
        "coast: {:.1} percent of the game's picture is land and sea as in the real world, from ({:.0}, {:.0}) to ({:.0}, {:.0})",
        agreement * 100.0,
        compared.at(low)[0],
        compared.at(low)[1],
        compared.at(high)[0],
        compared.at(high)[1],
    );
    if agreement < WORLD_AGREEMENT {
        return Err("it does not show the real world".to_owned());
    }
    Ok(Found {
        projection,
        data,
        land,
        shown: (compared.at(low), compared.at(high)),
    })
}

/// Where a picture has land and sea as the real world has, on a coarse grid over it.
struct Compared {
    origin: [f64; 2],
    size: [usize; 2],
    same: Vec<bool>,
}

/// The first column and row of a part of the grid, and those after its last.
type Cells = [[usize; 2]; 2];

impl Compared {
    fn new(picture: &Window, world: &WorldLand) -> Self {
        let (origin, hi) = picture.bounds();
        let size =
            [0, 1].map(|k| ((hi[k] - origin[k]) / COMPARED_EVERY_M).floor().max(1.0) as usize);
        let same = world
            .cells(origin, COMPARED_EVERY_M, size[0], size[1])
            .iter()
            .enumerate()
            .map(|(k, land)| {
                let middle = |n: usize| (n as f64 + 0.5) * COMPARED_EVERY_M;
                let x = origin[0] + middle(k % size[0]);
                picture.land_at(x, origin[1] + middle(k / size[0])) == *land
            })
            .collect();
        Self { origin, size, same }
    }

    /// The game position of a corner of the grid.
    fn at(&self, corner: [usize; 2]) -> [f64; 2] {
        [0, 1].map(|k| self.origin[k] + corner[k] as f64 * COMPARED_EVERY_M)
    }

    /// The part of the picture that shows the real world. A picture can be larger
    /// than what is painted on it: its land then ends in a straight line and the rest is
    /// sea. So every side is moved in to where the most cells agree, a cell that
    /// does not counting as much against the rest as the share asked for allows. The
    /// roads stay inside, with room for the coast to turn into the world's.
    fn shown(&self, roads: Box2) -> Cells {
        const ROOM_M: f64 = 10_000.0;
        const MISS: f64 = WORLD_AGREEMENT / (1.0 - WORLD_AGREEMENT);
        let cell = |v: f64, k: usize| {
            ((v - self.origin[k]) / COMPARED_EVERY_M).clamp(0.0, self.size[k] as f64)
        };
        let least = [
            [0, 1].map(|k| cell(roads.0[k] - ROOM_M, k).floor() as usize),
            [0, 1].map(|k| cell(roads.1[k] + ROOM_M, k).ceil() as usize),
        ];
        let mut shown = [[0, 0], self.size];
        loop {
            let before = shown;
            for axis in 0..2 {
                // What each line across the axis adds, inside the other two sides.
                let worth = |line: usize| -> f64 {
                    (shown[0][1 - axis]..shown[1][1 - axis])
                        .map(|other| {
                            let (i, j) = if axis == 0 {
                                (line, other)
                            } else {
                                (other, line)
                            };
                            if self.same[j * self.size[0] + i] {
                                1.0
                            } else {
                                -MISS
                            }
                        })
                        .sum()
                };
                // How many lines to drop so that those dropped add up to the least.
                let drop = |lines: &mut dyn Iterator<Item = usize>| -> usize {
                    let (mut sum, mut best, mut dropped) = (0.0, 0.0, 0);
                    for (n, line) in lines.enumerate() {
                        sum += worth(line);
                        if sum < best {
                            (best, dropped) = (sum, n + 1);
                        }
                    }
                    dropped
                };
                let (from, to) = (shown[0][axis], shown[1][axis]);
                let low = drop(&mut (from..least[0][axis].max(from)));
                let high = drop(&mut (least[1][axis].min(to)..to).rev());
                shown[0][axis] += low;
                shown[1][axis] -= high;
            }
            if shown == before {
                return shown;
            }
        }
    }

    /// The share of the cells of a part that agree.
    fn agreement(&self, [low, high]: Cells) -> f64 {
        let (mut same, mut all) = (0, 0);
        for j in low[1]..high[1] {
            for i in low[0]..high[0] {
                all += 1;
                same += usize::from(self.same[j * self.size[0] + i]);
            }
        }
        f64::from(same as u32) / f64::from(all.max(1) as u32)
    }
}

/// The picture the game draws under its map and where the definitions put it.
pub(super) struct GameBackdrop {
    picture: Backdrop,
    editor_scale: bool,
    /// Where the game puts the real world, or why that is not known.
    world: Result<WorldPlacement, String>,
}

pub(super) fn game_backdrop(vfs: &mut scs_vfs::Vfs) -> Result<GameBackdrop, String> {
    let text = |vfs: &mut scs_vfs::Vfs, path: &str| -> Result<String, String> {
        let bytes = vfs
            .read(path)
            .map_err(|e| format!("{path} cannot be read: {e}"))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    // Some mods put these in an included file. Prefer direct definitions so a
    // lower-priority include cannot override a mod's complete map_data.sii.
    let ui_map = format!(
        "{}\n{}",
        text(vfs, "def/map_data.sii")?,
        text(vfs, "def/map_data/ui_map.sui").unwrap_or_default()
    );
    let center = definition_pair(&ui_map, "ui_map_center")?;
    let size_km = definition_pair(&ui_map, "ui_map_size")?;
    let size_m = size_km.map(|km| km * 1000.0);
    let editor_scale = map_camera_matches(&ui_map, center, size_m);
    let (placement, world) = if editor_scale {
        let why = "it is not a picture of the real world".to_owned();
        (Placement { center, size_m }, Err(why))
    } else {
        let climate = text(vfs, "def/climate.sii")?;
        (
            Placement::from_world(center, size_km, definition_pair(&climate, "map_factor")?),
            world_placement(&climate),
        )
    };
    let picture = match backdrop_from_tiles(vfs, placement) {
        Ok(backdrop) => Ok(backdrop),
        Err(tiles) => backdrop_texture(vfs, "material/ui/map/map.tobj", placement)
            .map_err(|file| format!("{tiles}; as one file, {file}")),
    }?;
    let picture = if editor_scale {
        picture.with_border_sea()?
    } else {
        picture
    };
    Ok(GameBackdrop {
        picture,
        editor_scale,
        world,
    })
}

/// How the game's `climate.sii` puts the real world on its map. The comment in
/// that file has the two numbers of `map_offset` the other way round: the cities
/// are where they should be only with the first one east.
fn world_placement(climate: &str) -> Result<WorldPlacement, String> {
    let projection = definition_value(climate, "map_projection").unwrap_or("none");
    if projection != "lambert_conic" {
        return Err(format!("the projection of the game is {projection}"));
    }
    let number = |key: &str| {
        definition_value(climate, key)
            .and_then(|v| v.parse::<f64>().ok())
            .ok_or_else(|| format!("{key} is not in the definitions"))
    };
    Ok(WorldPlacement {
        // Spelled so in the game.
        parallels: [number("standard_paralel_1")?, number("standard_paralel_2")?],
        origin: definition_pair(climate, "map_origin")?,
        offset: definition_pair(climate, "map_offset").unwrap_or([0.0; 2]),
        factor: definition_pair(climate, "map_factor")?,
    })
}

/// A standalone map can give the image's exact edges as camera limits, as
/// Grand Utopia does. In this case its size is in editor kilometers, even if
/// the base game's climate definition is still present.
fn map_camera_matches(ui_map: &str, center: [f64; 2], size_m: [f64; 2]) -> bool {
    let (Ok(min), Ok(max)) = (
        definition_pair(ui_map, "ui_map_camera_min"),
        definition_pair(ui_map, "ui_map_camera_max"),
    ) else {
        return false;
    };
    (0..2).all(|axis| {
        let half = size_m[axis] / 2.0;
        half > 0.0
            && min[axis] < max[axis]
            && (min[axis] - (center[axis] - half)).abs() <= 1.0
            && (max[axis] - (center[axis] + half)).abs() <= 1.0
    })
}

/// The four tiles `map0` to `map3`, numbered down the first column and then the second.
fn backdrop_from_tiles(vfs: &mut scs_vfs::Vfs, placement: Placement) -> Result<Backdrop, String> {
    let tile =
        |vfs: &mut _, n| backdrop_texture(vfs, &format!("material/ui/map/map{n}.tobj"), placement);
    Backdrop::from_tiles(
        [tile(vfs, 0)?, tile(vfs, 1)?, tile(vfs, 2)?, tile(vfs, 3)?],
        placement,
    )
}

/// An archive texture or, for a plain `.tobj` file, the DDS file it names.
fn backdrop_texture(
    vfs: &mut scs_vfs::Vfs,
    path: &str,
    placement: Placement,
) -> Result<Backdrop, String> {
    if let Ok(tobj) = vfs.read(path) {
        let path = texture_path(&tobj).ok_or_else(|| format!("{path} names no texture"))?;
        let file = vfs
            .read(&path)
            .map_err(|e| format!("{path} cannot be read: {e}"))?;
        return Backdrop::from_dds(file, placement).map_err(|e| format!("{path}: {e}"));
    }
    let texture = vfs
        .read_large_texture(path, 64 << 20)
        .map_err(|e| format!("{path}: {e}"))?;
    Backdrop::from_rgba(
        texture.width as usize,
        texture.height as usize,
        texture.rgba,
        placement,
    )
}

/// The two numbers of the first line `key: (a, b)` of a definition file.
fn definition_pair(text: &str, key: &str) -> Result<[f64; 2], String> {
    definition_values(text, key)
        .find_map(|rest| {
            let inside = rest.strip_prefix('(')?.split(')').next()?;
            let mut numbers = inside.split(',').map(|v| v.trim().parse::<f64>().ok());
            Some([numbers.next()??, numbers.next()??])
        })
        .ok_or_else(|| format!("{key} is not in the definitions"))
}

/// What follows `key:` on its first line.
fn definition_value<'a>(text: &'a str, key: &'a str) -> Option<&'a str> {
    definition_values(text, key).next()
}

/// What follows `key:` on every line that has it; text after `//` or `#` on a
/// line is a comment.
fn definition_values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    text.lines()
        .map(|l| {
            l.split(['#'])
                .next()
                .unwrap_or("")
                .split("//")
                .next()
                .unwrap_or("")
                .trim()
        })
        .filter_map(move |l| l.strip_prefix(key))
        .filter_map(|rest| rest.trim_start().strip_prefix(':'))
        .map(str::trim)
}

/// The path of the `.dds` a `.tobj` names (the game keeps it as plain text).
fn texture_path(tobj: &[u8]) -> Option<String> {
    let end = tobj
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b".dds"))?
        + 4;
    let start = tobj[..end]
        .iter()
        .rposition(|b| !(b.is_ascii_graphic()))
        .map_or(0, |at| at + 1);
    let path = std::str::from_utf8(&tobj[start..end]).ok()?;
    path.starts_with('/').then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_a_definition_are_read_past_comments_and_spacing() {
        let text = "\t// map_factor: (1, 2)\n\tui_map_size:\t(5308.2, 5200.0)\t# in km\n\tui_map_center :(-13500.0,-4950.0) // editor\n\tmap_factor: (-1.71570875e-4, 1.729241463e-4)\n";
        assert_eq!(
            definition_pair(text, "ui_map_size").unwrap(),
            [5308.2, 5200.0]
        );
        assert_eq!(
            definition_pair(text, "ui_map_center").unwrap(),
            [-13500.0, -4950.0]
        );
        assert_eq!(
            definition_pair(text, "map_factor").unwrap(),
            [-1.71570875e-4, 1.729241463e-4]
        );
        assert!(definition_pair(text, "map_origin").is_err());
        assert!(definition_pair("ui_map_size: (1, x)", "ui_map_size").is_err());
        assert!(definition_pair("ui_map_size: 5", "ui_map_size").is_err());
    }

    /// The lines of the European game's `climate.sii` that place its map.
    const EUROPE: &str = "climate_profile : x {\n\tmap_projection: lambert_conic\n\tstandard_paralel_1: 37\n\tstandard_paralel_2: 65\n\tmap_origin: (50, 15)\n\tmap_offset: (16660, 4150) // z, x\n\tmap_factor: (-0.000171570875, 0.0001729241463)\n}\n";

    #[test]
    fn the_games_projection_is_read_and_puts_a_city_where_the_game_has_it() {
        let europe = world_placement(EUROPE).unwrap();
        assert_eq!(europe.offset, [16660.0, 4150.0]);
        let [x, z] = WorldProjection::new(europe).unwrap().project(13.4, 52.5);
        // Berlin: its city items are round (10900, -9900).
        assert!(
            (x - 11_000.0).abs() < 1000.0 && (z + 10_000.0).abs() < 1000.0,
            "{x} {z}"
        );

        // The American file has no offset.
        let no_offset = EUROPE.replace("map_offset", "// map_offset");
        assert_eq!(world_placement(&no_offset).unwrap().offset, [0.0, 0.0]);
        for (from, to) in [
            ("lambert_conic", "mercator"),
            ("map_projection", "other"),
            ("standard_paralel_2", "other"),
            ("map_origin", "other"),
        ] {
            assert!(
                world_placement(&EUROPE.replace(from, to)).is_err(),
                "{from}"
            );
        }
    }

    /// A picture 200 km wide of the real world as the European game places it, painted
    /// only west of `painted_to`; `mirrored` shows it the wrong way round.
    fn picture(painted_to: f64, mirrored: bool) -> Window {
        const SIDE: usize = 400;
        const PIXEL_M: f64 = 500.0;
        let projection = WorldProjection::new(world_placement(EUROPE).unwrap()).unwrap();
        let low = [-100_000.0, -100_000.0];
        let land = World::built_in()
            .on(&projection)
            .cells(low, PIXEL_M, SIDE, SIDE);
        let mut rgba = Vec::new();
        for k in 0..SIDE * SIDE {
            let (i, j) = (k % SIDE, k / SIDE);
            let from = if mirrored { SIDE - 1 - i } else { i };
            let painted = low[0] + i as f64 * PIXEL_M < painted_to;
            rgba.extend(if painted && land[j * SIDE + from] {
                [51, 51, 51, 255]
            } else {
                [156, 156, 155, 255]
            });
        }
        let placement = Placement {
            center: [0.0, 0.0],
            size_m: [200_000.0, 200_000.0],
        };
        Backdrop::from_rgba(SIDE, SIDE, rgba, placement)
            .unwrap()
            .window(low, [100_000.0, 100_000.0], 0.0)
            .unwrap()
    }

    const ROADS: Box2 = ([-30_000.0, -30_000.0], [20_000.0, 20_000.0]);

    #[test]
    fn a_picture_of_the_real_world_is_known_and_its_unpainted_side_left_out() {
        let europe = world_placement(EUROPE).unwrap();
        let whole = real_world(europe, &picture(1.0e9, false), ROADS).unwrap();
        assert_eq!(
            whole.shown,
            ([-100_000.0, -100_000.0], [100_000.0, 100_000.0])
        );
        // Painted up to 60 km east: past that its land ends in a straight line.
        let cut = real_world(europe, &picture(60_000.0, false), ROADS).unwrap();
        assert!(
            (cut.shown.1[0] - 60_000.0).abs() <= 2000.0,
            "{:?}",
            cut.shown
        );
        assert_eq!(cut.shown.0, [-100_000.0, -100_000.0]);
    }

    #[test]
    fn a_picture_of_another_world_is_told_apart() {
        let europe = world_placement(EUROPE).unwrap();
        assert!(real_world(europe, &picture(1.0e9, true), ROADS).is_err());
        // The land under the roads has to be there too, painted or not.
        assert!(real_world(europe, &picture(-60_000.0, false), ROADS).is_err());
    }

    #[test]
    fn only_countries_the_game_does_not_name_are_added_and_its_own_need_roads() {
        let projection = WorldProjection::new(world_placement(EUROPE).unwrap()).unwrap();
        let country = |name: &str, lon: f64, lat: f64, min_zoom: f64| Country {
            name: name.to_owned(),
            position: [lon, lat],
            min_zoom,
        };
        let data = World {
            land: vec![vec![vec![
                [0.0, 40.0],
                [30.0, 40.0],
                [30.0, 60.0],
                [0.0, 60.0],
            ]]],
            lakes: vec![],
            countries: vec![
                country("North Land", 10.0, 50.0, 1.7),
                country("Roadland", 15.0, 50.0, 1.7),
                country("Tiny", 100.0, -10.0, 9.0),
                country("Far Land", 100.0, 10.0, 1.7),
            ],
        };
        let outline = data.on(&projection);
        let rest = Rest {
            land: Land::from_world(&outline, 1000.0).unwrap(),
            outline,
            seam: ROADS,
            home: ROADS,
            projection,
            data,
        };
        let at = projection_of("Roadland", &rest);
        let road = Line {
            a: at,
            b: [at[0] + 100.0, at[1]],
            class: map_tiles::RoadClass::Main,
            secret: false,
            level: 0,
        };
        let place = |name: &str, rank: u8, position: [f64; 2]| Place {
            position,
            name: name.to_owned(),
            rank,
            min_zoom: 6,
        };
        let mut places = vec![
            place("Town", 1, [300_000.0, 0.0]),
            place("Nordland", 0, [at[0] + 9000.0, at[1]]),
            place("Winter", 0, [at[0] - 90_000.0, at[1]]),
            // As far from the road, but on land.
            place("Roadless", 0, [at[0], at[1] + 55_000.0]),
        ];
        let told = rest.name_countries(&mut places, &["Nordland", "north_land"], &[road]);
        assert_eq!(told, (1, 2));
        let names: Vec<(&str, u8)> = places
            .iter()
            .map(|p| (p.name.as_str(), p.min_zoom))
            .collect();
        assert_eq!(
            names,
            [
                ("Town", 6),
                ("Nordland", 5),
                ("Roadless", 5),
                ("Far Land", 4),
                ("Tiny", 8)
            ]
        );
    }

    fn projection_of(name: &str, rest: &Rest) -> [f64; 2] {
        let country = rest.data.countries.iter().find(|c| c.name == name).unwrap();
        rest.projection
            .project(country.position[0], country.position[1])
    }

    #[test]
    fn editor_scale_requires_both_camera_edges_to_match_the_picture() {
        let ui_map = "ui_map_camera_min: (2000, -15000)\nui_map_camera_max: (10000, 5000)\n";
        assert!(map_camera_matches(
            ui_map,
            [6000.0, -5000.0],
            [8000.0, 20_000.0]
        ));
        assert!(!map_camera_matches(
            ui_map,
            [6000.0, -5000.0],
            [8000.0, 21_000.0]
        ));
        assert!(!map_camera_matches(
            ui_map,
            [6000.0, -6000.0],
            [8000.0, 20_000.0]
        ));
        assert!(!map_camera_matches(
            "",
            [6000.0, -5000.0],
            [8000.0, 20_000.0]
        ));
    }

    #[test]
    fn a_tobj_names_its_texture() {
        let mut tobj = vec![
            0x01, 0x0a, 0xb1, 0x70, 0, 0, 0, 0, 0x18, 0, 0, 0, 0, 0, 0, 0,
        ];
        tobj.extend(b"/material/ui/map/map.dds");
        assert_eq!(
            texture_path(&tobj).as_deref(),
            Some("/material/ui/map/map.dds")
        );
        assert_eq!(texture_path(b"nothing here"), None);
        assert_eq!(texture_path(b"\x01material/ui/map/map.dds"), None);
    }
}
