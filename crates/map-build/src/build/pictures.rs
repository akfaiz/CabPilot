//! The points drawn as pictures: facility icons, company logos and road shields.

use crate::icons;
use map_tiles::Poi;
use scs_world::{FacilityKind, Sectors};

/// The folder of the game's map icons.
const ICON_DIR: &str = "material/ui/map";

/// What the package calls the picture of a facility kind.
fn icon_image_name(kind: &str) -> String {
    format!("facility-{kind}")
}

/// The pictures of the facility kinds in use.
#[derive(Default)]
pub(super) struct FacilityIcons {
    pub(super) images: Vec<(String, Vec<u8>)>,
    /// Kinds whose picture could not be read.
    pub(super) missing: Vec<&'static str>,
}

impl FacilityIcons {
    /// Drops pictures no point uses (after `--bounds` cut points away).
    pub(super) fn keep_used(&mut self, pois: &[Poi]) {
        let used: std::collections::HashSet<String> =
            pois.iter().map(|p| icon_image_name(&p.kind)).collect();
        self.images.retain(|(name, _)| used.contains(name));
    }
}

/// The picture of the material `<dir>/<name>.mat`, as PNG in the standard size.
/// A distance field picture is drawn out in the material's colors (see `icons`);
/// a plain one is used as it is.
fn material_png(source: &mut impl LogoSource, dir: &str, name: &str) -> Option<Vec<u8>> {
    let material = source.file(&format!("{dir}/{name}.mat"))?;
    let material = icons::parse_material(&String::from_utf8_lossy(&material))?;
    let (width, height, rgba) = source.texture(&format!("{dir}/{}", material.source))?;
    let (width, height, rgba) = if material.colors.len() == 4 {
        icons::render_distance_field(&rgba, width, height, &material.colors)
    } else {
        (width, height, rgba)
    };
    icons::standard_png(width, height, &rgba)
}

/// Reads the game's icon picture of every facility kind that has a point. A kind
/// whose picture cannot be read is listed in `missing`.
pub(super) fn collect_facility_icons(pois: &[Poi], source: &mut impl LogoSource) -> FacilityIcons {
    let mut out = FacilityIcons::default();
    for kind in FacilityKind::ALL {
        if !pois.iter().any(|p| p.kind == kind.name()) {
            continue;
        }
        let name = kind.icon_material();
        match material_png(source, ICON_DIR, name) {
            Some(png) => out.images.push((icon_image_name(kind.name()), png)),
            None => out.missing.push(kind.name()),
        }
    }
    out
}

/// Company logos: a point for every company site whose logo could be read, and
/// the logos themselves as PNG, by company name.
#[derive(Default)]
pub(super) struct Logos {
    pub(super) points: Vec<Poi>,
    pub(super) images: Vec<(String, Vec<u8>)>,
    /// Companies (distinct tokens) with no readable logo.
    pub(super) without_logo: usize,
    /// The names of the first few of them, for the console.
    pub(super) missing_examples: Vec<String>,
}

impl Logos {
    /// Drops pictures no point uses (after `--bounds` cut points away).
    pub(super) fn keep_used_images(&mut self) {
        let used: std::collections::HashSet<&str> =
            self.points.iter().map(|p| p.kind.as_str()).collect();
        self.images.retain(|(name, _)| used.contains(name.as_str()));
    }
}

/// The folder of the game's small company logos, by company name.
const LOGO_DIR: &str = "material/ui/company/small";

/// The texture a logo material names: `source : "batisse.tobj"` in
/// `material/ui/company/small/batisse_base.mat`. Several companies of one group
/// share a picture this way. `None` if the material names none or names a path
/// that leaves the logo folder.
fn material_texture(material: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(material).ok()?;
    let line = text.lines().map(str::trim).find(|l| {
        l.strip_prefix("source")
            .is_some_and(|r| r.trim_start().starts_with(':'))
    })?;
    let source = line.split('"').nth(1)?.trim().trim_start_matches('/');
    let safe = !source.is_empty()
        && source.ends_with(".tobj")
        && !source
            .split('/')
            .any(|part| part.is_empty() || part == "..")
        && source
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
    safe.then(|| format!("{LOGO_DIR}/{source}"))
}

