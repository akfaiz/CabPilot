//! What the map is drawn from: the tablet's own style and glyphs, compiled in,
//! and the archives of the opened package, read by range through `map-tiles`.
//!
//! The renderer asks for everything by URL. Every address in the style is one of
//! ours, and a request for any other is answered here with "not found", so
//! nothing the renderer does reaches the network or another file.

use std::sync::Arc;

use map_tiles::{Archive, PmtilesPackage};
use mln_rs::mln_engine::storage::response::{Reason, ResourceError};
use mln_rs::mln_engine::storage::{Kind, Resource, Response};
use mln_rs::mln_style::bitmap::PremultipliedImage;
use mln_rs::mln_style::image::StyleImage;
use mln_rs::{ResourceProvider, ResourceRequest};
use serde_json::Value;

use crate::settings::MapType;

const LIGHT: &str = include_str!("../../../../../android/app/src/main/assets/styles/light.json");
const DARK: &str = include_str!("../../../../../android/app/src/main/assets/styles/dark.json");

/// The glyph ranges the tablet carries, by the end of their address.
macro_rules! glyphs {
    ($($range:literal),* $(,)?) => {
        &[$((
            concat!("NotoSans-Bold/", $range, ".pbf"),
            include_bytes!(concat!(
                "../../../../../android/app/src/main/assets/glyphs/NotoSans-Bold/",
                $range,
                ".pbf"
            )),
        )),*]
    };
}
const GLYPHS: &[(&str, &[u8])] = glyphs![
    "0-255",
    "256-511",
    "512-767",
    "768-1023",
    "1024-1279",
    "7680-7935",
    "8192-8447",
];

const GLYPHS_URL: &str = "asset://glyphs/";
const PMTILES: &str = "pmtiles://";
const MAP_URL: &str = "cabpilot://map";
const HEIGHTS_URL: &str = "cabpilot://heights";
/// The source with the heights of the ground, which a package may lack.
const HEIGHTS_SOURCE: &str = "heights";
/// The layer that shades the slopes.
pub const HILLSHADE_LAYER: &str = "hillshade";
/// The layers of the ground that not every type of the map shows, and whether `map_type` does.
#[must_use]
pub fn ground_layers(map_type: MapType) -> [(&'static str, bool); 4] {
    let plain = map_type == MapType::Plain;
    [
        ("land-plain", plain),
        ("land", !plain),
        ("contours", !plain),
        (HILLSHADE_LAYER, map_type == MapType::Terrain),
    ]
}

/// What the styles put before the name of a picture.
const PICTURE_PREFIX: &str = "logo-";
/// Most pictures kept, as the tablet keeps: a map holds about a thousand, one of a large mod two.
const MAX_PICTURES: usize = 4_000;
/// The longest side of a picture that is decoded: the game's are 128 pixels.
const MAX_SIDE: u32 = 512;
/// A picture's pixels for each logical pixel at an icon size of 1.
const PICTURE_RATIO: f32 = 1.0 / 0.6;

/// The tablet's style with this package's archives in it.
pub fn style(dark: bool, has_heights: bool) -> Result<String, String> {
    let template = if dark { DARK } else { LIGHT };
    let mut style: Value = serde_json::from_str(template).map_err(|error| error.to_string())?;
    let sources = &mut style["sources"];
    sources["map"]["url"] = format!("{PMTILES}{MAP_URL}").into();
    if has_heights {
        sources[HEIGHTS_SOURCE]["url"] = format!("{PMTILES}{HEIGHTS_URL}").into();
    } else {
        if let Some(sources) = sources.as_object_mut() {
            sources.remove(HEIGHTS_SOURCE);
        }
        if let Some(layers) = style["layers"].as_array_mut() {
            layers.retain(|layer| layer["source"] != HEIGHTS_SOURCE);
        }
    }
    Ok(style.to_string())
}

/// The package's pictures, decoded. One that cannot be read is left out: its places draw without it.
pub fn pictures(package: &PmtilesPackage) -> Vec<StyleImage> {
    package
        .image_names()
        .take(MAX_PICTURES)
        .filter_map(|name| picture(package, name))
        .collect()
}

fn picture(package: &PmtilesPackage, name: &str) -> Option<StyleImage> {
    let png = package.image(name).ok().flatten().filter(|png| fits(png))?;
    let pixels: PremultipliedImage = mln_rs::mln_engine::image::decode_image(&png).ok()?;
    let mut image = StyleImage::new(
        format!("{PICTURE_PREFIX}{name}"),
        pixels,
        PICTURE_RATIO,
        false,
        Vec::new(),
        Vec::new(),
        None,
        None,
        None,
    )
    .ok()?;
    // Else the map drops it when the view leaves its places, and has to be given it again.
    image.keep_unused = true;
    Some(image)
}

/// True for a PNG whose size, as its header says, is one worth decoding.
fn fits(png: &[u8]) -> bool {
    let side = |at: usize| {
        png.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_be_bytes)
    };
    png.starts_with(b"\x89PNG")
        && [16, 20]
            .into_iter()
            .all(|at| side(at).is_some_and(|side| (1..=MAX_SIDE).contains(&side)))
}

/// Answers the renderer's requests from the package and the glyphs.
pub struct PackageResources(pub Arc<PmtilesPackage>);

