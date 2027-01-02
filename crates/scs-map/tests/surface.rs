//! Water surfaces read from a sector built in memory, at the offsets of the layout
//! notes in the README, not by calling the parser's own helpers.

use std::collections::{HashMap, HashSet};

use scs_map::{Sector, Slope, Surface, SurfaceDefs};

const WATER: u64 = 42;
const GRASS: u64 = 7;

fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
    out[at..at + bytes.len()].copy_from_slice(bytes);
}

/// A quad block: `materials`, the size, the material of each quad and moved corners.
fn block(
    materials: &[u64],
    cols: u16,
    rows: u16,
    quads: &[u8],
    moved: &[(u16, u16, [f32; 3])],
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((materials.len() as u16).to_le_bytes());
    for m in materials {
        out.extend(m.to_le_bytes());
        out.extend([0; 2]);
    }
    out.extend(0_u16.to_le_bytes());
    out.extend(cols.to_le_bytes());
    out.extend(rows.to_le_bytes());
    out.extend((quads.len() as i32).to_le_bytes());
    for q in quads {
        // The other bytes of a quad are not its material.
        out.extend([*q, 0, 9, 9]);
    }
    out.extend((moved.len() as i32).to_le_bytes());
    for (row, col, at) in moved {
        out.extend(row.to_le_bytes());
        out.extend(col.to_le_bytes());
        for v in at {
            out.extend(v.to_le_bytes());
        }
    }
    out.extend(0_i32.to_le_bytes());
    out
}

fn item(code: u32, body: &[u8]) -> Vec<u8> {
    let mut out = vec![0; 0x34];
    put(&mut out, 0, &code.to_le_bytes());
    out.extend([0; 5]);
    out.extend(body);
    out
}

/// Terrain from node 1 to node 2: 25.0 m to the right, 3.0 m to the left.
fn terrain(right: &[u8], left: &[u8]) -> Vec<u8> {
    let mut body = vec![0; 0xEE + 4];
    put(&mut body, 0, &1_u64.to_le_bytes());
    put(&mut body, 8, &2_u64.to_le_bytes());
    put(&mut body, 0x52, &250_u16.to_le_bytes());
    put(&mut body, 0x54, &77_u64.to_le_bytes());
    put(&mut body, 0x5C, &2_f32.to_le_bytes());
    put(&mut body, 0x60, &79_u64.to_le_bytes());
    put(&mut body, 0x68, &3_f32.to_le_bytes());
    put(&mut body, 0xA0, &30_u16.to_le_bytes());
    put(&mut body, 0xA2, &78_u64.to_le_bytes());
    body.extend(right);
    body.extend(left);
    body.extend([0; 0x20]);
    item(1, &body)
}

fn patch(quads: &[u8]) -> Vec<u8> {
    let mut body = vec![0; 0xF1 + 4];
    for k in 0..16 {
        put(&mut body, 12 * k, &(k as f32).to_le_bytes());
        put(&mut body, 12 * k + 8, &(-(k as f32)).to_le_bytes());
    }
    put(&mut body, 0xC4, &1_u64.to_le_bytes());
    body.extend(quads);
    item(39, &body)
}

fn sector(items: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0; 0x10];
    put(&mut out, 0, &907_i32.to_le_bytes());
    out.extend((items.len() as u32).to_le_bytes());
    out.extend(items.concat());
    out.extend([0; 8]);
    out
}

fn read(data: &[u8]) -> Vec<Surface> {
    let parsed = Sector::parse(data).unwrap();
    parsed.surfaces(data, &HashSet::from([WATER])).unwrap()
}

