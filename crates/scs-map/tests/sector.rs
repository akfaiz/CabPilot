//! The sector parser against sectors built in memory. The expected sizes are
//! worked out by hand from the layout notes in `src/sector.rs`, not by calling
//! the parser, so a mistake in either shows up as a disagreement. The real
//! files are checked by `tools/map-check`.

use scs_map::{
    CLOSED_TO_BUSES, CLOSED_TO_CARS, CLOSED_TO_TRUCKS, Detail, ItemKind, MapError,
    OLDEST_SUPPORTED_VERSION, SUPPORTED_VERSION, Sector,
};

const ITEM_HEADER: usize = 0x34;

/// One item: the 0x34-byte header, then `body` (which starts at the flags).
fn item(code: u32, uid: u64, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(code.to_le_bytes());
    out.extend(uid.to_le_bytes());
    for v in [1.5_f32, 2.5, 3.5] {
        out.extend(v.to_le_bytes());
    }
    out.resize(ITEM_HEADER, 0);
    out.extend(body);
    out
}

fn node(uid: u64, x: f64, y: f64, z: f64, quaternion: [f32; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(uid.to_le_bytes());
    for v in [x, y, z] {
        out.extend(((v * 256.0) as i32).to_le_bytes());
    }
    for q in quaternion {
        out.extend(q.to_le_bytes());
    }
    out.resize(0x38, 0);
    out
}

fn sector(items: &[Vec<u8>], nodes: &[Vec<u8>], children: &[u64]) -> Vec<u8> {
    sector_at(907, items, nodes, children)
}

/// A sector of the given version. Before 891 there is no list of visibility
/// children after the nodes, so `children` is left out whatever it holds.
fn sector_at(version: i32, items: &[Vec<u8>], nodes: &[Vec<u8>], children: &[u64]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(version.to_le_bytes());
    out.resize(0x10, 0);
    out.extend((items.len() as u32).to_le_bytes());
    for i in items {
        out.extend(i);
    }
    out.extend((nodes.len() as i32).to_le_bytes());
    for n in nodes {
        out.extend(n);
    }
    if version >= 891 {
        out.extend((children.len() as i32).to_le_bytes());
        for c in children {
            out.extend(c.to_le_bytes());
        }
    }
    out
}

/// A zero-filled body long enough for any kind with all counts zero.
fn zero_item(code: u32, total_len: usize) -> Vec<u8> {
    let mut bytes = item(code, 7, &[]);
    bytes.resize(total_len, 0);
    bytes
}

#[test]
fn every_kind_has_the_size_its_layout_gives_with_all_counts_zero() {
    // (type code, kind, length worked out by hand)
    let table = [
        (1, ItemKind::Terrain, 0x173),
        (2, ItemKind::Building, 0x69),
        (3, ItemKind::Road, 0x10D),
        (4, ItemKind::Prefab, 0x67),
        (5, ItemKind::Model, 0x79),
        (6, ItemKind::Company, 0x5D),
        (7, ItemKind::Service, 0x4D),
        (8, ItemKind::CutPlane, 0x3D),
        (9, ItemKind::Mover, 0x6D),
        (28, ItemKind::Walker, 0x5D),
        (11, ItemKind::NoWeather, 0x5D),
        (13, ItemKind::Hinge, 0x59),
        (23, ItemKind::CameraPoint, 0x45),
        (40, ItemKind::Compound, 0x49),
        (43, ItemKind::FarModel, 0x4D),
        (45, ItemKind::CameraPath, 0x51),
        (47, ItemKind::Hookup, 0x49),
        (49, ItemKind::Gate, 0x5D),
        (12, ItemKind::City, 0x51),
        (18, ItemKind::MapOverlay, 0x49),
        (19, ItemKind::Ferry, 0x5D),
        (22, ItemKind::Garage, 0x59),
        (34, ItemKind::Trigger, 0x45),
        (35, ItemKind::FuelPump, 0x4D),
        (36, ItemKind::RoadSide, 0x62),
        (37, ItemKind::BusStop, 0x51),
        (38, ItemKind::TrafficRule, 0x4D),
        (39, ItemKind::BezierPatch, 0x142),
        (41, ItemKind::Trajectory, 0x51),
        (42, ItemKind::MapArea, 0x41),
        (44, ItemKind::Curve, 0x61),
        (46, ItemKind::Cutscene, 0x49),
        (48, ItemKind::VisibilityArea, 0x4D),
    ];
    for (code, kind, len) in table {
        let bytes = sector(&[zero_item(code, len)], &[], &[]);
        let parsed = Sector::parse(&bytes).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        assert_eq!(parsed.items.len(), 1, "{kind:?}");
        assert_eq!(parsed.items[0].kind, kind);
        assert_eq!(parsed.items[0].len, len, "{kind:?}");
        // One byte shorter must not be accepted as the same item.
        let mut short = zero_item(code, len - 1);
        short.truncate(len - 1);
        assert!(
            Sector::parse(&sector(&[short], &[], &[])).is_err(),
            "{kind:?} accepted a body one byte short"
        );
    }
}

#[test]
fn a_road_reports_its_look_its_variants_and_both_nodes() {
    let mut body = vec![0_u8; 0xD9];
    body[3] = 0x02; // hidden
    body[9..17].copy_from_slice(&0xAABB_CCDD_1122_3344_u64.to_le_bytes());
    body[0x11..0x19].copy_from_slice(&33_u64.to_le_bytes());
    body[0x19..0x21].copy_from_slice(&44_u64.to_le_bytes());
    body[0xC5..0xCD].copy_from_slice(&11_u64.to_le_bytes());
    body[0xCD..0xD5].copy_from_slice(&22_u64.to_le_bytes());
    let bytes = sector(&[item(3, 99, &body)], &[], &[]);
    let parsed = Sector::parse(&bytes).unwrap();
    let road = &parsed.items[0];
    assert_eq!(road.uid, 99);
    assert_eq!(road.position, [1.5, 2.5, 3.5]);
    assert!(road.hidden);
    let Detail::Road(r) = &road.detail else {
        panic!("not a road")
    };
    assert_eq!(
        (r.look, r.start_node, r.end_node),
        (0xAABB_CCDD_1122_3344, 11, 22)
    );
    assert_eq!(r.variants, [33, 44], "right, left");
}

#[test]
fn a_prefab_with_nodes_parts_and_connections_is_sized_and_read() {
    // base: 5 flag bytes, token, 8 bytes, parts count at +0x15.
    let mut body = vec![0_u8; 5];
    body[2] = 0x02 | 0x08; // hidden, with its semaphores
    body.extend(0x1234_u64.to_le_bytes()); // prefab token at +5
    body.extend([0; 8]); // variant
    body.extend(2_i32.to_le_bytes()); // two additional parts
    body.extend([0; 16]);
    body.extend(3_i32.to_le_bytes()); // three nodes
    for uid in [101_u64, 102, 103] {
        body.extend(uid.to_le_bytes());
    }
    body.extend(1_i32.to_le_bytes()); // one connected item
    body.extend([0; 8]);
    body.extend([0; 8]); // some uid
    body.push(2); // origin
    body.push(0); // padding
    body.extend([0; 3 * 0x0C]); // node looks
    body.extend(0x5678_u64.to_le_bytes()); // semaphore profile
    let bytes = sector(&[item(4, 5, &body)], &[], &[]);
    let parsed = Sector::parse(&bytes).unwrap();
    let Detail::Prefab(p) = &parsed.items[0].detail else {
        panic!("not a prefab")
    };
    assert_eq!(p.prefab, 0x1234);
    assert_eq!(p.nodes, [101, 102, 103]);
    assert_eq!(p.origin, 2);
    assert_eq!((p.semaphores, p.semaphore_profile), (true, 0x5678));
    assert!(parsed.items[0].hidden);
    assert_eq!(parsed.items[0].len, ITEM_HEADER + body.len());
}

#[test]
fn a_trigger_with_actions_overrides_and_parameters_is_sized() {
    let mut body = vec![0_u8; 5];
    body.extend(1_i32.to_le_bytes()); // one tag
    body.extend([0; 8]);
    body.extend(2_i32.to_le_bytes()); // two nodes (so no trailing radius)
    body.extend([0; 16]);
    body.extend(2_i32.to_le_bytes()); // two actions
    // action 1: token, hasOverride = 1 (one override value), one parameter of 3 bytes, one target tag
    body.extend([0; 8]);
    body.extend(1_i32.to_le_bytes());
    body.extend([0; 4]); // the override value
    body.extend(1_i32.to_le_bytes()); // parameter count
    body.extend(3_i32.to_le_bytes()); // parameter length
    body.extend([0; 4 + 3]); // padding + text
    body.extend(1_i32.to_le_bytes()); // target tags
    body.extend([0; 8 + 8]); // the tag, then range and type
    // action 2: hasOverride negative, nothing else follows
    body.extend([0; 8]);
    body.extend((-1_i32).to_le_bytes());
    let bytes = sector(&[item(34, 1, &body)], &[], &[]);
    let parsed = Sector::parse(&bytes).unwrap();
    assert_eq!(parsed.items[0].len, ITEM_HEADER + body.len());

    // With exactly one node the item ends with a four-byte radius.
    let mut one = vec![0_u8; 5];
    one.extend(0_i32.to_le_bytes());
    one.extend(1_i32.to_le_bytes());
    one.extend([0; 8]);
    one.extend(0_i32.to_le_bytes());
    one.extend([0; 4]); // radius
    let parsed = Sector::parse(&sector(&[item(34, 1, &one)], &[], &[])).unwrap();
    assert_eq!(parsed.items[0].len, ITEM_HEADER + one.len());
}

#[test]
fn a_road_side_item_with_overrides_is_sized_and_gives_its_sign() {
    let mut body = vec![0_u8; 5 + 0x20];
    body[5..13].copy_from_slice(&0x1234_u64.to_le_bytes()); // the sign's token
    body[13..21].copy_from_slice(&0x5678_u64.to_le_bytes()); // its node
    body.push(2); // two boards
    body.extend([0; 2 * 0x18]);
    body.extend(5_i32.to_le_bytes()); // override template length
    body.extend([0; 4]); // padding
    body.extend([0; 5]); // the template
    body.extend(2_i32.to_le_bytes()); // two board overrides
    body.extend([0; 8]); // area name
    body.push(0x03); // flags: has x,y and board_def
    body.extend([0; 2 + 8]);
    body.extend([0; 8]);
    body.push(0x00); // no extras
    body.extend(1_i32.to_le_bytes()); // one sign override
    body.extend([0; 0x0C]); // padding
    body.extend(3_i32.to_le_bytes()); // three attributes
    body.extend(5_u16.to_le_bytes()); // text
    body.extend([0; 4]);
    body.extend(4_i32.to_le_bytes());
    body.extend([0; 4 + 4]);
    body.extend(6_u16.to_le_bytes()); // eight bytes
    body.extend([0; 4 + 8]);
    body.extend(1_u16.to_le_bytes()); // one byte
    body.extend([0; 4 + 1]);
    let bytes = sector(&[item(36, 1, &body)], &[], &[]);
    let parsed = Sector::parse(&bytes).unwrap();
    assert_eq!(parsed.items[0].len, ITEM_HEADER + body.len());
    assert_eq!(
        parsed.items[0].detail,
        Detail::Sign(scs_map::SignItem {
            model: 0x1234,
            node: 0x5678
        })
    );
}

#[test]
fn nodes_and_the_visibility_trailer_are_read() {
    let nodes = [
        node(1, 10.0, 5.0, -20.5, [1.0, 0.0, 0.0, 0.0]),
        node(2, -4000.25, 0.0, 3999.0, [0.5, 0.5, 0.5, 0.5]),
    ];
    let bytes = sector(&[], &nodes, &[0xAA, 0xBB, 0xCC]);
    let parsed = Sector::parse(&bytes).unwrap();
    assert_eq!(parsed.nodes.len(), 2);
    assert_eq!(parsed.nodes[0].uid, 1);
    assert_eq!(parsed.nodes[0].position, [10.0, 5.0, -20.5]);
    assert_eq!(parsed.nodes[1].position, [-4000.25, 0.0, 3999.0]);
    assert_eq!(parsed.nodes[1].rotation, [0.5, 0.5, 0.5, 0.5]);
    assert_eq!(parsed.visibility_children, [0xAA, 0xBB, 0xCC]);
}

#[test]
fn a_node_says_which_vehicles_are_kept_off_the_items_at_it() {
    let closed = |flags: u32| {
        let mut node = node(1, 0.0, 0.0, 0.0, [1.0, 0.0, 0.0, 0.0]);
        node[0x34..0x38].copy_from_slice(&flags.to_le_bytes());
        let node = Sector::parse(&sector(&[], &[node], &[])).unwrap().nodes[0];
        assert_eq!(node.country(), 0x29);
        (node.closed_ahead(), node.closed_behind())
    };
    let but_trucks = CLOSED_TO_BUSES | CLOSED_TO_CARS;
    assert_eq!(closed(0x0029_2905), (0, 0));
    assert_eq!(closed(0x6029_29C5), (but_trucks, but_trucks));
    assert_eq!(closed(0x1029_2915), (0, CLOSED_TO_TRUCKS));
    assert_eq!(closed(0x0029_2931), (CLOSED_TO_TRUCKS, 0));
}

#[test]
fn several_items_in_a_row_are_walked_in_order() {
    let bytes = sector(
        &[zero_item(12, 0x51), zero_item(3, 0x10D), zero_item(8, 0x3D)],
        &[node(9, 0.0, 0.0, 0.0, [1.0, 0.0, 0.0, 0.0])],
        &[],
    );
    let parsed = Sector::parse(&bytes).unwrap();
    let kinds: Vec<_> = parsed.items.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [ItemKind::City, ItemKind::Road, ItemKind::CutPlane]);
    assert_eq!(parsed.items[1].offset, 0x14 + 0x51);
}