impl ResourceProvider for PackageResources {
    /// All but the address of an archive as a whole: the renderer takes that apart
    /// into requests for ranges of it, and those come here.
    fn serves(&self, _: Kind, url: &str) -> bool {
        !url.starts_with(PMTILES)
    }

    fn request(&self, request: ResourceRequest) {
        let response = answer(&self.0, request.resource());
        // An error here says that the renderer no longer wants the answer.
        let _ = request.respond(response);
    }
}

fn answer(package: &PmtilesPackage, resource: &Resource) -> Response {
    if let Some(glyphs) = resource.url.strip_prefix(GLYPHS_URL) {
        return GLYPHS.iter().find(|(name, _)| *name == glyphs).map_or_else(
            || Response::not_found("no such glyphs"),
            |(_, bytes)| Response::ok(Arc::new(bytes.to_vec())),
        );
    }
    let archive = match resource.url.as_str() {
        MAP_URL => Archive::Map,
        HEIGHTS_URL => Archive::Heights,
        _ => return Response::not_found("not part of the map"),
    };
    let Some((first, last)) = resource.data_range else {
        return Response::not_found("an archive is read by range");
    };
    match package.archive_range(archive, first, last) {
        Ok(Some(bytes)) => Response::ok(Arc::new(bytes)),
        Ok(None) => Response::not_found("the package has no such archive"),
        Err(error) => Response::error(ResourceError::new(Reason::Other, error.to_string())),
    }
}

/// The color of the sea in the style, 0xRRGGBB: what shows before the first picture and past its edge.
#[must_use]
pub const fn sea(dark: bool) -> u32 {
    if dark { 0x0a1621 } else { 0xc9dfee }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(dark: bool, has_heights: bool) -> Value {
        serde_json::from_str(&style(dark, has_heights).unwrap()).unwrap()
    }

    #[test]
    fn the_tablets_styles_name_nothing_but_the_package_and_the_glyphs() {
        for dark in [false, true] {
            let style = parsed(dark, true);
            assert_eq!(style["sources"]["map"]["url"], "pmtiles://cabpilot://map");
            assert_eq!(
                style["sources"]["heights"]["url"],
                "pmtiles://cabpilot://heights"
            );
            assert_eq!(style["glyphs"], "asset://glyphs/{fontstack}/{range}.pbf");
            assert!(style.get("sprite").is_none());
            assert!(!style.to_string().contains("{{"), "a placeholder is left");
            assert!(!style.to_string().contains("http"));
        }
    }

    #[test]
    fn the_layer_that_shades_the_slopes_is_all_that_reads_the_heights() {
        for dark in [false, true] {
            let style = parsed(dark, true);
            let layers = style["layers"].as_array().unwrap().iter();
            let of_heights: Vec<&Value> = layers
                .filter(|layer| layer["source"] == HEIGHTS_SOURCE)
                .map(|layer| &layer["id"])
                .collect();
            assert_eq!(of_heights, [HILLSHADE_LAYER]);
        }
    }

    #[test]
    fn every_layer_of_the_ground_is_shown_by_a_type_and_hidden_by_another() {
        let shown = |map_type| -> Vec<&str> {
            let layers = ground_layers(map_type).into_iter();
            layers.filter(|(_, on)| *on).map(|(id, _)| id).collect()
        };
        assert_eq!(shown(MapType::Plain), ["land-plain"]);
        assert_eq!(shown(MapType::Elevation), ["land", "contours"]);
        assert_eq!(shown(MapType::Terrain), ["land", "contours", "hillshade"]);
        for dark in [false, true] {
            let style = parsed(dark, true);
            let layers = style["layers"].as_array().unwrap();
            for (id, _) in ground_layers(MapType::Plain) {
                assert!(layers.iter().any(|layer| layer["id"] == id), "{id}");
            }
        }
    }

    #[test]
    fn a_package_without_heights_has_no_layer_that_reads_them() {
        let style = parsed(false, false);
        assert!(style["sources"].get("heights").is_none());
        let layers = style["layers"].as_array().unwrap();
        assert!(!layers.is_empty());
        assert!(layers.iter().all(|layer| layer["source"] != "heights"));
    }

    #[test]
    fn the_sea_is_the_background_of_the_style() {
        for dark in [false, true] {
            let style = parsed(dark, true);
            let background = style["layers"][0]["paint"]["background-color"].clone();
            assert_eq!(background, format!("#{:06x}", sea(dark)));
        }
    }

    #[test]
    fn every_glyph_range_of_the_tablet_is_compiled_in() {
        let folder = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../android/app/src/main/assets/glyphs/NotoSans-Bold"
        );
        let on_disk = std::fs::read_dir(folder).unwrap().count();
        assert_eq!(on_disk, GLYPHS.len());
    }

    #[test]
    fn only_a_png_of_a_sensible_size_is_decoded() {
        let png = |width: u32, height: u32| {
            let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            bytes.extend(width.to_be_bytes());
            bytes.extend(height.to_be_bytes());
            bytes
        };
        assert!(fits(&png(128, 64)));
        assert!(!fits(&png(0, 64)));
        assert!(!fits(&png(128, MAX_SIDE + 1)));
        assert!(!fits(b"\x89PNG"));
        assert!(!fits(b"GIF89a"));
    }
}