#[test]
fn a_strip_with_water_on_one_side_gives_that_side() {
    let water = block(
        &[GRASS, WATER],
        2,
        2,
        &[0, 1, 1, 1],
        &[(2, 1, [5.0, 1.0, -6.0])],
    );
    let grass = block(&[GRASS], 1, 2, &[0, 0], &[]);
    let surfaces = read(&sector(&[terrain(&water, &grass)]));
    let [
        Surface::Strip {
            start, end, sides, ..
        },
    ] = &surfaces[..]
    else {
        panic!("{surfaces:?}");
    };
    assert_eq!((*start, *end, sides.len()), (1, 2, 1));
    let side = &sides[0];
    assert!(side.right);
    assert_eq!(side.size, 25.0);
    let slope = |profile, coefficient| Slope {
        profile,
        coefficient,
    };
    assert_eq!(side.slopes, [slope(77, 2.0), slope(79, 3.0)]);
    assert_eq!((side.quads.cols, side.quads.rows), (2, 2));
    assert_eq!(side.quads.wanted, [false, true, true, true]);
    assert_eq!(side.quads.moved, [(2, 1, [5.0, 1.0, -6.0])]);

    let surfaces = read(&sector(&[terrain(&grass, &water)]));
    let [Surface::Strip { sides, .. }] = &surfaces[..] else {
        panic!("{surfaces:?}");
    };
    assert!(!sides[0].right);
    assert_eq!((sides[0].size, sides[0].slopes[0].profile), (3.0, 78));
}

#[test]
fn a_strip_of_an_older_map_is_read_where_its_fields_were() {
    let water = block(&[WATER], 1, 2, &[0, 0], &[]);
    let today = sector(&[terrain(&water, &water)]);
    // Without the four bytes that came with version 903.
    let mut older = today.clone();
    put(&mut older, 0, &902_i32.to_le_bytes());
    let added = 0x14 + 0x34 + 5 + 0x2C;
    older.drain(added..added + 4);
    assert_eq!(read(&older), read(&today));
}

#[test]
fn a_patch_gives_its_node_and_control_points() {
    let surfaces = read(&sector(&[patch(&block(&[WATER], 1, 1, &[0], &[]))]));
    let [Surface::Patch { node, control, .. }] = &surfaces[..] else {
        panic!("{surfaces:?}");
    };
    assert_eq!(*node, 1);
    assert_eq!(control[5], [5.0, 0.0, -5.0]);
}

#[test]
fn ground_without_water_is_not_read() {
    let grass = block(&[GRASS], 1, 1, &[0], &[]);
    // Names water, but no quad has it.
    let unused = block(&[GRASS, WATER], 1, 1, &[0], &[]);
    // Its size is not the number of its quads.
    let odd = block(&[WATER], 3, 3, &[0], &[]);
    let data = sector(&[
        terrain(&grass, &unused),
        terrain(&odd, &grass),
        patch(&grass),
    ]);
    assert!(read(&data).is_empty());
}

#[test]
fn a_cut_file_is_an_error_not_a_panic() {
    let water = block(&[WATER], 1, 2, &[0, 0], &[(1, 1, [1.0; 3])]);
    let data = sector(&[terrain(&water, &water), patch(&water)]);
    let parsed = Sector::parse(&data).unwrap();
    let wanted = HashSet::from([WATER]);
    for len in 0..data.len() {
        let _ = parsed.surfaces(&data[..len], &wanted);
    }
    assert!(parsed.surfaces(&data[..200], &wanted).is_err());
    let defs = SurfaceDefs {
        profiles: &HashMap::new(),
        road_edges: &HashMap::new(),
    };
    assert_eq!(read(&data)[0].grids(&HashMap::new(), defs), []);
}

#[test]
fn a_quad_names_two_materials_of_four_bits_and_the_first_counts() {
    let quads = block(&[GRASS, WATER], 4, 1, &[0x00, 0x11, 0x01, 0x10], &[]);
    let surfaces = read(&sector(&[patch(&quads)]));
    let [Surface::Patch { quads, .. }] = &surfaces[..] else {
        panic!("{surfaces:?}");
    };
    assert_eq!(quads.wanted, [false, true, true, false]);
}

