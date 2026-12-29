//! The command line of `map-build build`.

use cabpilot_protocol::builder::MapPart;
use scs_world::mounting::Sources;
use std::path::PathBuf;

/// Where the coast comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CoastMode {
    /// The picture the game draws under its map if the roads sit on it, else the
    /// roads.
    Auto,
    /// The picture the game draws under its map, or an error if there is none or
    /// the roads do not sit on it.
    Background,
    /// What the roads imply, always.
    Roads,
}

impl CoastMode {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Background => "background",
            Self::Roads => "roads",
        }
    }
}

pub(super) struct Options {
    pub(super) coast: CoastMode,
    pub(super) min_zoom: Option<u8>,
    pub(super) game: String,
    pub(super) out: PathBuf,
    pub(super) sources: Sources,
    pub(super) dir: String,
    pub(super) bounds: Option<[f64; 4]>,
    pub(super) max_zoom: Option<u8>,
    pub(super) module: String,
    /// What is left out of the map, in the order of [`MapPart::ALL`].
    pub(super) without: Vec<MapPart>,
}

impl Options {
    pub(super) fn has(&self, part: MapPart) -> bool {
        !self.without.contains(&part)
    }
}

pub(super) fn parse(args: &[String]) -> Result<Options, String> {
    let mut game = None;
    let mut out = None;
    let mut sources = Sources::default();
    let mut dir = "map/europe".to_owned();
    let mut bounds = None;
    let mut max_zoom = None;
    let mut min_zoom = None;
    let mut module = "europe".to_owned();
    let mut coast = CoastMode::Auto;
    let mut without = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| iter.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value("--out")?)),
            "--user-dir" => sources.user_dir = Some(value("--user-dir")?),
            "--profile" => sources.profile = Some(value("--profile")?),
            "--profile-file" => sources.profile_file = Some(value("--profile-file")?),
            "--dir" => dir = value("--dir")?,
            "--module" => module = value("--module")?,
            "--max-zoom" => {
                max_zoom = Some(
                    value("--max-zoom")?
                        .parse::<u8>()
                        .map_err(|e| format!("--max-zoom: {e}"))?,
                );
            }
            "--min-zoom" => {
                min_zoom = Some(
                    value("--min-zoom")?
                        .parse::<u8>()
                        .map_err(|e| format!("--min-zoom: {e}"))?,
                );
            }
            "--bounds" => bounds = Some(parse_bounds(&value("--bounds")?)?),
            "--without" => without = parse_parts(&value("--without")?)?,
            "--coast" => {
                coast = match value("--coast")?.as_str() {
                    "auto" => CoastMode::Auto,
                    "background" => CoastMode::Background,
                    "roads" => CoastMode::Roads,
                    other => {
                        return Err(format!("--coast: {other} is not auto, background or roads"));
                    }
                };
            }
            other if !other.starts_with("--") && game.is_none() => game = Some(other.to_owned()),
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    if sources.user_dir.is_none() || sources.profile.is_none() || sources.profile_file.is_none() {
        return Err("--user-dir, --profile and --profile-file are needed".into());
    }
    Ok(Options {
        coast,
        min_zoom,
        game: game.ok_or("a game folder is needed")?,
        out: out.ok_or("--out <package.pmtiles> is needed")?,
        sources,
        dir,
        bounds,
        max_zoom,
        module,
        without,
    })
}

/// The parts named in `text`, with commas between.
fn parse_parts(text: &str) -> Result<Vec<MapPart>, String> {
    let named: Vec<MapPart> = text
        .split(',')
        .map(|code| {
            MapPart::from_code(code.trim()).ok_or_else(|| {
                let all = MapPart::join(&MapPart::ALL).replace(',', ", ");
                format!("--without: {code} is none of {all}")
            })
        })
        .collect::<Result<_, _>>()?;
    let all = MapPart::ALL.into_iter();
    Ok(all.filter(|part| named.contains(part)).collect())
}

fn parse_bounds(text: &str) -> Result<[f64; 4], String> {
    let parts: Vec<f64> = text
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("--bounds: {e}"))?;
    match parts.as_slice() {
        [x0, z0, x1, z1] if x0 < x1 && z0 < z1 && parts.iter().all(|v| v.is_finite()) => {
            Ok([*x0, *z0, *x1, *z1])
        }
        _ => Err("--bounds needs minx,minz,maxx,maxz with min below max".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_left_out_by_name_in_one_order() {
        let parts = [MapPart::Shading, MapPart::Buildings];
        assert_eq!(parse_parts("buildings, shading,buildings").unwrap(), parts);
        assert_eq!(parse_parts(&MapPart::join(&parts)).unwrap(), parts);
        for bad in ["", "roads", "shading,", "Shading"] {
            assert!(parse_parts(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn bounds_need_four_numbers_with_min_below_max() {
        assert_eq!(
            parse_bounds("-15500, -6500,-11500,-3500").unwrap(),
            [-15500.0, -6500.0, -11500.0, -3500.0]
        );
        for bad in [
            "",
            "1,2,3",
            "1,2,3,4,5",
            "a,b,c,d",
            "5,0,1,10",
            "0,5,10,1",
            "0,0,0,1",
            "0,0,inf,1",
            "0,0,NaN,1",
        ] {
            assert!(parse_bounds(bad).is_err(), "{bad:?} was accepted");
        }
    }
}
