//! Road look definitions, in the shape of the game's own `road_look.sii`.

use scs_map::{parse_road_looks, string_to_token};

const SAMPLE: &str = r#"SiiNunit
{
# For modders: Please do not modify this file if you want to add a new entry.
#
road_look : road.look0
{
	name: "Road 1 lane double"

	road_size_left: 4.5
	road_size_right: 4.5

	road_offset: 0.0

	center_line_left_style: 3
	lanes_left[]: traffic_lane.road.local
	lanes_right[]: traffic_lane.road.local

	shoulder_space_left: 1.25
}

road_look : road.look1
{
	name: "Road 2 lanes double"   # trailing comment
	road_size_left: 12.5
	road_size_right: 12.5
	road_offset: 2.0
	lanes_left[]: traffic_lane.road.motorway
	lanes_left[]: traffic_lane.road.motorway
	lanes_right[]: traffic_lane.road.motorway
	lanes_right[]: traffic_lane.road.motorway
}

road_look : road.look16 {
	road_size_left: 9.0
	road_size_right: 8.0
	lanes_right[]: traffic_lane.road.local
}
}
"#;

#[test]
fn looks_have_a_token_lanes_sizes_and_an_offset() {
    let looks = parse_road_looks(SAMPLE);
    assert_eq!(looks.len(), 3);

    let a = &looks[0];
    assert_eq!(a.name, "look0");
    assert_eq!(a.title.as_deref(), Some("Road 1 lane double"));
    assert_eq!(a.token, string_to_token("look0").unwrap());
    assert_eq!(a.lanes_left, ["traffic_lane.road.local"]);
    assert_eq!(a.lanes_right, ["traffic_lane.road.local"]);
    assert_eq!((a.size_left, a.size_right), (Some(4.5), Some(4.5)));
    assert_eq!(a.offset, 0.0);
    assert_eq!(a.width(), 9.0);

    let b = &looks[1];
    assert_eq!(b.lanes_left.len(), 2);
    assert_eq!(b.lanes_right.len(), 2);
    assert_eq!(b.offset, 2.0);
    assert_eq!(b.width(), 27.0);
}

#[test]
fn a_one_way_look_has_lanes_on_one_side_only() {
    let looks = parse_road_looks(SAMPLE);
    let c = &looks[2];
    assert_eq!(c.name, "look16");
    assert_eq!(c.title, None);
    assert!(c.lanes_left.is_empty());
    assert_eq!(c.lanes_right.len(), 1);
    assert_eq!((c.size_left, c.size_right), (Some(9.0), Some(8.0)));
}

#[test]
fn missing_or_bad_numbers_become_none_not_errors() {
    let text = "road_look : road.odd\n{\n road_size_left: abc\n road_size_right: NaN\n road_offset: inf\n}\n";
    let looks = parse_road_looks(text);
    assert_eq!(looks.len(), 1);
    assert_eq!(looks[0].size_left, None);
    assert_eq!(looks[0].size_right, None);
    assert_eq!(looks[0].offset, 0.0);
    assert_eq!(looks[0].width(), 0.0);
}

#[test]
fn blocks_that_do_not_fit_are_skipped() {
    // No unit name, a name that is not a token (13 characters), another unit
    // type, and a block that never closes before the next header.
    let text = r#"
road_look : nodot
{
	lanes_left[]: a
}
road_look : road.much_too_long_a_name
{
	lanes_left[]: b
}
road_style : road.other
{
	lanes_left[]: c
}
road_look : road.never_closed
{
	lanes_left[]: d
road_look : road.fine
{
	lanes_right[]: e
}
"#;
    let looks = parse_road_looks(text);
    assert_eq!(looks.len(), 1);
    assert_eq!(looks[0].name, "fine");
    assert_eq!(looks[0].lanes_right, ["e"]);
    assert!(looks[0].lanes_left.is_empty());
}

#[test]
fn another_unit_type_with_a_similar_name_is_not_a_road_look() {
    let text = "road_look_template : road.t\n{\n lanes_left[]: x\n}\nroad_look: road.tight\n{\n lanes_left[]: y\n}\n";
    let looks = parse_road_looks(text);
    assert_eq!(looks.len(), 1);
    assert_eq!(looks[0].name, "tight");
    assert_eq!(looks[0].lanes_left, ["y"]);
}

#[test]
fn text_outside_a_block_is_ignored() {
    let text = "lanes_left[]: stray\nroad_size_left: 3\nroad_look : road.a\n{\n}\n";
    let looks = parse_road_looks(text);
    assert_eq!(looks.len(), 1);
    assert!(looks[0].lanes_left.is_empty());
    assert_eq!(looks[0].size_left, None);
}

#[test]
fn garbage_and_empty_input_do_not_panic() {
    assert!(parse_road_looks("").is_empty());
    assert!(parse_road_looks("\u{0}\u{1}{ } : \" road_look").is_empty());
    assert!(parse_road_looks("road_look").is_empty());
    assert!(parse_road_looks("road_look :").is_empty());
    assert!(parse_road_looks("road_look : .").is_empty());
    for cut in 0..SAMPLE.len() {
        if SAMPLE.is_char_boundary(cut) {
            let _ = parse_road_looks(&SAMPLE[..cut]);
        }
    }
}
