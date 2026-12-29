//! Makes the world map that `map-tiles` carries from Natural Earth GeoJSON (see README.md).

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use map_tiles::{Border, Outline, World};
use serde_json::Value;

/// How far beside a border it is looked up what lies there, in degrees.
const BESIDE_DEGREES: f64 = 0.02;
/// What Natural Earth says of a border that nobody disputes.
const UNDISPUTED: &str = "International boundary (verify)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, out] = args.as_slice() else {
        eprintln!("usage: world-data <folder with the GeoJSON files> <world.bin>");
        return ExitCode::from(2);
    };
    match run(Path::new(folder), Path::new(out)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("world-data: {why}");
            ExitCode::from(2)
        }
    }
}

fn run(folder: &Path, out: &Path) -> Result<(), String> {
    let outlines = |name: &str| -> Result<Vec<Outline>, String> {
        let mut all = Vec::new();
        for feature in features(folder, name)? {
            all.extend(outlines_of(&feature["geometry"]).ok_or(format!("{name}: a bad shape"))?);
        }
        Ok(all)
    };
    let world = World {
        land: outlines("ne_50m_land")?,
        lakes: outlines("ne_50m_lakes")?,
        borders: borders(folder)?,
    };
    let bytes = world.to_bytes().map_err(|e| e.to_string())?;
    World::from_bytes(&bytes)?;
    std::fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "{} lands, {} lakes, {} borders: {} bytes",
        world.land.len(),
        world.lakes.len(),
        world.borders.len(),
        bytes.len()
    );
    Ok(())
}

fn features(folder: &Path, name: &str) -> Result<Vec<Value>, String> {
    let path = folder.join(format!("{name}.geojson"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut json: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    match json["features"].take() {
        Value::Array(features) => Ok(features),
        _ => Err(format!("{}: no features", path.display())),
    }
}

/// The polygons of a GeoJSON geometry, without the closing point of each ring.
fn outlines_of(geometry: &Value) -> Option<Vec<Outline>> {
    let coordinates = &geometry["coordinates"];
    match geometry["type"].as_str()? {
        "Polygon" => Some(vec![outline(coordinates)?]),
        "MultiPolygon" => coordinates.as_array()?.iter().map(outline).collect(),
        _ => None,
    }
}

fn point(p: &Value) -> Option<[f64; 2]> {
    Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?])
}

fn outline(rings: &Value) -> Option<Outline> {
    rings
        .as_array()?
        .iter()
        .map(|ring| {
            let mut ring: Vec<[f64; 2]> =
                ring.as_array()?.iter().map(point).collect::<Option<_>>()?;
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            Some(ring)
        })
        .collect()
}

/// The borders of the countries, and those of the states of the USA and the provinces of
/// Canada. The lines do not say what they are between, so it is looked up in the shapes.
fn borders(folder: &Path) -> Result<Vec<Border>, String> {
    let mut all = Vec::new();
    for (lines, shapes, code_of) in [
        (
            "ne_50m_admin_0_boundary_lines_land",
            "ne_50m_admin_0_countries",
            country_code as fn(&Value) -> Option<String>,
        ),
        (
            "ne_50m_admin_1_states_provinces_lines",
            "ne_50m_admin_1_states_provinces",
            state_code,
        ),
    ] {
        let mut lands = Vec::new();
        for feature in features(folder, shapes)? {
            if let Some(code) = code_of(&feature["properties"]) {
                for outline in
                    outlines_of(&feature["geometry"]).ok_or(format!("{shapes}: a bad shape"))?
                {
                    lands.push(Country::new(code.clone(), outline));
                }
            }
        }
        for feature in features(folder, lines)? {
            let what = &feature["properties"];
            let class = what["FEATURECLA"].as_str().or(what["featurecla"].as_str());
            if class.is_some_and(|c| c != UNDISPUTED && c != "Admin-1 boundary") {
                continue;
            }
            for points in
                lines_of(&feature["geometry"]).ok_or(format!("{lines}: a line of no kind known"))?
            {
                if let Some(sides) = sides_of(&points, &lands) {
                    all.push(Border { sides, points });
                }
            }
        }
    }
    Ok(all)
}

/// The code the games give a country. Natural Earth has none for Kosovo.
fn country_code(properties: &Value) -> Option<String> {
    if properties["ADM0_A3"] == "KOS" {
        return Some("xxk".to_owned());
    }
    let code = properties["ISO_A3_EH"].as_str()?;
    (code.len() == 3 && code != "-99").then(|| code.to_lowercase())
}

/// `usnv` for `US-NV`.
fn state_code(properties: &Value) -> Option<String> {
    let code = properties["iso_3166_2"].as_str()?;
    (code.len() == 5 && (code.starts_with("US-") || code.starts_with("CA-")))
        .then(|| code.replace('-', "").to_lowercase())
}

/// The lines of a GeoJSON geometry.
fn lines_of(geometry: &Value) -> Option<Vec<Vec<[f64; 2]>>> {
    let line = |points: &Value| points.as_array()?.iter().map(point).collect();
    let coordinates = &geometry["coordinates"];
    match geometry["type"].as_str()? {
        "LineString" => Some(vec![line(coordinates)?]),
        "MultiLineString" => coordinates.as_array()?.iter().map(line).collect(),
        _ => None,
    }
}

/// A part of a country or a state with the box round it.
struct Country {
    code: String,
    outline: Outline,
    low: [f64; 2],
    high: [f64; 2],
}

impl Country {
    fn new(code: String, outline: Outline) -> Self {
        let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in outline.iter().flatten() {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        Self {
            code,
            outline,
            low,
            high,
        }
    }

    fn holds(&self, [x, y]: [f64; 2]) -> bool {
        if x < self.low[0] || x > self.high[0] || y < self.low[1] || y > self.high[1] {
            return false;
        }
        let mut inside = false;
        for ring in &self.outline {
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    inside = !inside;
                }
            }
        }
        inside
    }
}

/// What lies left and right of a line, or `None` if that is not two countries.
fn sides_of(points: &[[f64; 2]], lands: &[Country]) -> Option<[String; 2]> {
    let most = |side: f64| {
        let mut votes: BTreeMap<&str, usize> = BTreeMap::new();
        for pair in points.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx.hypot(dy);
            if length == 0.0 {
                continue;
            }
            let beside = BESIDE_DEGREES * side / length;
            let at = [
                f64::midpoint(a[0], b[0]) - dy * beside,
                f64::midpoint(a[1], b[1]) + dx * beside,
            ];
            for land in lands.iter().filter(|land| land.holds(at)) {
                *votes.entry(&land.code).or_default() += 1;
            }
        }
        (votes.into_iter())
            .max_by_key(|(_, votes)| *votes)
            .map(|(code, _)| code.to_owned())
    };
    let sides = [most(1.0)?, most(-1.0)?];
    (sides[0] != sides[1]).then_some(sides)
}