#[test]
fn an_empty_sector_is_valid() {
    let parsed = Sector::parse(&sector(&[], &[], &[])).unwrap();
    assert!(parsed.items.is_empty() && parsed.nodes.is_empty());
}

#[test]
fn versions_outside_the_supported_range_are_reported_not_guessed() {
    assert_eq!((OLDEST_SUPPORTED_VERSION, SUPPORTED_VERSION), (880, 907));
    for version in [0, 825, 879, 908, 1000] {
        assert_eq!(
            Sector::parse(&sector_at(version, &[], &[], &[])),
            Err(MapError::UnsupportedVersion(version)),
            "version {version}"
        );
    }
    for version in [880, 890, 891, 903, 906, 907] {
        assert!(
            Sector::parse(&sector_at(version, &[], &[], &[])).is_ok(),
            "version {version}"
        );
    }
}

#[test]
fn the_visibility_children_list_exists_from_version_891() {
    let with_list = sector_at(891, &[], &[], &[4, 5]);
    let parsed = Sector::parse(&with_list).unwrap();
    assert_eq!(parsed.visibility_children, [4, 5]);

    // Before 891 the file ends after the nodes: no list is read, and one that
    // is there anyway is bytes the walk does not account for.
    let older = sector_at(
        890,
        &[],
        &[node(1, 0.0, 0.0, 0.0, [0.0, 0.0, 0.0, 1.0])],
        &[],
    );
    let parsed = Sector::parse(&older).unwrap();
    assert!(parsed.visibility_children.is_empty());
    assert_eq!(parsed.nodes.len(), 1);
    let mut extra = older;
    extra.extend(0_i32.to_le_bytes());
    assert!(matches!(
        Sector::parse(&extra),
        Err(MapError::SizeMismatch { .. })
    ));

    // From 891 a file without the list is cut short.
    let mut cut = sector_at(891, &[], &[], &[]);
    cut.truncate(cut.len() - 4);
    assert!(matches!(
        Sector::parse(&cut),
        Err(MapError::Truncated { .. })
    ));
}

