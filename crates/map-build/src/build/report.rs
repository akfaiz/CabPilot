//! What was left out of a package, and how its manifest says so.

/// Mods named in the warning about those that cannot be used.
const MAX_MODS_NAMED: usize = 5;

/// What was left out, for the manifest's warnings.
#[derive(Default)]
pub(super) struct Skipped {
    pub(super) roads_without_look: usize,
    pub(super) roads_without_lanes: usize,
    pub(super) roads_without_nodes: usize,
    pub(super) prefabs_without_descriptor: usize,
    pub(super) prefabs_without_nodes: usize,
    pub(super) map_areas_without_nodes: usize,
    pub(super) sectors: usize,
    /// Mods whose archive cannot be read or that have no package for this version of the game, by name.
    pub(super) mods: Vec<String>,
    pub(super) cities_without_name: usize,
    pub(super) companies_without_logo: usize,
    /// A few of their names, for the warning.
    pub(super) logo_examples: Vec<String>,
    /// Facility kinds whose icon picture could not be read.
    pub(super) icons_without_picture: usize,
    /// Road shield kinds (distinct tokens) with no readable picture.
    pub(super) shields_without_picture: usize,
}

pub(super) fn warnings(skipped: &Skipped, bounded: bool) -> Vec<String> {
    let mut out = Vec::new();
    if !skipped.mods.is_empty() {
        let names = skipped.mods.iter().take(MAX_MODS_NAMED).cloned();
        out.push(format!(
            "{} mods cannot be read or have no package for this version of the game and are left out, so roads can be missing if one is a map mod (for example {})",
            skipped.mods.len(),
            names.collect::<Vec<_>>().join(", ")
        ));
    }
    let mut note = |count: usize, what: &str| {
        if count > 0 {
            out.push(format!("{count} {what}"));
        }
    };
    note(skipped.sectors, "sectors could not be read and are missing");
    note(
        skipped.roads_without_look,
        "roads have no known look and are not drawn",
    );
    note(
        skipped.roads_without_lanes,
        "roads have no traffic lanes and are not drawn",
    );
    note(
        skipped.roads_without_nodes,
        "roads have a missing node and are not drawn",
    );
    note(
        skipped.prefabs_without_descriptor,
        "prefabs have no descriptor and are not drawn",
    );
    note(
        skipped.prefabs_without_nodes,
        "prefabs could not be placed and are not drawn",
    );
    note(
        skipped.map_areas_without_nodes,
        "map areas have a missing node and are not drawn",
    );
    note(
        skipped.cities_without_name,
        "cities have no known name and get no label",
    );
    note(
        skipped.shields_without_picture,
        "road shield kinds have no readable picture and are not drawn",
    );
    note(
        skipped.icons_without_picture,
        "facility kinds have no readable icon and are drawn without one",
    );
    if skipped.companies_without_logo > 0 {
        out.push(format!(
            "{} companies have no readable logo and get none (for example {})",
            skipped.companies_without_logo,
            skipped.logo_examples.join(", ")
        ));
    }
    if bounded {
        out.push("only a part of the map was built (--bounds)".to_owned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_name_only_what_was_left_out() {
        assert!(warnings(&Skipped::default(), false).is_empty());
        let skipped = Skipped {
            roads_without_look: 3,
            prefabs_without_nodes: 1,
            mods: vec!["Locked map".into()],
            ..Skipped::default()
        };
        let w = warnings(&skipped, true);
        assert_eq!(w.len(), 4);
        assert!(w[0].starts_with("1 mods cannot be read") && w[0].contains("Locked map"));
        assert!(w[1].starts_with("3 roads have no known look"));
        assert!(w[3].contains("--bounds"));
    }
}
