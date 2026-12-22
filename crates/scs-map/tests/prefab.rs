//! Tokens, prefab definition text, descriptors and placement. Descriptors are
//! built byte by byte here from the layout in the module docs, so the offsets
//! are checked against an independent writer.

use scs_map::{
    LANE_TYPE_AREA, MapError, Node, Placement, PrefabDescriptor, parse_prefab_defs,
    string_to_token, token_to_string,
};

// ---- tokens ----------------------------------------------------------------

#[test]
fn tokens_use_base_38_with_the_first_character_lowest() {
    assert_eq!(string_to_token(""), Some(0));
    assert_eq!(string_to_token("0"), Some(1));
    assert_eq!(string_to_token("9"), Some(10));
    assert_eq!(string_to_token("a"), Some(11));
    assert_eq!(string_to_token("z"), Some(36));
    assert_eq!(string_to_token("_"), Some(37));
    assert_eq!(string_to_token("ab"), Some(11 + 12 * 38));
    assert_eq!(string_to_token("a0b"), Some(11 + 38 + 12 * 38 * 38));
}

#[test]
fn tokens_round_trip_and_ignore_case() {
    for name in [
        "share_02",
        "car_deal_01",
        "a",
        "_",
        "zzzzzzzzzzzz",
        "000000000000",
        "road_look",
    ] {
        let token = string_to_token(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(token_to_string(token), name);
    }
    assert_eq!(string_to_token("Share_02"), string_to_token("share_02"));
}

#[test]
fn bad_names_have_no_token() {
    assert_eq!(string_to_token("thirteen_char"), None);
    assert_eq!(string_to_token("has space"), None);
    assert_eq!(string_to_token("dash-ed"), None);
    assert_eq!(string_to_token("é"), None);
    // The longest and highest names still fit in 64 bits.
    assert!(string_to_token("zzzzzzzzzzzz").is_some());
    assert!(string_to_token("____________").is_some());
}

#[test]
fn a_token_with_an_unspellable_digit_does_not_panic() {
    // A zero digit between two others cannot come from a name.
    let token = 11 + 38 * 38; // 'a', then a zero digit, then '0'
    assert_eq!(token_to_string(token), "a?0");
    assert!(token_to_string(u64::MAX).len() <= 13);
}

// ---- definition text -------------------------------------------------------

#[test]
fn definitions_give_a_token_and_a_descriptor() {
    let text = r#"SiiNunit
{
####Other####

prefab_model : prefab.share_02
{
	name: "XXX_DO_NOT_USE_XXX"
	#prefab_desc: "/asset/ignored.ppd"
	model_desc: "/asset/props/road/gate_ai_player.pmd"
	prefab_desc: "/asset/props/road/gate_ai_player.ppd"   // trailing comment
	semaphore_profile[]: bar_01_man
}

prefab_model : prefab.Car_Deal_01 {
	prefab_desc: "/prefab2/car_dealer.ppd"
}
}
"#;
    let defs = parse_prefab_defs(text);
    assert_eq!(defs.len(), 2);
    assert_eq!(defs[0].name, "share_02");
    assert_eq!(defs[0].token, string_to_token("share_02").unwrap());
    assert_eq!(defs[0].descriptor, "asset/props/road/gate_ai_player.ppd");
    assert_eq!(defs[1].name, "car_deal_01");
    assert_eq!(defs[1].descriptor, "prefab2/car_dealer.ppd");
}

#[test]
fn definitions_that_do_not_fit_are_skipped() {
    let text = r#"
prefab_model : prefab.no_desc
{
	name: "no descriptor here"
}
prefab_model : something_else.x
{
	prefab_desc: "/not/ours.ppd"
}
prefab_model : prefab.way_too_long_a_name_for_a_token
{
	prefab_desc: "/too/long.ppd"
}
prefab_model : prefab.ok_one
{
	prefab_desc: "/fine.ppd"
}
"#;
    let defs = parse_prefab_defs(text);
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].name, "ok_one");
    assert!(parse_prefab_defs("").is_empty());
    assert!(parse_prefab_defs("\u{0}\u{1}garbage { } : \" \"").is_empty());
}