#[test]
fn kinds_whose_older_layout_is_unconfirmed_are_refused_not_sized_by_a_guess() {
    // (type code, kind, first version with a confirmed layout, length at it)
    let table = [
        (3, ItemKind::Road, 895, 0x10D),
        (41, ItemKind::Trajectory, 895, 0x51),
        (5, ItemKind::Model, 895, 0x79),
        (6, ItemKind::Company, 900, 0x5D),
        (1, ItemKind::Terrain, 900, 0x16F),
        (44, ItemKind::Curve, 900, 0xA9),
        (11, ItemKind::NoWeather, 900, 0x4D),
        (48, ItemKind::VisibilityArea, 891, 0x4D),
    ];
    for (code, kind, first, len) in table {
        let item = zero_item(code, len);
        for version in OLDEST_SUPPORTED_VERSION..first {
            assert_eq!(
                Sector::parse(&sector_at(version, std::slice::from_ref(&item), &[], &[])),
                Err(MapError::UnverifiedLayout { kind, version }),
                "{kind:?} at {version}"
            );
        }
        let parsed = Sector::parse(&sector_at(first, &[item], &[], &[])).unwrap();
        assert_eq!(parsed.items[0].kind, kind);
        assert_eq!(parsed.version, first);
    }
}

#[test]
fn kinds_with_one_layout_across_the_range_parse_in_every_version() {
    for version in OLDEST_SUPPORTED_VERSION..=SUPPORTED_VERSION {
        for (code, kind, len) in [
            (12, ItemKind::City, 0x51),
            (4, ItemKind::Prefab, 0x67),
            (18, ItemKind::MapOverlay, 0x49),
            (22, ItemKind::Garage, 0x59),
        ] {
            let parsed = Sector::parse(&sector_at(version, &[zero_item(code, len)], &[], &[]))
                .unwrap_or_else(|e| panic!("{kind:?} at {version}: {e}"));
            assert_eq!(parsed.items[0].len, len, "{kind:?} at {version}");
        }
    }
}

