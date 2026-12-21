//! The land and its coast: the picture the game draws under its map, or what the roads imply.

use super::options::CoastMode;
use map_tiles::{Backdrop, Land, LandSettings, Line, Placement, Route, road_networks};

/// The land of the map: the coast of the picture the game
/// draws under its map, else what the roads imply.
pub(super) fn build_land(
    mode: CoastMode,
    lines: &[Line],
    routes: &[Route],
    backdrop: Option<&Result<GameBackdrop, String>>,
) -> Result<Option<Land>, String> {
    let settings = LandSettings::default();
    if mode == CoastMode::Roads {
        println!("coast: from the roads");
    } else {
        match backdrop_land(lines, backdrop, &settings) {
            Ok(land) => return Ok(Some(land)),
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
    Ok(Land::from_lines(lines, &ferries, &settings))
}

/// The land from the picture the game draws under its map, or why
/// that cannot be: there is no picture of a kind that is read, or the roads do
/// not sit on it.
fn backdrop_land(
    lines: &[Line],
    backdrop: Option<&Result<GameBackdrop, String>>,
    settings: &LandSettings,
) -> Result<Land, String> {
    let GameBackdrop {
        picture,
        editor_scale,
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
    if *editor_scale {
        // The picture was made for these coordinates. Roads over water should
        // stay bridges instead of growing new strips of land.
        settings.geo_reach = 0.0;
    } else {
        shift = window.align(&points).shift_m;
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
    let (land, fit) = Land::from_backdrop(lines, &window, &settings)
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
    Ok(land)
}

/// The picture the game draws under its map and where the definitions put it.
pub(super) struct GameBackdrop {
    picture: Backdrop,
    editor_scale: bool,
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
    let placement = if editor_scale {
        Placement { center, size_m }
    } else {
        let climate = text(vfs, "def/climate.sii")?;
        Placement::from_world(center, size_km, definition_pair(&climate, "map_factor")?)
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

/// The two numbers of the first line `key: (a, b)` of a definition file; text after
/// `//` or `#` on a line is a comment.
fn definition_pair(text: &str, key: &str) -> Result<[f64; 2], String> {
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
        .filter_map(|l| l.strip_prefix(key))
        .filter_map(|rest| rest.trim_start().strip_prefix(':'))
        .find_map(|rest| {
            let inside = rest.trim().strip_prefix('(')?.split(')').next()?;
            let mut numbers = inside.split(',').map(|v| v.trim().parse::<f64>().ok());
            Some([numbers.next()??, numbers.next()??])
        })
        .ok_or_else(|| format!("{key} is not in the definitions"))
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