// ---- descriptors -----------------------------------------------------------

struct Pt {
    x: f32,
    z: f32,
    lane_type: u8,
    flags: u8,
    neighbours: Vec<i32>,
}

/// A version-22 descriptor with two nodes (the first has 2 lanes, the second 1)
/// and the given map points.
fn descriptor(points: &[Pt]) -> Vec<u8> {
    let nodes_at = 0x60_usize;
    let points_at = nodes_at + 2 * 0x68;
    let mut d = vec![0_u8; points_at + points.len() * 0x30];
    let put_i32 =
        |d: &mut Vec<u8>, at: usize, v: i32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put_f32 =
        |d: &mut Vec<u8>, at: usize, v: f32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put_i32(&mut d, 0, 22);
    put_i32(&mut d, 0x04, 2);
    put_i32(&mut d, 0x08, 3); // nav curves
    put_i32(&mut d, 0x20, points.len() as i32);
    put_i32(&mut d, 0x30, nodes_at as i32); // version 22: 0x2c + 4
    put_i32(&mut d, 0x50, points_at as i32); // version 22: 0x4c + 4
    for (i, (x, z, dx, dz, lanes)) in [(0.0, 0.0, 0.0, -1.0, 2), (30.0, 40.0, 1.0, 0.0, 1)]
        .into_iter()
        .enumerate()
    {
        let n = nodes_at + i * 0x68;
        put_f32(&mut d, n + 0x10, x);
        put_f32(&mut d, n + 0x18, z);
        put_f32(&mut d, n + 0x1c, dx);
        put_f32(&mut d, n + 0x24, dz);
        for slot in 0..16 {
            put_i32(
                &mut d,
                n + 0x28 + 4 * slot,
                if slot < lanes { slot as i32 } else { -1 },
            );
        }
    }
    for (i, p) in points.iter().enumerate() {
        let at = points_at + i * 0x30;
        d[at + 1] = p.lane_type;
        d[at + 5] = p.flags;
        put_f32(&mut d, at + 0x08, p.x);
        put_f32(&mut d, at + 0x10, p.z);
        for (k, n) in p.neighbours.iter().enumerate() {
            put_i32(&mut d, at + 0x14 + 4 * k, *n);
        }
        put_i32(&mut d, at + 0x2c, p.neighbours.len() as i32);
    }
    d
}

fn two_roads_and_an_area() -> Vec<Pt> {
    vec![
        Pt {
            x: 0.0,
            z: 0.0,
            lane_type: 1,
            flags: 0,
            neighbours: vec![1],
        },
        Pt {
            x: 10.0,
            z: 0.0,
            lane_type: 1,
            flags: 0,
            neighbours: vec![0, 2],
        },
        Pt {
            x: 20.0,
            z: 5.0,
            lane_type: 1,
            flags: 2,
            neighbours: vec![1],
        },
        Pt {
            x: 0.0,
            z: 9.0,
            lane_type: LANE_TYPE_AREA,
            flags: 0,
            neighbours: vec![4],
        },
        Pt {
            x: 4.0,
            z: 9.0,
            lane_type: LANE_TYPE_AREA,
            flags: 0,
            neighbours: vec![3],
        },
    ]
}

