//! `map-check cities`: does every city item of the map find a city definition,
//! and what are the names? Prints one line per city, west to east.

use std::process::ExitCode;

use crate::mounting::{self, Sources};
use scs_map::token_to_string;
use scs_world::{Library, Sectors};

pub fn run(game: &str, sources: &Sources, dir: &str) -> Result<ExitCode, String> {
    let mounted = mounting::mount(game, sources)?;
    mounting::print_summary(&mounted);
    let mut vfs = mounted.vfs;
    let library = Library::load(&mut vfs)?;
    let sectors = Sectors::load(&mut vfs, dir)?;
    println!(
        "city definitions: {} distinct tokens; city items on the map: {}",
        library.cities.len(),
        sectors.cities.len()
    );
    let mut rows: Vec<(f32, f32, String, bool)> = sectors
        .cities
        .iter()
        .map(|c| match library.cities.get(&c.token) {
            Some(def) => (c.position[0], c.position[2], def.name.clone(), true),
            None => (
                c.position[0],
                c.position[2],
                token_to_string(c.token),
                false,
            ),
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let missing = rows.iter().filter(|r| !r.3).count();
    for (x, z, name, found) in &rows {
        println!(
            "  {x:>10.1} {z:>10.1}  {name}{}",
            if *found { "" } else { "   (no definition)" }
        );
    }
    println!("{missing} of {} city items have no definition", rows.len());
    Ok(ExitCode::SUCCESS)
}
