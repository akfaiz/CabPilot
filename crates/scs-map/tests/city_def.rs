//! City definitions, in the shape of the game's own `def/city/*.sui`.

use scs_map::{parse_city_defs, string_to_token};

const SAMPLE: &str = r#"city_data : city.dusseldorf
{
	city_name: "Düsseldorf"   # trailing comment
	city_name_localized: "@@dusseldorf@@"
	country: germany
	population: 620000
	map_x_offsets[]: 0
}

license_plate_data : .dusseldorf.lp.car
{
	type: car
	templates[]: "D033 1222"
}

city_data : city.duisburg
{
	city_name: "Duisburg"
	country: germany
}

city_data : city.nameless
{
	country: germany
}

city_data : city.way_too_long_to_be_a_token
{
	city_name: "Never"
}

city_data : city.blank
{
	city_name: "  "
}
"#;

#[test]
fn reads_the_display_name_of_each_city() {
    let cities = parse_city_defs(SAMPLE);
    let names: Vec<(&str, &str)> = cities
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();
    assert_eq!(
        names,
        [("dusseldorf", "Düsseldorf"), ("duisburg", "Duisburg")]
    );
    assert_eq!(cities[0].token, string_to_token("dusseldorf").unwrap());
    assert_eq!(cities[0].population, Some(620_000));
    assert_eq!(cities[1].population, None);
}

#[test]
fn a_block_that_never_closes_is_dropped() {
    let text =
        "city_data : city.a\n{\n\tcity_name: \"A\"\ncity_data : city.b\n{\n\tcity_name: \"B\"\n}\n";
    let cities = parse_city_defs(text);
    assert_eq!(cities.len(), 1);
    assert_eq!(cities[0].name, "B");
}

#[test]
fn text_that_is_not_a_definition_gives_nothing() {
    assert!(parse_city_defs("").is_empty());
    assert!(parse_city_defs("not a sii file {{{").is_empty());
}