#[test]
fn a_descriptor_gives_nodes_points_and_lane_counts() {
    let d = PrefabDescriptor::parse(&descriptor(&two_roads_and_an_area())).unwrap();
    assert_eq!(d.version, 22);
    assert_eq!(d.nav_curves, 3);
    assert_eq!(d.nodes.len(), 2);
    assert_eq!(d.nodes[0].position, [0.0, 0.0]);
    assert_eq!(d.nodes[0].direction, [0.0, -1.0]);
    assert_eq!(d.nodes[0].lanes, 2);
    assert_eq!(d.nodes[1].position, [30.0, 40.0]);
    assert_eq!(d.nodes[1].lanes, 1);
    assert_eq!(d.map_points.len(), 5);
    assert_eq!(d.map_points[1].position, [10.0, 0.0]);
    assert_eq!(d.map_points[1].neighbours, [0, 2]);
    assert!(d.map_points[2].hidden && !d.map_points[1].hidden);
    assert_eq!(d.map_points[3].lane_type, LANE_TYPE_AREA);
}

/// A version-25 descriptor with a semaphore for each `(type, id)` and a lane for
/// each semaphore id in `lanes`.
fn with_semaphores(semaphores: &[(u32, i32)], lanes: &[i32]) -> Vec<u8> {
    let mut d = descriptor(&two_roads_and_an_area());
    let put = |d: &mut Vec<u8>, at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let curves_at = d.len();
    let semaphores_at = curves_at + lanes.len() * 0x84;
    d.resize(semaphores_at + semaphores.len() * 0x54, 0);
    put(&mut d, 0, 25);
    put(&mut d, 0x08, lanes.len() as u32);
    put(&mut d, 0x34, curves_at as u32);
    put(&mut d, 0x10, semaphores.len() as u32);
    put(&mut d, 0x3c, semaphores_at as u32);
    for (i, id) in lanes.iter().enumerate() {
        put(&mut d, curves_at + i * 0x84 + 0x74, *id as u32);
    }
    for (i, (kind, id)) in semaphores.iter().enumerate() {
        let at = semaphores_at + i * 0x54;
        put(&mut d, at, 2.5_f32.to_bits());
        put(&mut d, at + 0x1c, *kind);
        put(&mut d, at + 0x20, *id as u32);
        put(&mut d, at + 0x38, 77);
    }
    d
}

#[test]
fn a_lane_names_the_semaphore_it_obeys_and_only_lights_are_lights() {
    // By the profile (ids 0 and 1), a model only, a light, a barrier and a light without an id.
    let bytes = with_semaphores(&[(0, 0), (0, 1), (1, 2), (4, 3), (6, 4), (2, -1)], &[3, -1]);
    let d = PrefabDescriptor::parse(&bytes).unwrap();
    let obeyed: Vec<_> = d.curves.iter().map(|c| c.semaphore).collect();
    assert_eq!(obeyed, [Some(3), None]);
    assert_eq!(d.semaphores.len(), 6);
    assert_eq!(d.semaphores[0].position, [2.5, 0.0]);
    assert_eq!(d.semaphores[0].profile, 77);
    assert_eq!(d.light_ids(|id| id == 1), [1, 3].into());

    // A count larger than the file is no reason to read or allocate past it.
    let mut damaged = bytes;
    damaged[0x10..0x14].copy_from_slice(&i32::MAX.to_le_bytes());
    if let Ok(d) = PrefabDescriptor::parse(&damaged) {
        assert!(d.semaphores.len() <= 6);
    }
}

#[test]
fn road_links_skip_areas_and_list_each_link_once() {
    let d = PrefabDescriptor::parse(&descriptor(&two_roads_and_an_area())).unwrap();
    assert_eq!(d.road_links(), [(0, 1), (1, 2)]);
}

fn hidden_point(x: f32, neighbours: Vec<i32>) -> Pt {
    Pt {
        x,
        z: 0.0,
        lane_type: 1,
        flags: 2,
        neighbours,
    }
}

#[test]
fn hidden_links_are_the_road_when_there_is_no_second_skeleton() {
    // Two nodes plus a centre: three points, all flagged hidden. Nothing else
    // draws the road, so none of the links is a control link.
    let single = PrefabDescriptor::parse(&descriptor(&[
        hidden_point(0.0, vec![2]),
        hidden_point(10.0, vec![2]),
        hidden_point(5.0, vec![0, 1]),
    ]))
    .unwrap();
    assert_eq!(single.nodes.len(), 2);
    assert_eq!(single.map_points.len(), 3);
    for (i, j) in single.road_links() {
        assert!(!single.is_control_link(i, j), "{i}-{j}");
    }
}