#[test]
fn items_of_older_maps_have_the_size_of_their_version() {
    let len = |version: i32, item: &[u8]| {
        let parsed = Sector::parse(&sector_at(version, &[item.to_vec()], &[], &[]));
        parsed.map(|sector| sector.items[0].len)
    };
    // (type code, the last version of the older layout, its length, today's length)
    for (code, last, old, new) in [
        (1, 902, 0x16F, 0x173),
        (11, 900, 0x4D, 0x5D),
        (44, 906, 0xA9, 0x61),
    ] {
        assert_eq!(len(last, &zero_item(code, old)), Ok(old), "{code}");
        assert_eq!(len(last + 1, &zero_item(code, new)), Ok(new), "{code}");
        assert!(len(last + 1, &zero_item(code, old)).is_err(), "{code}");
        assert!(len(last, &zero_item(code, new)).is_err(), "{code}");
    }

    // A curve of then has one list of heights.
    let mut body = vec![0_u8; 5 + 0x6C];
    body.extend(3_i32.to_le_bytes());
    body.extend([0; 12]);
    assert_eq!(len(906, &item(44, 1, &body)), Ok(ITEM_HEADER + body.len()));
}

#[test]
fn a_walker_has_the_lengths_and_the_nodes_of_its_way() {
    let mut body = vec![0_u8; 5 + 8 + 5 * 4];
    body.extend(1_i32.to_le_bytes());
    body.extend(238.3_f32.to_le_bytes());
    body.extend(2_i32.to_le_bytes());
    body.extend([0; 16]);
    let parsed = Sector::parse(&sector(&[item(28, 1, &body)], &[], &[])).unwrap();
    assert_eq!(parsed.items[0].kind, ItemKind::Walker);
    assert_eq!(parsed.items[0].len, ITEM_HEADER + body.len());
}