/// Where logos are read from: the mounted game files, or a stand-in in tests.
pub(super) trait LogoSource {
    /// The bytes of the file at `path`.
    fn file(&mut self, path: &str) -> Option<Vec<u8>>;
    /// The width, height and RGBA pixels of the texture at `path`.
    fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)>;
}

impl LogoSource for scs_vfs::Vfs {
    fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.read(path).ok()
    }

    fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
        self.read_texture(path)
            .ok()
            .map(|t| (t.width, t.height, t.rgba))
    }
}

/// A logo at every company site, from zoom 12. The source gives the files and
/// textures. The logo is the texture the company's material names, or
/// `<name>.tobj` when there is no material. A company whose logo is missing or
/// cannot be read is counted and left out. Sorted by name, so the same input
/// gives the same package.
pub(super) fn collect_logos(
    sites: impl Iterator<Item = (u64, [f32; 3])>,
    source: &mut impl LogoSource,
) -> Logos {
    const FIRST_ZOOM: u8 = 12;
    let mut by_company: std::collections::BTreeMap<String, Vec<[f64; 2]>> = Default::default();
    for (token, position) in sites {
        let (x, z) = (f64::from(position[0]), f64::from(position[2]));
        if x.is_finite() && z.is_finite() {
            by_company
                .entry(scs_map::token_to_string(token))
                .or_default()
                .push([x, z]);
        }
    }
    let mut out = Logos::default();
    for (name, positions) in by_company {
        let texture = source
            .file(&format!("{LOGO_DIR}/{name}.mat"))
            .and_then(|material| material_texture(&material))
            .unwrap_or_else(|| format!("{LOGO_DIR}/{name}.tobj"));
        let png = source
            .texture(&texture)
            .and_then(|(width, height, rgba)| icons::standard_png(width, height, &rgba));
        let Some(png) = png else {
            out.without_logo += 1;
            if out.missing_examples.len() < 12 {
                out.missing_examples.push(name);
            }
            continue;
        };
        out.points.extend(positions.into_iter().map(|position| Poi {
            position,
            kind: name.clone(),
            name: String::new(),
            min_zoom: FIRST_ZOOM,
        }));
        out.images.push((name, png));
    }
    out
}

/// The pictures drawn like road shields: the road overlay items by their own
/// token, and the ferry and train terminals as `port_overlay` and `train_ico`
/// (the game keeps those two with the shields), at the terminal's node.
pub(super) fn road_overlay_icons(sectors: &Sectors) -> Vec<(u64, [f32; 3])> {
    let mut out: Vec<(u64, [f32; 3])> = sectors
        .overlays
        .iter()
        .filter(|o| o.kind == scs_map::OVERLAY_ROAD)
        .map(|o| (o.token, o.position))
        .collect();
    let port = scs_map::string_to_token("port_overlay");
    let train = scs_map::string_to_token("train_ico");
    for ferry in &sectors.ferries {
        let Some(token) = (if ferry.train { train } else { port }) else {
            continue;
        };
        let position = sectors.nodes.get(&ferry.node).map_or(ferry.position, |n| {
            [
                n.position[0] as f32,
                n.position[1] as f32,
                n.position[2] as f32,
            ]
        });
        out.push((token, position));
    }
    out
}

/// The folder of the game's road shield pictures (`road_<token>.mat`).
const SHIELD_DIR: &str = "material/ui/map/road";
/// The overlay of a weigh station. Its texture is the distance field of the facility icon, but its own material calls
/// it a plain one and gives no colors, so the facility's material is read instead.
const WEIGH_OVERLAY: &str = "weigh_ico";

