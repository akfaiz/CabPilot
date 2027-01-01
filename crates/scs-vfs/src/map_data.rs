//! Whether a mod has anything that a map is built from.
//!
//! A sound, truck or weather mod changes nothing on the map, so an update of one must
//! not make a built map count as another. What counts here is what the map builder reads;
//! a new kind of file that it reads has to be added. In doubt a mod counts.

use scs_archive::{Archive, KNOWN_ROOTS};

/// The files of `def/world` that are read, by how their names begin.
const WORLD_FILES: &[&str] = &[
    "model.",
    "prefab",
    "road_look",
    "semaphore_profile",
    "sign.",
    "terrain_material.",
    "terrain_profile.",
    "traffic_lane",
];

/// Folders of which every file counts. Of the translations, those of a module do not: see [`file_counts`].
const WHOLE: &[&str] = &[
    "def/city",
    "def/company",
    "def/country",
    "def/ferry",
    "def/map_data",
    "def/photo_album",
    "locale/en_us",
    "map",
    "material/ui/company",
    "material/ui/map",
];

/// Large folders with no file that counts.
const NOTHING: &[&str] = &["automat", "sound", "unit", "vehicle"];

/// Where the materials of the ground lie. They tell what is water.
const GROUND: &[&str] = &[
    "material/ground",
    "material/road",
    "material/terrain",
    "material/water",
    "umatlib",
];

/// Whether `path` is `folder` or lies in it.
fn within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether the geometry at `path` is one that is looked at: that of a building, for its
/// outline, or of a sign or speed camera.
fn geometry_counts(path: &str) -> bool {
    let (folders, _) = path.rsplit_once('/').unwrap_or_default();
    folders
        .split('/')
        .any(|folder| folder.starts_with("building") || folder.starts_with("sign"))
        || path.contains("panorama/") && path.contains("building")
        || path.contains("speedcam")
        || path.contains("speed_cam")
}

/// Whether the map builder may read the file at `path` for something that is on the map.
///
/// It reads two kinds of file that do not count here. The translations of a module
/// (`local_module.<name>.sii`) have the texts of that mod, such as a truck's, and the game's own come first.
/// Geometry and materials in other places than the usual ones are read only if a definition names
/// them, and the mod with that definition counts for it.
fn file_counts(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    if path.starts_with("locale/en_us/local_module.") {
        return false;
    }
    if WHOLE.iter().any(|folder| within(&path, folder)) {
        return true;
    }
    if let Some(name) = path.strip_prefix("def/world/") {
        return WORLD_FILES.iter().any(|start| name.starts_with(start));
    }
    if let Some(name) = path.strip_prefix("def/") {
        return ["city", "company", "map_data", "climate.sii"]
            .iter()
            .any(|start| name.starts_with(start) && !name.contains('/'));
    }
    path.ends_with(".ppd")
        || path.ends_with(".pmg") && geometry_counts(&path)
        || path.ends_with(".mat") && GROUND.iter().any(|folder| within(&path, folder))
}