/// The road side item before version 906 has no board overrides: after the
/// template text (if there is one, with four bytes of padding) come the sign
/// overrides straight away. Confirmed on the version 901 sectors of ProMods.
#[test]
fn a_road_side_item_before_906_has_only_sign_overrides() {
    let overrides = |body: &mut Vec<u8>| {
        body.extend(1_i32.to_le_bytes()); // one sign override
        body.extend([0; 0x0C]);
        body.extend(2_i32.to_le_bytes()); // two attributes
        body.extend(1_u16.to_le_bytes()); // one byte
        body.extend([0; 4 + 1]);
        body.extend(7_u16.to_le_bytes()); // any other: four bytes
        body.extend([0; 4 + 4]);
    };

    // Without a template text.
    let mut body = vec![0_u8; 5 + 0x20];
    body.push(1); // one board
    body.extend([0; 0x18]);
    body.extend(0_i32.to_le_bytes()); // template length 0, no padding
    overrides(&mut body);
    for version in [880, 901, 905] {
        let parsed = Sector::parse(&sector_at(version, &[item(36, 1, &body)], &[], &[])).unwrap();
        assert_eq!(parsed.items[0].len, ITEM_HEADER + body.len(), "{version}");
    }

    // With a template text of three bytes and its padding.
    let mut body = vec![0_u8; 5 + 0x20];
    body.push(0); // no boards
    body.extend(3_i32.to_le_bytes());
    body.extend([0; 3]);
    body.extend([0; 4]); // padding
    overrides(&mut body);
    let parsed = Sector::parse(&sector_at(901, &[item(36, 1, &body)], &[], &[])).unwrap();
    assert_eq!(parsed.items[0].len, ITEM_HEADER + body.len());

    // The same bytes read as version 906 are a different, longer layout and
    // do not add up, which the walk reports instead of accepting.
    assert!(Sector::parse(&sector_at(907, &[item(36, 1, &body)], &[], &[])).is_err());
}

#[test]
fn an_unknown_item_type_stops_the_parse_with_its_position() {
    let bytes = sector(&[zero_item(10, 0x60)], &[], &[]);
    assert_eq!(
        Sector::parse(&bytes),
        Err(MapError::UnknownItem {
            kind: 10,
            offset: 0x14
        })
    );
}

#[test]
fn bytes_that_the_walk_does_not_account_for_are_rejected() {
    let mut bytes = sector(&[zero_item(12, 0x51)], &[], &[]);
    bytes.push(0);
    assert!(matches!(
        Sector::parse(&bytes),
        Err(MapError::SizeMismatch { .. })
    ));
}