/// The road `uid` from node 1 to node 2 with the look 5, in the box from 0 to 9.
fn road(uid: u64) -> Vec<u8> {
    let mut body = vec![0; 0xD9 - 5];
    put(&mut body, 0x09 - 5, &5_u64.to_le_bytes());
    put(&mut body, 0x51 - 5, &77_u64.to_le_bytes());
    put(&mut body, 0x59 - 5, &2_f32.to_le_bytes());
    put(&mut body, 0x5D - 5, &78_u64.to_le_bytes());
    put(&mut body, 0x65 - 5, &3_f32.to_le_bytes());
    put(&mut body, 0xC5 - 5, &1_u64.to_le_bytes());
    put(&mut body, 0xCD - 5, &2_u64.to_le_bytes());
    let mut out = item(3, &body);
    put(&mut out, 4, &uid.to_le_bytes());
    for at in [0x20, 0x24, 0x28] {
        put(&mut out, at, &9_f32.to_le_bytes());
    }
    out
}

/// The entry of a road in the file beside its sector; the sizes are in 0.1 m.
fn road_ground(uid: u64, sizes: [u16; 2], quads: &[u8]) -> Vec<u8> {
    let mut right = vec![0; 0x62];
    put(&mut right, 0, &uid.to_le_bytes());
    put(&mut right, 0x28, &sizes[0].to_le_bytes());
    let mut left = vec![0; 0x52];
    put(&mut left, 0x18, &sizes[1].to_le_bytes());
    [&right, quads, &left, quads, &[0; 102]].concat()
}

#[test]
fn the_ground_of_a_road_is_in_the_file_beside_the_sector() {
    let data = sector(&[road(600), road(601), road(602)]);
    let grass = block(&[GRASS, WATER], 1, 2, &[0x00, 0x11], &[]);
    let sides = [
        vec![0; 16],
        road_ground(600, [0, 0], &grass),
        road_ground(601, [250, 0], &grass),
    ]
    .concat();
    let parsed = Sector::parse(&data).unwrap();
    let water = HashSet::from([WATER]);
    let ground = |sides| {
        parsed.ground(&data, sides, &water, &|low, high| {
            assert_eq!((low, high), ([0.0; 3], [9.0; 3]));
            true
        })
    };
    // 600 is a bridge, with nothing beside it, and 602 has no entry.
    let found = ground(Some(&sides)).unwrap();
    let [
        Surface::Strip {
            start,
            end,
            road,
            sides: on,
        },
    ] = &found[..]
    else {
        panic!("{found:?}");
    };
    assert_eq!((*start, *end, *road, on.len()), (1, 2, Some(5), 1));
    assert!(on[0].right);
    assert_eq!(on[0].size, 25.0);
    let slope = Slope {
        profile: 77,
        coefficient: 2.0,
    };
    assert_eq!(on[0].slopes, [slope; 2]);
    assert_eq!(on[0].quads.wanted, [true, false], "not the water");

    assert_eq!(ground(None).unwrap(), []);
    for len in 0..sides.len() {
        let _ = ground(Some(&sides[..len]));
    }
    assert!(ground(Some(&sides[..sides.len() - 250])).is_err());
    let far = parsed.ground(&data, Some(&sides), &water, &|_, _| false);
    assert_eq!(far.unwrap(), []);
}

#[test]
fn ground_is_every_strip_and_patch_but_for_its_water() {
    let mixed = block(&[GRASS, WATER], 2, 1, &[0x00, 0x11], &[]);
    let lake = block(&[WATER], 1, 1, &[0], &[]);
    let data = sector(&[terrain(&mixed, &lake), patch(&mixed), patch(&lake)]);
    let parsed = Sector::parse(&data).unwrap();
    let found = parsed.ground(&data, None, &HashSet::from([WATER]), &|_, _| true);
    let found = found.unwrap();
    assert_eq!(found.len(), 2);
    let Surface::Strip { sides, .. } = &found[0] else {
        panic!("{found:?}");
    };
    assert_eq!(
        (sides.len(), &sides[0].quads.wanted[..]),
        (1, &[true, false][..])
    );
}