/// Whether `archive`, seen from its root, has a file that the map builder may read. Only
/// listings are looked at. One that cannot be read counts, as does an archive with no folder
/// to begin at.
pub(crate) fn carries_map_data(archive: &mut dyn Archive) -> bool {
    // Many mods have no listing of their root or of a folder above the ones they have.
    let mut folders: Vec<String> = [""]
        .iter()
        .chain(KNOWN_ROOTS)
        .chain(WHOLE)
        .chain(&["def/world"])
        .filter(|folder| archive.is_directory(folder))
        .map(|folder| (*folder).to_owned())
        .collect();
    if folders.is_empty() {
        return true;
    }
    let mut seen = std::collections::HashSet::new();
    while let Some(folder) = folders.pop() {
        let lower = folder.to_ascii_lowercase();
        if NOTHING.iter().any(|nothing| within(&lower, nothing)) || !seen.insert(folder.clone()) {
            continue;
        }
        let Ok(listing) = archive.list(&folder) else {
            return true;
        };
        let inside = |name: &String| match folder.as_str() {
            "" => name.clone(),
            folder => format!("{folder}/{name}"),
        };
        if listing.files.iter().any(|name| file_counts(&inside(name))) {
            return true;
        }
        folders.extend(listing.dirs.iter().map(inside));
    }
    false
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write as _};

    use scs_archive::{Limits, ZipFs};
    use zip::write::{SimpleFileOptions, ZipWriter};

    use super::*;

    fn carries(files: &[&str]) -> bool {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for name in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        carries_map_data(&mut ZipFs::new(Cursor::new(bytes), Limits::default()).unwrap())
    }

    #[test]
    fn sound_truck_and_weather_mods_carry_none() {
        // A sound pack has files in `def/world` too, of things that are not on the map.
        assert!(!carries(&[
            "manifest.sii",
            "img.jpg",
            "def/camera/units.sii",
            "def/vehicle/truck/a/sound/interior.sii",
            "def/world/mover.sii",
            "def/world/semaphore_model.sii",
            "def/world/sound_item_data.sii",
            "material/ui/accessory/a.mat",
            "sound/world/rain.bank",
            "sound_pack/empty.pmg",
        ]));
        assert!(!carries(&[
            "automat/aa/aabb.mat",
            "def/vehicle/truck/a/data.sii",
            "locale/en_us/local_module.a.sii",
            "model/vehicle/trailer/a.pmg",
            "unit/hookup/a.pmg",
            "vehicle/truck/a/a.pmg",
            "vehicle/truck/a/a.mat",
        ]));
        assert!(!carries(&[
            "def/climate/default/nice.sii",
            "def/game_data.sii",
            "material/environment/rain/a.mat",
            "model/skybox/nice/a.pmg",
        ]));
    }

    #[test]
    fn one_file_that_the_map_is_built_from_is_enough() {
        for path in [
            "map/europe/sec+0000+0000.base",
            "map/europe.mbd",
            "def/city.mod.sii",
            "def/city/lyon.sui",
            "def/climate.sii",
            "def/company/itcc.sui",
            "def/country/france/speed_limits.sii",
            "def/ferry/connection/a.sii",
            "def/map_data.sii",
            "def/photo_album/landmarks.sui",
            "def/world/model.mod.sii",
            "def/world/prefab.mod.sii",
            "def/world/road_look.sii",
            "def/world/semaphore_profile.sii",
            "def/world/sign.mod.sii",
            "def/world/terrain_material.sii",
            "def/world/terrain_profile.sii",
            "def/world/traffic_lane.sii",
            "locale/en_us/local.sii",
            "locale/en_us/local.override.sii",
            "material/terrain/water/a.mat",
            "material/ui/company/small/itcc.dds",
            "material/ui/map/map0.tobj",
            "umatlib/water/a.mat",
            "model/building/house/a.pmg",
            "model/panorama/lyon/building_a.pmg",
            "model/sign/traffic/a.pmg",
            "model2/speedcamera/a.pmg",
            "prefab2/cross/a.ppd",
            "a_folder_of_its_own/road.ppd",
            "Def/World/Prefab.sii",
        ] {
            assert!(carries(&["manifest.sii", "sound/a.bank", path]), "{path}");
        }
    }

    #[test]
    fn an_archive_with_nothing_to_look_at_counts() {
        // As one whose names are not listed.
        struct Blind;
        impl Archive for Blind {
            fn fork(&self) -> Box<dyn Archive> {
                Box::new(Blind)
            }
            fn format(&self) -> scs_archive::Format {
                scs_archive::Format::Zip
            }
            fn exists(&self, _: &str) -> bool {
                false
            }
            fn is_directory(&self, _: &str) -> bool {
                false
            }
            fn read(&mut self, path: &str) -> Result<Vec<u8>, scs_archive::ArchiveError> {
                Err(scs_archive::ArchiveError::NotFound(path.to_owned()))
            }
            fn list(
                &mut self,
                path: &str,
            ) -> Result<scs_archive::DirListing, scs_archive::ArchiveError> {
                Err(scs_archive::ArchiveError::NotFound(path.to_owned()))
            }
            fn walk_files(&mut self, _: &str) -> Result<Vec<String>, scs_archive::ArchiveError> {
                Ok(Vec::new())
            }
            fn hidden_names(&self) -> usize {
                0
            }
        }
        assert!(carries_map_data(&mut Blind));
    }
}