#[test]
fn hidden_links_are_control_links_when_a_visible_skeleton_exists() {
    // Five points for two nodes: the first three are visible, the last two are
    // a hidden copy. Links that touch a hidden point are control links.
    let double = PrefabDescriptor::parse(&descriptor(&[
        Pt {
            x: 0.0,
            z: 0.0,
            lane_type: 1,
            flags: 1,
            neighbours: vec![2],
        },
        Pt {
            x: 10.0,
            z: 0.0,
            lane_type: 1,
            flags: 1,
            neighbours: vec![2],
        },
        Pt {
            x: 5.0,
            z: 0.0,
            lane_type: 1,
            flags: 0,
            neighbours: vec![0, 1],
        },
        hidden_point(0.0, vec![4]),
        hidden_point(5.0, vec![3]),
    ]))
    .unwrap();
    assert!(!double.is_control_link(0, 2));
    assert!(!double.is_control_link(1, 2));
    assert!(double.is_control_link(3, 4));
}

#[test]
fn a_one_way_link_is_kept() {
    let pts = vec![
        Pt {
            x: 0.0,
            z: 0.0,
            lane_type: 1,
            flags: 0,
            neighbours: vec![1],
        },
        Pt {
            x: 1.0,
            z: 0.0,
            lane_type: 1,
            flags: 0,
            neighbours: vec![],
        },
    ];
    let d = PrefabDescriptor::parse(&descriptor(&pts)).unwrap();
    assert_eq!(d.road_links(), [(0, 1)]);
}

#[test]
fn bad_descriptors_are_errors() {
    let good = descriptor(&two_roads_and_an_area());
    // Too old.
    let mut old = good.clone();
    old[0..4].copy_from_slice(&20_i32.to_le_bytes());
    assert!(matches!(
        PrefabDescriptor::parse(&old),
        Err(MapError::UnsupportedVersion(20))
    ));
    // Empty and tiny.
    assert!(PrefabDescriptor::parse(&[]).is_err());
    assert!(PrefabDescriptor::parse(&good[..3]).is_err());
    // A neighbour index past the last point.
    let mut dangling = good.clone();
    let first_point = 0x60 + 2 * 0x68;
    dangling[first_point + 0x14..first_point + 0x18].copy_from_slice(&99_i32.to_le_bytes());
    assert!(matches!(
        PrefabDescriptor::parse(&dangling),
        Err(MapError::Corrupt(_))
    ));
    // A negative neighbour index.
    dangling[first_point + 0x14..first_point + 0x18].copy_from_slice(&(-1_i32).to_le_bytes());
    assert!(matches!(
        PrefabDescriptor::parse(&dangling),
        Err(MapError::Corrupt(_))
    ));
    // More neighbours than fit.
    let mut crowded = good.clone();
    crowded[first_point + 0x2c..first_point + 0x30].copy_from_slice(&7_i32.to_le_bytes());
    assert!(matches!(
        PrefabDescriptor::parse(&crowded),
        Err(MapError::Corrupt(_))
    ));
    // A table that runs past the end.
    let cut = &good[..good.len() - 1];
    assert!(PrefabDescriptor::parse(cut).is_err());
    // A negative or huge count.
    let mut negative = good.clone();
    negative[0x04..0x08].copy_from_slice(&(-5_i32).to_le_bytes());
    assert!(PrefabDescriptor::parse(&negative).is_err());
    let mut huge = good.clone();
    huge[0x20..0x24].copy_from_slice(&i32::MAX.to_le_bytes());
    assert!(PrefabDescriptor::parse(&huge).is_err());
}

