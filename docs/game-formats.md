# Game file formats (SCS)

Reference for the Euro Truck Simulator 2 (ETS2) and American Truck Simulator (ATS) file formats that CabPilot reads, as its own parsers read them today, with the measurements that back each layout. The formats have no public specification. Every layout here was re-derived and checked against real files (the base game, its DLC maps and a large map mod set); where a layout comes from public community tools it was used as a format reference only, and no code was copied (license review: [licenses/README.md](licenses/README.md)).

The formats are documented beside the code that reads them; this page says where, and holds what they share.

| Format | Documented in |
|---|---|
| HashFS and ZIP archives, textures | [scs-archive](../crates/scs-archive/README.md#archives) |
| Mount order, game log, active mods, `profile.sii` | [scs-vfs](../crates/scs-vfs/README.md#virtual-file-system-and-mount-order) |
| Definition files, tokens, sectors, nodes, roads, prefab descriptors, traffic lights, speed cameras, cities, ferries, models, ground and water, localization | [scs-map](../crates/scs-map/README.md#text-definition-files-sii--sui) |
| Prefab placement and shape, facilities and icons | [scs-world](../crates/scs-world/README.md#placement) |
| The picture under the game map | [map-build](../crates/map-build/README.md#the-picture-under-the-game-map) |

How they become a map package is in [map-pipeline.md](map-pipeline.md). Input-handling rules are in [security.md](security.md).

## Scope and conventions

- Measured on ETS2 pack set 1.62.4.2: base game, 11 DLC maps (Balkan East and West, Baltic, East, France, Greece, Iberia, Iceland, Italy, North, Polar) and one large map mod set (a map mod, three add-ons and one connection mod, plus other installed mods). "Base + DLC" below means the first two. Where a figure names no game it is ETS2's. ATS shares the formats: on pack set 1.62.3.2, `map/usa` of the base game with its installed DLCs (1,850 sectors) and with a ProMods Canada mod set (1,946 sectors) was built with no sector skipped. The drawn map, coordinates and routes of ATS have been checked on a few jobs in the game.
- All integers are little-endian. `u8/u16/u32/u64` unsigned, `i32` signed, `f32` IEEE single.
- Every file read here is untrusted input (mods can ship anything). Each parser bounds-checks reads, checks counts against the file length before allocating, and returns a named error instead of guessing. Limits are collected in [Limits for untrusted input](#limits-for-untrusted-input).
- Nothing in these crates writes to disk or extracts archives to disk.
- Crates: `scs-archive` (containers and textures), `scs-vfs` (mounts, game log, profile), `scs-map` (sector, descriptor and definition parsers), `scs-world` (definitions library, placement, facilities).

## Units and coordinate conventions

| Quantity | Convention |
|---|---|
| World plane | meters; x east, z south (north is -z), y up (height) |
| Node position | `i32 / 256` meters; item position `f32` meters |
| Heading | node forward is the quaternion applied to -Z; identity rotation faces north |
| Sector | 4000 m square; index `floor(coordinate / 4000)`; name `sec` + sign and 4 digits for x, then z |
| Prefab-local coordinates | f32 meters, `[x, z]`, in the prefab's own frame; placement rotates about the vertical axis and translates |
| Model box | meters in the model's own axes (x, y up, z), scaled by the item's scale |
| Ferry connection positions | 1/256 m in the file; meters after reading |
| Speed limits | km/h, or mph for a country with `imperial_units: true` in its definition (the US states of ATS, the UK of ETS2); 0 means none |
| Country label and ui map center | world meters, x east and z south (center and size units: see [The picture under the game map](../crates/map-build/README.md#the-picture-under-the-game-map)) |
| Quaternion order | `[w, x, y, z]` |

A road's left and right are relative to its direction (start node to end node). The meaning of left and right in countries with left-hand traffic (the Scotland DLC is in the base archives) was not checked.

## Limits for untrusted input

Archive limits (`Limits::default`), checked against the real file length before any allocation or seek:

| Limit | Value |
|---|---|
| Entries per archive | 4,000,000 |
| Entry or metadata table, stored or inflated | 256 MiB |
| One entry, inflated | 512 MiB |
| Files returned by one walk | 4,000,000 |
| Small texture pixels | 64 KiB (stored at most 64 KiB + 64) |
| Large texture pixels | caller's limit (the map builder uses 64 MiB); stored at most `limit + limit/8 + 64 KiB` |

Other limits:

| Item | Limit |
|---|---|
| Game log | 32 MiB, newline-terminated, unchanged while read |
| `profile.sii` file / inflated text | 4 MiB / 16 MiB |
| Mods per profile / bytes per mod entry | 1000 / 512 |
| Profile name | 40 characters; 64 profiles listed |
| Prefab descriptor spawn, trigger, nav-curve tables | 10,000 entries each (more reads as empty) |
| Map point neighbours | 6 |
| Compound nesting | none allowed (refused) |
| Sector counts | each count must fit the rest of the file; negative is corrupt |

Behavior rules:

- Inflation stops one byte past the claimed size; a mismatch in either direction is `Corrupt`.
- ZIP entry names with `..`, `.`, empty or `:` components are not exposed; `\` becomes `/`. Encrypted ZIP entries are refused; [plain ones that are only marked as encrypted](../crates/scs-archive/README.md#zip) are read, without comparing their checksum.
- Names taken from a log, `versions.sii` or a profile that become path parts are validated first (no separators, `..`, drive or stream markers, control characters); Workshop ids must be digits; module names `[A-Za-z0-9_]+`; material texture sources stay inside their folder.
- Unsupported things return a named error: other hash methods, other HashFS versions, GDeflate on non-textures, other ZIP methods, encrypted ZIP entries, sector versions outside 880 to 907, kinds without a confirmed layout, descriptor versions below 21.
- Tests truncate valid archives, sectors and descriptors at every length and corrupt every byte (including all-ones counts) in both HashFS versions and ZIP; nothing panics or hangs. Memory use under attack was not measured, and no coverage-guided fuzzing has been run; the limits are what bounds allocation. See [testing.md](testing.md) and [security.md](security.md).

## Known gaps

- Sector layouts for road, terrain, company, trajectory, curve, model and visibility-area items older than their minimum confirmed versions; road sides in 880 to 900 and 902 to 905. Sectors of other mods in versions 880 to 906 that hold those kinds are refused with `UnverifiedLayout`.
- Prefab descriptor versions 21 to 23 (no real file), and salted HashFS archives (no real file).
- Spawn point types 1, 2, 5, 8, 9, 10, 14 (as a drawn kind), 19, 20, 25; service item type 4; the unread bytes of the item header (0x18 to 0x33), node (0x24 to 0x33) and sector header (0x04 to 0x0f); the meaning of the prefab item's part and connection lists.
- Road widths and lane positions (road template `.pmd`/`.pmg` models are not read); which side a one-way look's lane is on.
- `.desc` and `.snd` sector files, and what of `.data` is not the ground beside the roads; textures with several mip levels or block-compressed formats; `base` and `dlc_*` parts in an unpacked mod folder.
- Other game versions, left-hand traffic semantics.
- Which of several overlapping subdirectory views the game mounts first; the game's own mount order for base archives versus file-name order.
- Larger roundabouts, ramps in other regions and a drive on a map mod have not been compared with a truck.
- The unread fields of the `ScsC` header (0x04 to 0x23 and 0x34 to 0x37) and any change of the container or key in a future game version.
