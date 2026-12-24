//! Makes the world map that `map-tiles` carries from Natural Earth GeoJSON (see README.md).

use std::path::Path;
use std::process::ExitCode;

use map_tiles::{Country, Outline, World};
use serde_json::Value;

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
    let mut countries = Vec::new();
    for feature in features(folder, "ne_50m_admin_0_countries")? {
        let of = &feature["properties"];
        // A glacier two countries claim is in the list, and is no country.
        if of["NAME_EN"] == "Siachen Glacier" {
            continue;
        }
        let number = |key: &str| of[key].as_f64().ok_or(format!("a country has no {key}"));
        countries.push(Country {
            name: of["NAME_EN"]
                .as_str()
                .ok_or("a country has no NAME_EN")?
                .to_owned(),
            position: [number("LABEL_X")?, number("LABEL_Y")?],
            min_zoom: number("MIN_LABEL")?,
        });
    }
    let world = World {
        land: outlines("ne_50m_land")?,
        lakes: outlines("ne_50m_lakes")?,
        countries,
    };
    let bytes = world.to_bytes().map_err(|e| e.to_string())?;
    World::from_bytes(&bytes)?;
    std::fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "{} lands, {} lakes, {} countries: {} bytes",
        world.land.len(),
        world.lakes.len(),
        world.countries.len(),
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

fn outline(rings: &Value) -> Option<Outline> {
    let point = |p: &Value| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?]);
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