#[test]
fn damaged_descriptors_never_panic() {
    let good = descriptor(&two_roads_and_an_area());
    for len in 0..good.len() {
        let _ = PrefabDescriptor::parse(&good[..len]);
    }
    for at in 0..good.len() {
        for value in [0x00, 0x01, 0x7f, 0x80, 0xff] {
            let mut bad = good.clone();
            bad[at] = value;
            let _ = PrefabDescriptor::parse(&bad);
        }
    }
}

#[test]
fn version_21_uses_the_earlier_table_offsets() {
    // Same content, but the two offsets live 4 bytes earlier.
    let mut d = descriptor(&two_roads_and_an_area());
    let nodes_at = i32::from_le_bytes(d[0x30..0x34].try_into().unwrap());
    let points_at = i32::from_le_bytes(d[0x50..0x54].try_into().unwrap());
    d[0x30..0x34].copy_from_slice(&0_i32.to_le_bytes());
    d[0x50..0x54].copy_from_slice(&0_i32.to_le_bytes());
    d[0..4].copy_from_slice(&21_i32.to_le_bytes());
    d[0x2c..0x30].copy_from_slice(&nodes_at.to_le_bytes());
    d[0x4c..0x50].copy_from_slice(&points_at.to_le_bytes());
    let parsed = PrefabDescriptor::parse(&d).unwrap();
    assert_eq!(parsed.version, 21);
    assert_eq!(parsed.nodes.len(), 2);
    assert_eq!(parsed.map_points.len(), 5);
}

// ---- placement -------------------------------------------------------------

