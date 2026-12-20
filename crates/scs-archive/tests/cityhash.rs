//! The path hash against two independent sources.

use scs_archive::city_hash64;

/// Hashes of real paths, **taken from the game's own archives** (ETS2
/// 1.62.4.2): each path was looked up in `base_map.scs`, `version.scs`,
/// `locale.scs` or `def.scs` and found stored under exactly this hash. The
/// lengths cover every branch of the algorithm up to 69 bytes.
const FROM_GAME_ARCHIVES: &[(&str, u64)] = &[
    ("", 0x9ae1_6a3b_2f90_404f),
    ("map", 0x3543_ec1d_7015_6653),
    ("locale", 0x8d93_23ef_8acf_7b46),
    ("version.sii", 0x02d3_3850_6339_918d),
    ("map/europe.mbd", 0x9e6d_6392_74b4_d82f),
    ("map/europe.external.sii", 0xbbe9_08ac_daba_cd64),
    ("map/europe/sec+0000+0000.base", 0xc6c0_3649_95a4_439a),
    ("map/europe/sec+0000+0001.desc", 0x1a5c_f3d0_20df_6478),
    ("map/europe/sec+0000+0002.data", 0x8121_f2a8_afff_01cb),
    ("map/europe/sec-0001-0001.snd", 0xd3bf_0555_5d8c_e73b),
    (
        "def/vehicle/truck/daf.xf/accessory/b_grill",
        0x6874_bfaf_cbfc_c763,
    ),
    (
        "def/vehicle/truck/daf.xf/accessory/b_grill/shape1.sii",
        0xaf50_bb7c_5495_04fc,
    ),
    (
        "def/vehicle/truck/daf.xf/interior/sound_stick_park_brake_off.soundref",
        0xb58c_722c_c8fc_a0ea,
    ),
];

#[test]
fn hashes_match_the_ones_stored_in_the_real_game_archives() {
    for (path, expected) in FROM_GAME_ARCHIVES {
        assert_eq!(city_hash64(path.as_bytes()), *expected, "path {path:?}");
    }
}

/// `tests/data/cityhash_vectors.txt` holds `<hex input> <hex hash>` lines
/// (`-` is the empty input), sampled from the test vectors of the MIT licensed
/// ScsFileBrowser-RS project, which produced them with a C implementation of
/// CityHash 1.0.3. They reach the multi-block loop (inputs over 128 bytes),
/// which no real archive path does.
#[test]
fn hashes_match_a_c_implementation_for_all_lengths() {
    let text = include_str!("data/cityhash_vectors.txt");
    let mut lengths = Vec::new();
    for line in text.lines() {
        let (input, expected) = line.split_once(' ').expect("two columns");
        let input: Vec<u8> = if input == "-" {
            Vec::new()
        } else {
            (0..input.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&input[i..i + 2], 16).expect("hex"))
                .collect()
        };
        let expected = u64::from_str_radix(expected, 16).expect("hex");
        assert_eq!(city_hash64(&input), expected, "length {}", input.len());
        lengths.push(input.len());
    }
    assert!(lengths.contains(&0) && lengths.contains(&257) && lengths.len() > 25);
}