#[test]
fn counts_that_do_not_fit_the_file_are_corrupt_not_trusted() {
    // Item count far beyond the file.
    let mut bytes = sector(&[], &[], &[]);
    bytes[0x10..0x14].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(Sector::parse(&bytes), Err(MapError::Corrupt(_))));

    // Node count far beyond the file.
    let mut bytes = sector(&[], &[], &[]);
    bytes[0x14..0x18].copy_from_slice(&i32::MAX.to_le_bytes());
    assert!(matches!(Sector::parse(&bytes), Err(MapError::Corrupt(_))));

    // Negative node count.
    let mut bytes = sector(&[], &[], &[]);
    bytes[0x14..0x18].copy_from_slice(&(-1_i32).to_le_bytes());
    assert!(matches!(Sector::parse(&bytes), Err(MapError::Corrupt(_))));

    // A count inside an item (a model's additional parts) larger than the file.
    let mut item = zero_item(5, 0x79);
    let at = ITEM_HEADER + 0x1D;
    item[at..at + 4].copy_from_slice(&0x7fff_ffff_i32.to_le_bytes());
    assert!(matches!(
        Sector::parse(&sector(&[item], &[], &[])),
        Err(MapError::Corrupt(_))
    ));
}

#[test]
fn files_that_are_too_short_are_truncated_errors() {
    assert!(matches!(
        Sector::parse(&[]),
        Err(MapError::Truncated { .. })
    ));
    assert!(matches!(
        Sector::parse(&907_i32.to_le_bytes()),
        Err(MapError::Truncated { .. })
    ));
}

/// Whatever is done to a valid sector, the parser returns an error or a
/// sector; it never panics or allocates without bound.
#[test]
fn damaged_sectors_never_panic() {
    let mut road = vec![0_u8; 0xD9];
    road[0xC5..0xCD].copy_from_slice(&1_u64.to_le_bytes());
    let mut prefab = vec![0_u8; 5];
    prefab.extend([0; 16]);
    prefab.extend(1_i32.to_le_bytes()); // one additional part
    prefab.extend([0; 8]);
    prefab.extend(1_i32.to_le_bytes()); // one node
    prefab.extend(5_u64.to_le_bytes());
    prefab.extend(0_i32.to_le_bytes());
    prefab.extend([0; 8 + 2 + 0x0C + 8]);
    let original = sector(
        &[
            item(3, 1, &road),
            item(4, 2, &prefab),
            zero_item(34, 0x45),
            zero_item(36, 0x62),
            zero_item(1, 0x173),
            zero_item(44, 0x61),
        ],
        &[node(1, 1.0, 2.0, 3.0, [1.0, 0.0, 0.0, 0.0])],
        &[7],
    );
    assert!(Sector::parse(&original).is_ok());
    for len in 0..original.len() {
        let _ = Sector::parse(&original[..len]);
    }
    for at in 0..original.len() {
        for flip in [0x01_u8, 0x80, 0xff] {
            let mut bytes = original.clone();
            bytes[at] ^= flip;
            let _ = Sector::parse(&bytes);
        }
        // Also the worst-case values for counts: all ones across four bytes.
        if at + 4 <= original.len() {
            let mut bytes = original.clone();
            bytes[at..at + 4].copy_from_slice(&[0xff; 4]);
            let _ = Sector::parse(&bytes);
            let mut bytes = original.clone();
            bytes[at..at + 4].copy_from_slice(&[0xff, 0xff, 0xff, 0x7f]);
            let _ = Sector::parse(&bytes);
        }
    }
}

/// A city item names its city by a token, 5 bytes into its body.
#[test]
fn a_city_item_gives_its_city_token() {
    let mut body = vec![0_u8; 5];
    body.extend(0x1122_3344_5566_7788_u64.to_le_bytes());
    body.resize(0x1D, 0);
    let data = sector(&[item(12, 7, &body)], &[], &[]);
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(parsed.items[0].kind, ItemKind::City);
    assert_eq!(
        parsed.items[0].detail,
        Detail::City(scs_map::CityItem {
            city: 0x1122_3344_5566_7788
        })
    );
}

/// A company item names its city 5 bytes into its body, its prefab 0x0D and its
/// company 0x15 bytes in; the node list follows at 0x25.
#[test]
fn a_company_item_gives_its_city_prefab_and_company() {
    let mut body = vec![0_u8; 5];
    body.extend(0x0102_0304_0506_0708_u64.to_le_bytes());
    body.extend(0xCCCC_u64.to_le_bytes());
    body.extend(0x1122_3344_5566_7788_u64.to_le_bytes());
    body.resize(0x25, 0);
    body.extend(2_u32.to_le_bytes()); // two nodes: their uids, then a marker for each
    body.extend(0xAAAA_u64.to_le_bytes());
    body.extend(0xBBBB_u64.to_le_bytes());
    body.extend(0xF1_u32.to_le_bytes());
    body.extend(0xF5_u32.to_le_bytes());
    let data = sector(&[item(6, 9, &body)], &[], &[]);
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(parsed.items[0].kind, ItemKind::Company);
    assert_eq!(
        parsed.items[0].detail,
        Detail::Company(scs_map::CompanyItem {
            city: 0x0102_0304_0506_0708,
            prefab: 0xCCCC,
            company: 0x1122_3344_5566_7788,
            nodes: vec![(0xAAAA, 0xF1), (0xBBBB, 0xF5)],
        })
    );
}