fn node_facing_north_at(x: f64, z: f64) -> Node {
    Node {
        uid: 1,
        position: [x, 0.0, z],
        rotation: [1.0, 0.0, 0.0, 0.0],
        flags: 0,
    }
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

#[test]
fn the_pinned_node_lands_on_the_world_node() {
    let d = PrefabDescriptor::parse(&descriptor(&two_roads_and_an_area())).unwrap();
    let world = node_facing_north_at(100.0, 200.0);
    for reversed in [false, true] {
        let placement = Placement::pin(&d.nodes[1], &world, reversed);
        assert!(
            close(placement.apply(d.nodes[1].position), [100.0, 200.0]),
            "reversed={reversed}"
        );
    }
}

#[test]
fn placement_turns_the_prefab_to_the_world_node_direction() {
    // The prefab node points along +x in its own coordinates. The world node
    // faces north (-z). Unreversed, one step along the prefab's +x is one step north.
    let d = PrefabDescriptor::parse(&descriptor(&two_roads_and_an_area())).unwrap();
    let world = node_facing_north_at(100.0, 200.0);
    let placement = Placement::pin(&d.nodes[1], &world, false);
    let from = placement.apply(d.nodes[1].position);
    let along = placement.apply([d.nodes[1].position[0] + 1.0, d.nodes[1].position[1]]);
    assert!(close([along[0] - from[0], along[1] - from[1]], [0.0, -1.0]));
    // Reversed: one step south.
    let flipped = Placement::pin(&d.nodes[1], &world, true);
    let from = flipped.apply(d.nodes[1].position);
    let along = flipped.apply([d.nodes[1].position[0] + 1.0, d.nodes[1].position[1]]);
    assert!(close([along[0] - from[0], along[1] - from[1]], [0.0, 1.0]));
}

#[test]
fn placement_keeps_distances() {
    let d = PrefabDescriptor::parse(&descriptor(&two_roads_and_an_area())).unwrap();
    let world = Node {
        uid: 2,
        position: [-5000.0, 0.0, 7000.0],
        rotation: [0.9, 0.0, 0.43, 0.0],
        flags: 0,
    };
    let placement = Placement::pin(&d.nodes[0], &world, false);
    let a = placement.apply([0.0, 0.0]);
    let b = placement.apply([30.0, 40.0]);
    assert!(((b[0] - a[0]).hypot(b[1] - a[1]) - 50.0).abs() < 1e-6);
}

#[test]
fn a_node_that_points_up_does_not_make_nan() {
    let d = PrefabDescriptor::parse(&descriptor(&two_roads_and_an_area())).unwrap();
    // 90 degrees about x: forward axis points up, so its horizontal part is zero.
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let world = Node {
        uid: 3,
        position: [1.0, 2.0, 3.0],
        rotation: [s, s, 0.0, 0.0],
        flags: 0,
    };
    let p = Placement::pin(&d.nodes[0], &world, false).apply([5.0, 5.0]);
    assert!(p[0].is_finite() && p[1].is_finite());
}

// ---- spawn and trigger points ----------------------------------------------

/// A descriptor of the given version with spawn points `(x, z, type)` and
/// trigger points `(x, z, action token)`, tables placed after the header.
fn descriptor_with_points(
    version: i32,
    spawns: &[(f32, f32, u32)],
    triggers: &[(f32, f32, u64)],
) -> Vec<u8> {
    let shift = usize::from(version > 21) * 4;
    let spawn_len = if version >= 24 { 0x24 } else { 0x20 };
    let spawns_at = 0x80_usize;
    let triggers_at = spawns_at + spawns.len() * spawn_len;
    let mut d = vec![0_u8; triggers_at + triggers.len() * 0x30];
    let put_u32 =
        |d: &mut Vec<u8>, at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put_f32 =
        |d: &mut Vec<u8>, at: usize, v: f32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put_u32(&mut d, 0, version as u32);
    put_u32(&mut d, 0x14, spawns.len() as u32);
    put_u32(&mut d, 0x24, triggers.len() as u32);
    put_u32(&mut d, 0x3c + shift, spawns_at as u32);
    put_u32(&mut d, 0x50 + shift, triggers_at as u32);
    for (i, (x, z, kind)) in spawns.iter().enumerate() {
        let at = spawns_at + i * spawn_len;
        put_f32(&mut d, at, *x);
        put_f32(&mut d, at + 8, *z);
        put_u32(&mut d, at + 0x1c, *kind);
    }
    for (i, (x, z, action)) in triggers.iter().enumerate() {
        let at = triggers_at + i * 0x30;
        d[at + 4..at + 12].copy_from_slice(&action.to_le_bytes());
        put_f32(&mut d, at + 0x1c, *x);
        put_f32(&mut d, at + 0x24, *z);
    }
    d
}

#[test]
fn spawn_and_trigger_points_give_their_place_type_and_action() {
    let parking = string_to_token("hud_parking").unwrap();
    for version in [22, 25] {
        let data = descriptor_with_points(
            version,
            &[(1.0, 2.0, 3), (-4.0, 5.5, 16)],
            &[(7.0, 8.0, parking)],
        );
        let d = PrefabDescriptor::parse(&data).unwrap();
        assert_eq!(d.spawn_points.len(), 2, "version {version}");
        assert_eq!(d.spawn_points[0].kind, scs_map::SPAWN_GAS);
        assert_eq!(d.spawn_points[0].position, [1.0, 2.0]);
        assert_eq!(d.spawn_points[1].kind, scs_map::SPAWN_RECRUITMENT);
        assert_eq!(d.spawn_points[1].position, [-4.0, 5.5]);
        assert_eq!(d.trigger_points.len(), 1);
        assert_eq!(d.trigger_points[0].action, parking);
        assert_eq!(d.trigger_points[0].position, [7.0, 8.0]);
    }
}

#[test]
fn a_point_table_that_does_not_fit_reads_as_empty_not_as_an_error() {
    let mut data = descriptor_with_points(25, &[(1.0, 2.0, 3)], &[]);
    // The spawn table now claims more entries than the file holds.
    data[0x14..0x18].copy_from_slice(&1000_u32.to_le_bytes());
    let d = PrefabDescriptor::parse(&data).unwrap();
    assert!(d.spawn_points.is_empty());
    assert!(d.trigger_points.is_empty());
}