/// A road shield (the number of a road) at every road overlay item, from zoom
/// 12, as a point of the `logos` layer. The picture is the one the item's token
/// names: `material/ui/map/road/road_<token>.mat` and the texture it names. An
/// item with no token is not a shield; a token with no readable picture is
/// counted in `without_logo` and left out. Image names start with `road-`
/// (company names cannot hold a hyphen), so they never collide with a logo.
pub(super) fn collect_shields(
    items: impl Iterator<Item = (u64, [f32; 3])>,
    source: &mut impl LogoSource,
) -> Logos {
    const FIRST_ZOOM: u8 = 12;
    let mut by_token: std::collections::BTreeMap<String, Vec<[f64; 2]>> = Default::default();
    for (token, position) in items {
        let name = scs_map::token_to_string(token);
        let (x, z) = (f64::from(position[0]), f64::from(position[2]));
        if !name.is_empty() && x.is_finite() && z.is_finite() {
            by_token.entry(name).or_default().push([x, z]);
        }
    }
    let mut out = Logos::default();
    for (name, positions) in by_token {
        let png = if name == WEIGH_OVERLAY {
            material_png(source, ICON_DIR, FacilityKind::WeighStation.icon_material())
        } else {
            material_png(source, SHIELD_DIR, &format!("road_{name}"))
        };
        let Some(png) = png else {
            out.without_logo += 1;
            if out.missing_examples.len() < 12 {
                out.missing_examples.push(name);
            }
            continue;
        };
        let image = format!("road-{name}");
        out.points.extend(positions.into_iter().map(|position| Poi {
            position,
            kind: image.clone(),
            name: String::new(),
            min_zoom: FIRST_ZOOM,
        }));
        out.images.push((image, png));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A source holding the icon materials of two kinds: gas as a distance
    /// field (green shape, white shape), parking as a plain texture; no others.
    struct IconFiles;

    impl LogoSource for IconFiles {
        fn file(&mut self, path: &str) -> Option<Vec<u8>> {
            match path {
                "material/ui/map/gas_ico.mat" => Some(
                    b"effect : \"ui.sdf.rfx\" {\n\taux[0] : { 1.0, 1.0, 2.0, 0.0 }\n\taux[1] : { 0.0, 1.0, 0.0, 1.0 }\n\taux[2] : { 1.0, 1.0, 1.0, 1.0 }\n\taux[3] : { 0.0, 0.0, 0.0, 0.0 }\n\taux[4] : { 0.0, 0.0, 0.0, 0.0 }\n\ttexture : \"texture\" {\n\t\tsource : \"gas_ico.tobj\"\n\t}\n}\n"
                        .to_vec(),
                ),
                "material/ui/map/parking_ico.mat" => Some(
                    b"effect : \"ui.rfx\" {\n\ttexture : \"texture\" {\n\t\tsource : \"parking_ico.tobj\"\n\t}\n}\n"
                        .to_vec(),
                ),
                _ => None,
            }
        }

        fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
            match path {
                // One pixel deep inside the green shape only.
                "material/ui/map/gas_ico.tobj" => Some((1, 1, vec![255, 0, 0, 0])),
                "material/ui/map/parking_ico.tobj" => Some((1, 1, vec![10, 20, 30, 255])),
                _ => None,
            }
        }
    }

    #[test]
    fn facilities_become_icons_and_each_kind_in_use_gets_its_picture() {
        let poi = |kind: &str| Poi {
            position: [0.0, 0.0],
            kind: kind.to_owned(),
            name: String::new(),
            min_zoom: 11,
        };
        // Gas and parking are readable, weigh has no material, dealer is not in use.
        let pois = [poi("gas"), poi("gas"), poi("parking"), poi("weigh")];
        let icons = collect_facility_icons(&pois, &mut IconFiles);
        let names: Vec<_> = icons.images.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["facility-gas", "facility-parking"]);
        assert_eq!(icons.missing, ["weigh"]);
        assert!(icons.images[0].1.starts_with(&[0x89, b'P', b'N', b'G']));
        // After a cut leaves only parking, only its picture stays.
        let mut icons = icons;
        icons.keep_used(&[poi("parking")]);
        assert_eq!(icons.images.len(), 1);
        assert_eq!(icons.images[0].0, "facility-parking");
    }

    /// A source with the shield `a_a1` (plain material) and the picture `toll_ico` (a distance field, inside its
    /// blue shape), each of one pixel.
    struct ShieldFiles;

    impl LogoSource for ShieldFiles {
        fn file(&mut self, path: &str) -> Option<Vec<u8>> {
            match path {
                "material/ui/map/road/road_a_a1.mat" => Some(
                    b"effect : \"ui.rfx\" {\n\ttexture : \"texture\" {\n\t\tsource : \"road_a_a1.tobj\"\n\t}\n}\n"
                        .to_vec(),
                ),
                "material/ui/map/road/road_toll_ico.mat"
                | "material/ui/map/weigh_station_ico.mat" => Some(
                    b"effect : \"ui.sdf.rfx\" {\n\taux[0] : { 1.0, 1.0, 2.0, 0.0 }\n\taux[1] : { 0.0, 0.0, 1.0, 1.0 }\n\taux[2] : { 1.0, 1.0, 1.0, 1.0 }\n\taux[3] : { 0.0, 0.0, 0.0, 0.0 }\n\taux[4] : { 0.0, 0.0, 0.0, 0.0 }\n\ttexture : \"texture\" {\n\t\tsource : \"road_toll_ico.tobj\"\n\t}\n}\n"
                        .to_vec(),
                ),
                _ => None,
            }
        }

        fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
            match path {
                "material/ui/map/road/road_a_a1.tobj" => Some((1, 1, vec![1, 2, 3, 255])),
                "material/ui/map/road/road_toll_ico.tobj"
                | "material/ui/map/road_toll_ico.tobj" => Some((1, 1, vec![255, 0, 0, 0])),
                _ => None,
            }
        }
    }

    #[test]
    fn ferry_and_train_terminals_are_drawn_like_shields_at_their_nodes() {
        use scs_world::PlacedFerry;
        let mut sectors = Sectors::default();
        sectors.nodes.insert(
            7,
            scs_map::Node {
                uid: 7,
                position: [10.0, 0.0, 20.0],
                rotation: [1.0, 0.0, 0.0, 0.0],
                flags: 0,
            },
        );
        let ferry = |train, node| PlacedFerry {
            port: 0,
            train,
            node,
            position: [1.0, 2.0, 3.0],
        };
        sectors.ferries = vec![ferry(false, 7), ferry(true, 99)];
        let icons = road_overlay_icons(&sectors);
        let port = scs_map::string_to_token("port_overlay").unwrap();
        let train = scs_map::string_to_token("train_ico").unwrap();
        // The known node wins; an unknown one falls back to the item's position.
        assert_eq!(icons, [(port, [10.0, 0.0, 20.0]), (train, [1.0, 2.0, 3.0])]);
    }

    #[test]
    fn a_road_shield_is_drawn_at_every_item_that_names_it() {
        let token = scs_map::string_to_token;
        let items = [
            (token("a_a1").unwrap(), [1.0_f32, 0.0, 2.0]),
            (token("a_a1").unwrap(), [3.0, 0.0, 4.0]),
            (token("a_b9").unwrap(), [5.0, 0.0, 6.0]), // no picture
            (0, [7.0, 0.0, 8.0]),                      // no token: not a shield
        ];
        let shields = collect_shields(items.into_iter(), &mut ShieldFiles);
        assert_eq!(shields.without_logo, 1);
        assert_eq!(shields.missing_examples, ["a_b9"]);
        assert_eq!(shields.images.len(), 1);
        assert_eq!(shields.images[0].0, "road-a_a1");
        let at: Vec<_> = shields
            .points
            .iter()
            .map(|p| (p.kind.as_str(), p.position))
            .collect();
        assert_eq!(at, [("road-a_a1", [1.0, 2.0]), ("road-a_a1", [3.0, 4.0])]);
    }

    #[test]
    fn an_overlay_picture_kept_as_a_distance_field_gets_the_colors_of_its_material() {
        // The weigh station's own overlay material has no colors: those of its facility icon are taken.
        let items = ["toll_ico", "weigh_ico"]
            .map(|name| (scs_map::string_to_token(name).unwrap(), [1.0, 0.0, 2.0]));
        let drawn = collect_shields(items.into_iter(), &mut ShieldFiles);
        let blue = icons::standard_png(1, 1, &[0, 0, 255, 255]).unwrap();
        assert_eq!(
            drawn.images,
            [
                ("road-toll_ico".to_owned(), blue.clone()),
                ("road-weigh_ico".to_owned(), blue)
            ]
        );
    }

    #[test]
    fn a_logo_goes_to_every_site_of_its_company_and_missing_ones_are_counted() {
        let token = scs_map::string_to_token;
        let sites = [
            (token("itcc").unwrap(), [1.0, 0.0, 2.0]),
            (token("itcc").unwrap(), [5.0, 0.0, 6.0]),
            (token("nologo").unwrap(), [9.0, 0.0, 9.0]),
            (token("itcc").unwrap(), [f32::NAN, 0.0, 0.0]),
        ];
        let mut source = Files::default();
        let logos = collect_logos(sites.into_iter(), &mut source);
        assert_eq!(
            source.textures_asked,
            [
                "material/ui/company/small/itcc.tobj",
                "material/ui/company/small/nologo.tobj"
            ]
        );
        assert_eq!(logos.without_logo, 1);
        assert_eq!(logos.missing_examples, ["nologo"]);
        assert_eq!(logos.images.len(), 1);
        assert_eq!(logos.images[0].0, "itcc");
        assert!(logos.images[0].1.starts_with(&[0x89, b'P', b'N', b'G']));
        let at: Vec<_> = logos
            .points
            .iter()
            .map(|p| (p.kind.as_str(), p.position))
            .collect();
        assert_eq!(at, [("itcc", [1.0, 2.0]), ("itcc", [5.0, 6.0])]);
        // A texture of the wrong size for its bytes is a missing logo.
        let mut wrong = Files {
            texture: (2, 2, vec![0; 4]),
            ..Files::default()
        };
        let bad = collect_logos(
            [(token("itcc").unwrap(), [0.0, 0.0, 0.0])].into_iter(),
            &mut wrong,
        );
        assert_eq!((bad.points.len(), bad.without_logo), (0, 1));
    }

    /// A stand-in for the game files: textures named `*/itcc.tobj`, `*/batisse.tobj`
    /// exist, and one material is given.
    struct Files {
        material: Option<Vec<u8>>,
        texture: (u32, u32, Vec<u8>),
        textures_asked: Vec<String>,
    }

    impl Default for Files {
        fn default() -> Self {
            Self {
                material: None,
                texture: (1, 1, vec![1, 2, 3, 255]),
                textures_asked: Vec::new(),
            }
        }
    }

    impl LogoSource for Files {
        fn file(&mut self, path: &str) -> Option<Vec<u8>> {
            assert!(path.ends_with(".mat"), "{path}");
            self.material.clone()
        }

        fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
            self.textures_asked.push(path.to_owned());
            (path.ends_with("/itcc.tobj") || path.ends_with("/batisse.tobj"))
                .then(|| self.texture.clone())
        }
    }

    #[test]
    fn a_logo_material_names_the_texture_a_group_of_companies_share() {
        let token = scs_map::string_to_token;
        let material = b"effect : \"ui.rfx\" {\n\ttexture : \"texture\" {\n\t\tsource : \"batisse.tobj\"\n\t\tu_address : clamp\n\t}\n}\n";
        assert_eq!(
            material_texture(material).as_deref(),
            Some("material/ui/company/small/batisse.tobj")
        );
        let mut source = Files {
            material: Some(material.to_vec()),
            ..Files::default()
        };
        let logos = collect_logos(
            [(token("batisse_base").unwrap(), [1.0, 0.0, 2.0])].into_iter(),
            &mut source,
        );
        assert_eq!(
            source.textures_asked,
            ["material/ui/company/small/batisse.tobj"]
        );
        // The picture is stored under the company's own name.
        assert_eq!(logos.images[0].0, "batisse_base");
        // Names that leave the folder, or are not textures, are not followed.
        for bad in [
            "source : \"../../x.tobj\"",
            "source : \"a//b.tobj\"",
            "source : \"a b.tobj\"",
            "source : \"x.dds\"",
            "source : \"\"",
            "texture : \"x.tobj\"",
            "",
        ] {
            assert_eq!(material_texture(bad.as_bytes()), None, "{bad}");
        }
        assert_eq!(material_texture(&[0xff, 0xfe]), None);
    }
}