/// A service item gives its type (the first byte) and the node it hangs on
/// (5 bytes in); the node list follows at 0x15.
#[test]
fn a_bus_stop_gives_its_city_prefab_and_node() {
    let mut body = vec![0_u8; 0x1D];
    body[0] = 1;
    body[5..13].copy_from_slice(&7_u64.to_le_bytes());
    body[13..21].copy_from_slice(&8_u64.to_le_bytes());
    body[21..29].copy_from_slice(&9_u64.to_le_bytes());
    let parsed = Sector::parse(&sector(&[item(37, 99, &body)], &[], &[])).unwrap();
    assert_eq!(
        parsed.items[0].detail,
        Detail::BusStop(scs_map::BusStopItem {
            flags: 1,
            city: 7,
            prefab: 8,
            node: 9,
        })
    );
}

#[test]
fn a_service_item_gives_its_type_and_node() {
    let mut body = vec![4_u8, 0, 0, 0x80, 0x28];
    body.extend(0x1122_3344_5566_7788_u64.to_le_bytes());
    body.resize(0x15, 0);
    body.extend(0_u32.to_le_bytes()); // no extra nodes
    assert_eq!(body.len(), 25);
    let data = sector(&[item(7, 3, &body)], &[], &[]);
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(parsed.items[0].kind, ItemKind::Service);
    assert_eq!(
        parsed.items[0].detail,
        Detail::Service(scs_map::ServiceItem {
            kind: 4,
            node: 0x1122_3344_5566_7788
        })
    );
    // With one extra node the item is 8 bytes longer.
    let mut longer = body.clone();
    longer[0x15..0x19].copy_from_slice(&1_u32.to_le_bytes());
    longer.extend(1_u64.to_le_bytes());
    let data = sector(&[item(7, 3, &longer), item(7, 4, &body)], &[], &[]);
    assert_eq!(Sector::parse(&data).unwrap().items.len(), 2);
}

/// A map overlay gives its type (low nibble of the flags), the icon token and
/// the node it hangs on.
#[test]
fn an_overlay_item_gives_its_type_token_and_node() {
    let mut body = vec![0_u8; 5];
    body[0] = 0x31; // dlc guard bits above, type 1 (parking) in the low nibble
    body.extend(0x0102_0304_0506_0708_u64.to_le_bytes());
    body.extend(0x1122_3344_5566_7788_u64.to_le_bytes());
    assert_eq!(body.len(), 0x15);
    let data = sector(&[item(18, 1, &body)], &[], &[]);
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(
        parsed.items[0].detail,
        Detail::Overlay(scs_map::OverlayItem {
            kind: scs_map::OVERLAY_PARKING,
            token: 0x0102_0304_0506_0708,
            node: 0x1122_3344_5566_7788,
        })
    );
}

/// A trigger gives the tokens of its actions, in order.
#[test]
fn a_trigger_item_gives_its_action_tokens() {
    let mut body = vec![0_u8; 5];
    body.extend(0_i32.to_le_bytes()); // no tags
    body.extend(2_i32.to_le_bytes()); // two nodes
    body.extend([0; 16]);
    body.extend(2_i32.to_le_bytes()); // two actions
    body.extend(0xAAAA_u64.to_le_bytes());
    body.extend((-1_i32).to_le_bytes());
    body.extend(0xBBBB_u64.to_le_bytes());
    body.extend((-1_i32).to_le_bytes());
    let data = sector(&[item(34, 1, &body)], &[], &[]);
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(parsed.items[0].len, ITEM_HEADER + body.len());
    assert_eq!(
        parsed.items[0].detail,
        Detail::Trigger(scs_map::TriggerItem {
            actions: vec![0xAAAA, 0xBBBB]
        })
    );
}

/// A ferry item gives its train flag (bit 0 of the flags) and its node.
#[test]
fn a_ferry_item_gives_its_train_flag_and_node() {
    let ferry = |flags: u8, node: u64| {
        let mut body = vec![0_u8; 0x15];
        body[0] = flags;
        body[5..13].copy_from_slice(&0x1234_u64.to_le_bytes()); // the port's token
        body.extend(node.to_le_bytes());
        body.resize(0x29, 0);
        body
    };
    let data = sector(
        &[item(19, 1, &ferry(0, 0xAB)), item(19, 2, &ferry(1, 0xCD))],
        &[],
        &[],
    );
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(
        parsed.items[0].detail,
        Detail::Ferry(scs_map::FerryItem {
            port: 0x1234,
            train: false,
            node: 0xAB
        })
    );
    assert_eq!(
        parsed.items[1].detail,
        Detail::Ferry(scs_map::FerryItem {
            port: 0x1234,
            train: true,
            node: 0xCD
        })
    );
}

/// A cutscene is a viewpoint when the low byte of its flags is 0.
#[test]
fn a_cutscene_is_a_viewpoint_when_its_low_flag_byte_is_zero() {
    let cutscene = |flags: u32| {
        let mut body = flags.to_le_bytes().to_vec();
        body.push(0);
        body.extend(0_i32.to_le_bytes()); // no tags
        body.extend([0; 8]); // node
        body.extend(0_i32.to_le_bytes()); // no actions
        body
    };
    let data = sector(
        &[
            item(46, 1, &cutscene(0x0100)),
            item(46, 2, &cutscene(0x0101)),
        ],
        &[],
        &[],
    );
    let parsed = Sector::parse(&data).unwrap();
    let viewpoint = |i: usize| match parsed.items[i].detail {
        Detail::Cutscene(c) => c.is_viewpoint(),
        _ => panic!("not a cutscene"),
    };
    assert!(viewpoint(0));
    assert!(!viewpoint(1));
}

/// A map area item: flags, 1 byte, the node uids (counted), then the color index.
#[test]
fn a_map_area_item_gives_its_outline_nodes_color_and_flags() {
    let mut body = Vec::new();
    body.extend(0x0000_0001_u32.to_le_bytes()); // flags: drawn over roads
    body.push(0);
    body.extend(3_u32.to_le_bytes());
    for uid in [0x11_u64, 0x22, 0x33] {
        body.extend(uid.to_le_bytes());
    }
    body.extend(2_u32.to_le_bytes()); // color: dark
    let data = sector(&[item(42, 9, &body)], &[], &[]);
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(parsed.items[0].kind, ItemKind::MapArea);
    assert!(!parsed.items[0].hidden);
    assert_eq!(parsed.items[0].len, 0x34 + 5 + 4 + 24 + 4);
    assert_eq!(
        parsed.items[0].detail,
        Detail::MapArea(scs_map::MapAreaItem {
            nodes: vec![0x11, 0x22, 0x33],
            color: 2,
            flags: 1,
        })
    );
}

/// A compound item carries whole items and nodes of its own; they count as the
/// sector's.
#[test]
fn a_compound_item_gives_its_child_items_and_nodes() {
    let mut model_body = vec![0_u8; 5];
    model_body.extend(0x55_u64.to_le_bytes()); // model token
    model_body.resize(5 + 0x18, 0);
    model_body.extend(0_u32.to_le_bytes()); // no extra parts
    model_body.extend(0x77_u64.to_le_bytes()); // node
    for v in [1.0_f32, 2.0, 3.0] {
        model_body.extend(v.to_le_bytes());
    }
    model_body.resize(5 + 0x18 + 4 + 8 + 0x1C, 0);
    let child = item(5, 0x42, &model_body);

    let mut body = vec![0_u8; 5];
    body.extend(0x99_u64.to_le_bytes()); // node
    body.extend(1_u32.to_le_bytes());
    body.extend(&child);
    body.extend(1_u32.to_le_bytes()); // one child node
    body.extend(node(0x77, 10.0, 0.0, 20.0, [1.0, 0.0, 0.0, 0.0]));
    let data = sector(&[item(40, 7, &body)], &[], &[]);
    let parsed = Sector::parse(&data).unwrap();
    assert_eq!(parsed.items.len(), 2);
    assert_eq!(parsed.items[0].kind, ItemKind::Compound);
    assert_eq!(parsed.items[1].kind, ItemKind::Model);
    assert_eq!(parsed.items[1].uid, 0x42);
    assert_eq!(
        parsed.items[1].detail,
        Detail::Model(scs_map::ModelItem {
            model: 0x55,
            node: 0x77,
            scale: [1.0, 2.0, 3.0],
        })
    );
    assert_eq!(parsed.nodes.len(), 1);
    assert_eq!(parsed.nodes[0].uid, 0x77);
}

#[test]
fn a_compound_inside_a_compound_is_refused() {
    let inner = zero_item(40, 0x49);
    let mut body = vec![0_u8; 5];
    body.extend(0x99_u64.to_le_bytes());
    body.extend(1_u32.to_le_bytes());
    body.extend(&inner);
    body.extend(0_u32.to_le_bytes());
    let data = sector(&[item(40, 7, &body)], &[], &[]);
    assert!(Sector::parse(&data).is_err());
}
