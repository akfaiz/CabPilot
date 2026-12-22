# Game file formats (SCS)

Reference for the Euro Truck Simulator 2 (ETS2) file formats that CabPilot reads, as its own parsers read them today, with the measurements that back each layout. The formats have no public specification. Every layout here was re-derived and checked against real files (the base game, its DLC maps and a large map mod set); where a layout comes from public community tools it was used as a format reference only, and no code was copied (license review: [licenses/README.md](licenses/README.md)).

How these formats are turned into a map package is in [map-pipeline.md](map-pipeline.md). Crate layout is in [architecture.md](architecture.md). Input-handling rules are in [security.md](security.md). Test strategy is in [testing.md](testing.md); inspection tools are in [development.md](development.md).

## Contents

1. [Scope and conventions](#1-scope-and-conventions)
2. [Archives](#2-archives)
3. [Textures](#3-textures)
4. [Virtual file system and mount order](#4-virtual-file-system-and-mount-order)
5. [Game log and active mods](#5-game-log-and-active-mods)
6. [Profiles and profile.sii](#6-profiles-and-profilesii)
7. [Text definition files (.sii / .sui)](#7-text-definition-files-sii--sui)
8. [Tokens](#8-tokens)
9. [Map sectors](#9-map-sectors)
10. [Nodes, roads and road looks](#10-nodes-roads-and-road-looks)
11. [Prefabs](#11-prefabs)
12. [Facilities, overlays and icons](#12-facilities-overlays-and-icons)
13. [Cities, companies, countries, ferries](#13-cities-companies-countries-ferries)
14. [Model definitions and buildings](#14-model-definitions-and-buildings)
15. [Photo albums and localization](#15-photo-albums-and-localization)
16. [The picture under the game map](#16-the-picture-under-the-game-map)
17. [Units and coordinate conventions](#17-units-and-coordinate-conventions)
18. [Limits for untrusted input](#18-limits-for-untrusted-input)
19. [Known gaps](#19-known-gaps)

## 1. Scope and conventions

- Measured on ETS2 pack set 1.62.4.2: base game, 11 DLC maps (Balkan East and West, Baltic, East, France, Greece, Iberia, Iceland, Italy, North, Polar) and one large map mod set (a map mod, three add-ons and one connection mod, plus other installed mods). "Base + DLC" below means the first two. ATS is not installed on the measurement machine; `map/usa` was never seen (ASSUMPTION: ATS shares the formats; unverified).
- All integers are little-endian. `u8/u16/u32/u64` unsigned, `i32` signed, `f32` IEEE single.
- Every file read here is untrusted input (mods can ship anything). Each parser bounds-checks reads, checks counts against the file length before allocating, and returns a named error instead of guessing. Limits are collected in [section 18](#18-limits-for-untrusted-input).
- Nothing in these crates writes to disk or extracts archives to disk.
- Crates: `scs-archive` (containers and textures), `scs-vfs` (mounts, game log, profile), `scs-map` (sector, descriptor and definition parsers), `scs-world` (definitions library, placement, facilities).

## 2. Archives

The container is chosen from the first four bytes, never from the file extension: `SCS#` is HashFS, `PK\x03\x04` or `PK\x05\x06` is ZIP, anything else is `NotHashFs`. Both containers implement one `Archive` interface (`exists`, `is_directory`, `read`, `list`, `walk_files`, `hidden_names`, plus texture reads). Paths use `/`, no leading or trailing slash; the root is the empty path. Lookups are exact (case-sensitive) in this reader.

### 2.1 HashFS (`SCS#`), versions 1 and 2

Header (common part):

| Offset | Type | Field |
|---|---|---|
| 0x00 | u32 | magic `SCS#` |
| 0x04 | u16 | version: 1 or 2 (other values: `UnsupportedVersion`) |
| 0x06 | u16 | salt |
| 0x08 | u32 | hash method, must be `CITY` (else `UnsupportedHashMethod`) |
| 0x0c | u32 | entry count (limit 4,000,000) |

Version 1 (header 0x14 bytes read; `0x10 u32` offset of the entry table). Entries are 0x20 bytes:

| Offset | Type | Field |
|---|---|---|
| 0x00 | u64 | path hash |
| 0x08 | u64 | data offset |
| 0x10 | u32 | flags: bit 0 = directory, bit 1 = zlib |
| 0x14 | u32 | CRC (not checked by this reader) |
| 0x18 | u32 | size (inflated) |
| 0x1c | u32 | stored size |

Version 2 (header 0x2c bytes):

| Offset | Type | Field |
|---|---|---|
| 0x10 | u32 | stored (zlib) size of the entry table |
| 0x14 | u32 | metadata word count |
| 0x18 | u32 | stored (zlib) size of the metadata table |
| 0x1c | u64 | entry table offset |
| 0x24 | u64 | metadata table offset |

Both tables are zlib streams that must inflate to exactly `count * 16` and `words * 4` bytes. A v2 entry is 16 bytes:

| Offset | Type | Field |
|---|---|---|
| 0x00 | u64 | path hash |
| 0x08 | u32 | index of its first metadata word |
| 0x0c | u16 | metadata word count |
| 0x0e | u16 | flags: bit 0 = directory |

A metadata word has a type in the top byte and a word offset in the low 24 bits, pointing into the metadata table:

| Type | Meaning | Body |
|---|---|---|
| 0x80 | plain file data | 16-byte descriptor |
| 0x81 | directory listing data | 16-byte descriptor |
| 0x01 | texture image info | two u32 words (see [section 3](#3-textures)) |
| 0x02 | texture sampler | not read |
| 0x82 and above | texture pixel data | 16-byte descriptor; the first one seen is used (observed type: 0x84) |

Data descriptor (16 bytes, four u32 words):

| Word | Content |
|---|---|
| 0 | stored size in the low 28 bits; compression in the top 4 bits |
| 1 | inflated size in the low 28 bits |
| 2 | unused |
| 3 | data offset divided by 16 |

Compression nibble: 0 = none, 1 = zlib, 3 = GDeflate (textures only), anything else = `UnsupportedCompression`. For a plain entry the walk of its metadata words stops at the first 0x80 or 0x81 word. An entry with neither has no plain data (`NoPlainData` on `read`): these are the texture entries. When a hash appears twice, the last entry wins.

### 2.2 Entry lookup: CityHash64

A path is hashed with CityHash64, version 1.0.3 of Google's algorithm (not interchangeable with 1.0.2 or 1.1). The hashed string is `<salt in decimal, only if the salt is nonzero><path>` with no leading or trailing slash. The root directory is the empty string. The hash selects the entry directly; the archive stores no names for files, only for directory listings.

- Evidence: every one of the 900,000+ listed paths of the base game and of the installed mod archives hashes to an existing entry. 13 hashes taken from real archives (path lengths 0 to 69) and 29 reference vectors from a C implementation (lengths 0 to 257, reaching the multi-block loop) are pinned in tests.
- All 118 game archives are version 2 with salt 0. A nonzero salt was never seen in a real archive: the salt rule is implemented from a format reference and tested only synthetically (ASSUMPTION: unverified against real data).
- The hash function was written after reading a public MIT-licensed Rust port of CityHash; the Google notice is kept in the source. Details: [licenses/README.md](licenses/README.md).

### 2.3 Directory listings

A directory is an entry whose data is a listing, found by hashing the directory path. Names in listings are the only place file names exist.

- v2 listing: `u32 count`, then `count` length bytes (one byte each), then the names back to back. A leading `/` marks a subdirectory.
- v1 listing: text lines; a leading `*` marks a subdirectory.
- A listing with more names than bytes, or names running past its end, is `Corrupt`.
- Names that are not valid UTF-8 are left out of the listing and counted (`hidden_names`). Mod archives made on systems with a non-UTF-8 code page store raw bytes (seen: byte `0x97`, an em dash in Windows code pages, in Polish file names); the game hashes those bytes, and a Rust string cannot carry them. 19 such names were found in the installed mod archives.
- `walk_files(dir)` follows listings depth-first, skips directories already visited (a listing that names its own parent cannot loop), skips a listed directory whose entry is missing, and stops with `TooLarge` at 4,000,000 files.
- Archives without a root listing: the game's `locale.scs` and every v1 mod archive store no listing for the root. `walk_all` then probes the usual top-level folders (`KNOWN_ROOTS`: `automat`, `contentbrowser`, `custom`, `def`, `effect`, `font`, `locale`, `map`, `material`, `model`, `model2`, `prefab`, `prefab2`, `road_template`, `sound`, `system`, `ui`, `uilab`, `umatlib`, `unit`, `vehicle`) and reports `root_listed = false`. Files stored directly in the root of such an archive cannot be discovered that way and must be requested by name. The list is a guess from what the game and installed mods use; data under another top-level folder is missed by a walk (a lookup by name still works).

Measured with a read-only `verify` pass (walk every listing, check that each listed path hashes to an entry, inflate every file):

| Set | Archives | Files walked | Hash not found | Unreadable | Inflated |
|---|---|---|---|---|---|
| Game folder | 118 (all v2, salt 0) | 642,372 | 0 | 0 | 24.68 GB |
| Installed mods | 35 (16 ZIP, 19 HashFS v1) | 261,267 | 0 | 0 | 46.25 GB |

Also: 144,068 texture entries in the game archives have no plain data (by design); 2 game archives and all 19 v1 mod archives were walked from `KNOWN_ROOTS`; the largest archive (`base.scs`, 10.7 GB, 185,466 entries) verified in about 20 s. The map archive `base_map.scs` holds 282 sectors of five files each, `map/europe/sec±XXXX±YYYY.{base,data,desc,aux,snd}`.

Reading correctness was established by exact hash lookup plus "inflates to the declared size with a valid zlib or ZIP checksum". Extracted bytes were not compared with another tool's output (ASSUMPTION: no silent size-preserving misreads, because the lookup is by exact hash).

### 2.4 ZIP

Stored and deflate entries only. Other methods give `Unsupported`; encrypted entries give `Encrypted` and are never worked around. The ZIP central directory is read through a library; entry names are then normalized:

- `\` becomes `/`; leading and trailing `/` are removed.
- An entry whose name is empty, has an empty, `.` or `..` component, or a component containing `:` is never exposed: it cannot be listed, found or read. These are counted as skipped (`hidden_names`).
- Directories are implied by file paths.
- The size in the central directory is a claim: inflating stops one byte past it, and a different result is `Corrupt`.

### 2.5 Bomb handling

zlib inflation (tables and entries) is capped at `expected + 1` bytes, so a stream larger than declared is refused after one extra byte. Entry offset plus stored size must lie inside the file (checked before any seek). Uncompressed entries require `stored == size`.

## 3. Textures

Textures live only in HashFS v2 archives. A texture path (`.tobj`) has no plain data. Its metadata words give (checked on the 264 company logos of `base.scs`, all alike):

| Word type | Content |
|---|---|
| 0x01 image | word A: `(width - 1)` in bits 0..16, `(height - 1)` in bits 16..32. Word B: `mip count - 1` in bits 0..4, DXGI format number in bits 4..12 |
| 0x02 sampler | not read |
| 0x82 and above (observed 0x84) | pixel data descriptor, same 16-byte layout as plain entries, compression 3 |

Compression 3 is DirectStorage GDeflate. Stream header: `u8 4`, `u8 0xfb` (bitwise not of 4), `u16` tile count, `u32` flags (tile size index in bits 0..2, size of the last tile in bits 2..20; 0 means a full tile), then the tiles. Tiles hold up to 64 KiB of pixels each. The decoder is the C code of a public libdeflate fork, through the `gdeflate-sys` crate; it is the only `unsafe` in the reader. Input length, output size and tile count are checked first, and the output buffer is exactly the declared size.

- One-tile form (`read_texture`): after the flags word comes one `u32` (the compressed size of the single tile), then the tile. Limit: 64 KiB of pixels, stored size at most 64 KiB + 64. All 264 company logos are one tile.
- Multi-tile form (`read_large_texture`, caller gives a pixel limit): flags must have tile size index 1 (64 KiB). After the header comes one `u32` per tile: entry 0 is the stored size of the last tile, entry `i >= 1` is the offset of tile `i` in the data that follows (tile 0 is at offset 0). The last tile must end exactly where the data ends. The stored size is bounded by `limit + limit/8 + 64 KiB`.
- Pixel formats read (DXGI numbers): 28 and 29 (RGBA, linear and sRGB), 87 and 91 (BGRA), 88 and 93 (`B8G8R8X8`, the fourth byte is not alpha). Everything is returned as RGBA with R and B swapped for BGRA/BGRX. Only single-level (one mip) 8-bit images are read; block-compressed formats (BC1, BC3, BC7) and multi-mip textures give `Unsupported`, and a mod logo in such a format gets no logo.
- Row pitch: every row starts at a multiple of 256 bytes and the last row is not padded. A 128-pixel-wide image has no padding; a 32-pixel-wide image has 128 bytes of padding after each 128-byte row. Reading this without the pitch produces streaks.
- Measured: the 264 company logos of `base.scs` are all 128 x 32, one level, format 91, 16 KB.
- `.tobj` files of mods are text-like files that contain the path of a `.dds`; that form is handled by the map builder (a path ending `.dds`, starting `/`), not by `scs-archive`.

## 4. Virtual file system and mount order

`scs-vfs` mounts archives in an order; a path present in several mounts is served from the last mount that holds a file at it. Directory listings are merged over all mounts (sorted, de-duplicated; a mount whose listing is damaged contributes nothing). `is_directory` is true if any mount has the directory. Texture reads go to the last mount that has the path.

Mount order used:

1. Game archives: for a profile build, the known base archives and installed `dlc_*.scs` files, sorted by path. They must include `base.scs`, `base_map.scs` and `def.scs`, and must all lie directly in the game folder. The pack-set version is read from `version.sii` inside `version.scs`. For a by-hand diagnostic mount, every `.scs` file directly in the game folder in file-name order.
2. Mods, in the profile's order (the game's order), later mods over earlier ones.

The game's own order for its base archives was not compared with the name-sorted order (ASSUMPTION: no file exists in two base archives with different content; unverified). The rule "last mount wins" is the game's convention but was not observed on a file that two mods both contain. For prefab definitions no token had two different descriptors; for other files override behavior was not measured.

Subdirectory mounts: the game can mount a mod archive with a "requested subdirectory": only that folder is visible and it serves as the archive's root. The profile build recognizes ZIP mod `base` and `dlc_*` directories (one part per installed matching DLC); nested ZIP parts are unsupported. `scs-vfs` mounts each view as an archive of its own, named `file#folder`; the archive's root files and the other folders are not visible. The folder name must be a plain name (`[A-Za-z0-9_.-]`, not `.` or `..`) and must exist. Mounting several views of one archive is refused when two of them serve the same file path (the game's precedence would matter).

Unpacked mods (folders instead of archives) are not mounted. See [section 5](#5-game-log-and-active-mods) for when such a mod is tolerated.

## 5. Game log and active mods

The game writes `game.log.txt` in the user folder (default `<user profile>/Documents/Euro Truck Simulator 2/`; the path can be configured). It is plain text and describes the last session only. Lines have the form `H:MM:SS.mmm : <message>`. The log is untrusted text and is read with bounds: at most 32 MiB, decoded as lossy UTF-8, and a snapshot is refused if it does not end in a newline or if its length or modification time changed while it was read (the caller retries).

Lines used:

| Message | Meaning |
|---|---|
| `log created on : ...` | start of a new session in the file; resets everything collected so far |
| `[ufs] Loaded pack set version <v>` | game version, for example `1.62.4.2` |
| `New profile selected: '<name>'` | profile selected |
| `[mods] Active <N> mods (local: a, workshop: b)` | a new mod list begins (clears the previous list) |
| `[mods] Active local mod <package> (name: <n>, version: <v>, author: <a>)` | one active local mod |
| `[mods] Active workshop mod ID <id> (name: ..., version: ..., author: ...)` | one active Workshop mod |
| `[fs] device <path> mounted to core pool.` / `scs pool.` / `mod pool.` | archive mounts (base and mod) |
| `[zipfs] <name>: Created, requested subdirectory: <dir>, N entries (M entries in requested subdirectory)` | a mod mounted by folder; the following `mod pool` mount lines do not name the folder |
| `Map '/map/<module>.mbd' loading started` / `Map loaded` / `Map unloaded` | map module load state; module is `[A-Za-z0-9_]+` |
| `[fs] device ... unmounted` | invalidates the load state |
| `[CabPilot] session <hex>` | written by the CabPilot plugin after initialization (see [telemetry.md](telemetry.md)) |

Of several lists in one file, the last wins. Unknown lines are ignored; parsing cannot fail. The list order is the order the game mounts the mods (observed: the mods the log lists resolve to the archives its own mount lines name).

Resolving a mod to files:

- Local mod: `<user folder>/mod/<package>.scs`, then `.zip`; else a folder `<package>` (reported as an unpacked folder, not mounted).
- Workshop mod: folder `<library>/steamapps/workshop/content/227300/<id>/` (the library is the one the game folder is in). Its `versions.sii` holds `package_version_info` blocks with `package_name`, repeated `compatible_versions[]` (patterns such as `1.62.*`, where `*` matches the rest) and `informational`. The first non-informational package that fits the game version is used; a package listing no versions fits every version. The package is then `<package>.scs`, `.zip`, or a folder.
- A package name must be one path component (no separators, `..`, `:`, NUL or control characters); a Workshop id must be all digits. Anything else is unresolved.
- An unpacked folder mod is accepted only if its top level has no `map` folder, no folder starting with `prefab`, and no `def/world` folder (case-insensitive), because those are all the map builder reads. Such a mod is neither mounted nor hashed, but it is named in the map identity. Any folder that cannot be inspected, is not a plain folder, or carries one of those is refused. Observed: Workshop sound packs are mounted by the game as folders.
- Mods mounted by subfolder appear once per folder; the log's `[zipfs]` lines are paired in order with the `mod pool` mount lines of the same archive file name. An announced folder with no mount, more mounts than folders, the same archive mounted whole and by folder, an unreadable `[zipfs]` line or an invalid folder name make the mount list ambiguous and the identity is refused.

How the mount list is turned into a map identity is described in [map-pipeline.md](map-pipeline.md) and [telemetry.md](telemetry.md). Limits of the log as a source: it reflects the last session, a map mod shipped as a folder would be missed (none of the real folder mods carried map data), and the game's own overlay order for overlapping subdirectory views is unverified.

## 6. Profiles and profile.sii

Profile folders live under `<user folder>/profiles` and `<user folder>/steam_profiles`, and under Steam Cloud at `<steam>/userdata/<account id>/227300/remote/{profiles,steam_profiles}` (for the Steam folder the game is in, any library listed in its `libraryfolders.vdf`, or the default install). Of one profile found in several places, the newest `profile.sii` is used.

The folder name is the profile name written as hex of its UTF-8 bytes. Example with a made-up name: `Driver` is folder `447269766572`. A folder is accepted as a profile only if it decodes to a valid name (non-empty, at most 40 characters, no control characters) that re-encodes to the same folder name (either hex case); at most 64 profiles are listed.

`profile.sii` is either plain text (`SiiNunit`) or a `ScsC` container. The file belongs to the player and is read-only here: there is no encrypting code and nothing is ever written to a profile.

`ScsC` container:

| Offset | Size | Content |
|---|---|---|
| 0x00 | 4 | magic `ScsC` |
| 0x04 | 32 | not read (unverified; ASSUMPTION: a signature or hash) |
| 0x24 | 16 | AES initialization vector |
| 0x34 | 4 | not read (unverified; ASSUMPTION: the inflated length) |
| 0x38 | rest | AES-256-CBC ciphertext, no padding |

The cipher key is a fixed 32-byte value that is the same in every installation of the game and is published by public community tools; it is deliberately not reproduced in this document. After decryption (a trailing partial 16-byte block is dropped) the data is a zlib stream followed by zero padding; the inflated text is capped. A binary `BSII` profile is refused with an error. The decoded text must start with `SiiNunit` (after an optional BOM).

Fields taken from the first `user_profile` unit (everything else is ignored):

| Key | Use |
|---|---|
| `profile_name` | the profile's name; quoted only when needed |
| `map_path` | `"/map/<module>.mbd"`; module is `[A-Za-z0-9_]+` (for example the Europe map or a map mod's module) |
| `active_mods[<index>]` | `"<mod name>\|<display name>"`; sorted by index, in the game's order |

A mod name is a local mod's file stem, or `mod_workshop_package.<16 hex digits>` for a Workshop item (the hex is the Workshop item number; the decimal number is the folder name under the Workshop content folder). SII strings may be quoted with escapes `\"`, `\\`, `\n`, `\t`, `\r`, `\xNN` (bytes, UTF-8), or be a bare word.

Limits: file at most 4 MiB, inflated text at most 16 MiB, at most 1000 mods, at most 512 bytes per entry; a damaged, cut or binary file is an error, never a guess.

Verified on four real profiles of the measurement machine: the mods read from a profile that was played in the session matched the log's list in the same order. Not verified: a game update could change the container or the key; then the read fails and the profile is reported as unreadable.

What a profile file cannot prove: which mods a running game actually mounted (the file is rewritten while the game runs and lists mods the game may have skipped). The log is the source for the live match.

## 7. Text definition files (.sii / .sui)

Definitions are plain text: `unit_type : unit.name { key: value ... }`, with `#` and `//` comments, values that may be quoted strings, numbers, `(a, b, c)` tuples, and `key[]: value` list entries. `.sui` files are includes with the same syntax. The parsers read only the small part they need and **skip text that does not fit** instead of failing, because mods edit these files by hand. A header that appears while another block is open drops the unfinished block. Unit types are matched as whole words (`road_look_template` is not `road_look`). Files of the base game, every DLC and every mounted mod are read, in the mounted listing order; where a token or name is defined twice the first definition wins (a redefinition with different content is counted as a conflict).

| Definition | Location | Unit and fields read |
|---|---|---|
| Prefab | `def/world/prefab*.sii` | `prefab_model : prefab.<name>` with `prefab_desc: "<path>.ppd"` |
| Road look | `def/world/road_look*.sii` | `road_look : road.<name>`: `name`, `road_size_left`, `road_size_right`, `road_offset`, `lanes_left[]`, `lanes_right[]` |
| Lane speed class | `def/world/traffic_lane*.sii` | `traffic_lane_data : traffic_lane.<name>` with `speed_class` |
| Model | `def/world/model.sii`, `def/world/model.<x>.sii` | `model_def : model.<name>` with `model_desc: "<path>.pmd"` |
| City | `def/city/*.sui`, `def/city/*.sii`, `def/city*.sii` | `city_data : city.<id>`: `city_name`, `population` |
| Company | `def/company/*.sui`, `def/company/*.sii`, `def/company*.sii` | `company_permanent : company.permanent.<id>`: `name` |
| Country | `def/country/*.sui`, `.sii` | `country_data : country.data.<key>`: `country_id`, `name`, `pos: (x, y, z)` |
| Speed limits | `def/country/<key>/speed_limits*.sii` | `country_speed_limit` blocks: `vehicle_speed_class`, `lane_speed_class[]`, `limit[]`, `urban_limit[]`, `max_limit[]` |
| Ferry port | `def/ferry/*.sui` (or `.sii`) | `ferry_data : ferry.<port>` with `ferry_name` |
| Ferry line | `def/ferry/connection/*.sii` | `ferry_connection : conn.<from>.<to>`: `connection_positions[n]`, `connection_directions[n]`, `distance`, `time` |
| Photo album | `def/photo_album/viewpoints.sui`, `landmarks.sui` | `photo_album_item`: `name`, `objects_uid[]` |
| Localization | `locale/en_us/*.sui`, `*.sii` | `key[]` / `val[]` pairs |
| World picture | `def/map_data.sii`, `def/map_data/ui_map.sui`, `def/climate.sii` | see [section 16](#16-the-picture-under-the-game-map) |

## 8. Tokens

Map items refer to prefabs, road looks, cities, companies, ferry ports, models and trigger actions by a 64-bit token, which is a name packed in base 38 (not a hash): up to 12 characters from `0-9`, `a-z`, `_`; the digit values are `0-9` = 1..10, `a-z` = 11..36, `_` = 37; the first character is the lowest digit; zero digits inside a token cannot be spelled. Upper case is lowered when encoding, as the game does. 38^12 is below 2^64, so 12 characters never overflow. A name longer than 12 characters or with another character has no token (its definition is skipped). The unit name after the first dot in a definition (`prefab.share_02`, `road.look1`, `city.dusseldorf`, `model.3`, `ferry.calais`) is what is encoded.

Correctness check: every one of the 257,936 road items of base + DLC finds its road look by token, with no unknown token; every prefab item finds a definition (see sections 10 and 11).

## 9. Map sectors

The map is a grid of 4000 m squares (`SECTOR_SIZE`). A sector index is `floor(x / 4000)`, `floor(z / 4000)`. The files are named `sec<sign><4 digits><sign><4 digits>` for the x and z index, for example `sec-0015-0027` or `sec+0003+0006`, in `map/<module>/` (module `europe` for the base game; a map mod uses its own module). Each sector has five files: `.base`, `.aux`, `.data`, `.desc`, `.snd`. CabPilot reads `.base` and `.aux`; `.data`, `.desc` and `.snd` are not read.

Both `.base` and `.aux` use the same container, parsed by `Sector::parse`:

| Offset | Type | Field |
|---|---|---|
| 0x00 | i32 | sector version |
| 0x04 | 12 bytes | not read |
| 0x10 | u32 | item count |
| 0x14 | | items, back to back |
| after items | i32 | node count |
| | 0x38 each | nodes (section 10) |
| after nodes | i32 + u64 each | visibility-area children (uids); present from version 891, absent below |

The walk is its own proof: the nodes follow a run of variable-size items, so every item must be sized exactly right to reach them. The parser requires the walk to end exactly at the end of the file (`SizeMismatch` otherwise), and a wrong size in any kind therefore shows up as a failure rather than as silently wrong data. The item count must not exceed `(file length - 0x14) / 0x34`.

Errors: `Truncated`, `Corrupt` (negative count, count larger than the file, impossible size), `UnsupportedVersion`, `UnverifiedLayout { kind, version }`, `UnknownItem { kind, offset }`, `SizeMismatch`. The map builder counts a sector that fails as skipped and carries on.

### 9.1 Versions

Versions 880 to 907 are read; anything outside is `UnsupportedVersion`. Only layouts confirmed by a real file are implemented; an item kind in a version older than its confirmed layout is refused by name with `UnverifiedLayout` instead of sized by a guess.

| Version | Seen in real files | Notes |
|---|---|---|
| 907 | base game, all 11 DLC maps, most of the map mod set | all 32 item kinds sized |
| 901 | 2 sectors (map mod set) | 4 map overlays, 7 prefabs, 65 roads, 58 road sides, 1 trigger; confirms those layouts |
| 880, 888, 889, 895, 898, 903 | 21 sectors (map mod set) | no items at all: header, empty node list and (from 891) empty child list; confirms the trailer rule |
| others in 880..907 | none | read with the same layouts where the rules below allow; unconfirmed |

Version-dependent rules:

- Below 891 there is no visibility-children list after the nodes. Confirmed: removing the rule breaks exactly the 11 sectors below 891.
- Road sides below 906 have no board overrides: after the optional template text (with 4 bytes of padding) the sign overrides follow directly. Confirmed on the version 901 sectors only; the same layout is applied for 880 to 905 (ASSUMPTION for 880 to 900 and 902 to 905).
- Minimum versions with a confirmed layout (older sectors holding that kind give `UnverifiedLayout`): road, trajectory and model 895; visibility area 891; company 900; no-weather area 901; terrain 903; curve 907.

Measured (every walk ends exactly at the end of its file):

| Set | Sector files | Parsed | Failed |
|---|---|---|---|
| Base game `.base` | 282 | 282 | 0 |
| 11 DLC maps `.base` | 866 | 866 | 0 |
| Map mod set `.base` | 1,423 | 1,423 | 0 |
| Base + DLC, `.base` and `.aux` | 2,296 | 2,296 | 0 |

The base map alone holds 175,387 items and 249,733 nodes in 55.6 MB (`.base`); every node orientation is a unit quaternion. Parsing the base map takes about 0.15 s. No item type outside the 32 kinds below was met.

### 9.2 Item header and kinds

Every item starts with a 0x34-byte header; the body starts at `item + 0x34` and its first field is the item flags (`u32`, at body offset 0).

| Offset | Type | Field |
|---|---|---|
| 0x00 | u32 | item type code (table below) |
| 0x04 | u64 | item uid |
| 0x0c | f32 x3 | item position x, y, z in meters |
| 0x18 .. 0x33 | | not read |

Item kinds. "Body" offsets are relative to the body start (flags). `list(n, k)` means an `i32` count followed by `k`-byte elements. "Read" lists what CabPilot extracts; "walked only" means the item is sized and skipped.

| Code | Kind | Read | Size rule (body) |
|---|---|---|---|
| 1 | Terrain | walked only | vegetation list at 0xF3 (0x14-byte elements), then two quad blocks, +0x20 (min version 903) |
| 2 | Building | walked only | list(4) at 0x31 |
| 3 | Road | look token u64 at 9; start and end node uids at 0xC5 and 0xCD; hidden = flags byte 3 bit 1 (0x02); secret = flags byte 2 bit 0 (flag bit 16) | fixed: ends at 0xD9 (item 0x10D bytes) (min version 895) |
| 4 | Prefab | prefab token u64 at 5; node uids; origin byte; hidden = flags byte 2 bit 1; secret = flags byte 0 bit 5 (0x20); semaphores in use = flags byte 2 bit 3 (flag bit 19); semaphore profile token u64 in the last 8 bytes (0 = the descriptor's own) | see below |
| 5 | Model | model token u64 at 5; node uid and scale (3 x f32, own x, y up, z axes) | list(8) at 0x1D, then node uid, scale, ends 0x24 after the node uid (min version 895) |
| 6 | Company | city token u64 at 5; company token u64 at 0x15; node list at 0x25: count, uids (u64), then one u32 marker per node (0xF1, 0xF2, 0xF3, 0xF5 are the ones the game's data has) | list of 0x0C-byte elements at 0x25 (min version 900) |
| 7 | Service | type byte at 0; node uid u64 at 5 | list(8) at 0x15 |
| 8 | CutPlane | walked only | list(8) at 5 |
| 9 | Mover | walked only | tags list(8), 0x28 bytes, list(4), list(8) |
| 11 | NoWeather | walked only | fixed 0x29 (min version 901) |
| 12 | City | city token u64 at 5 | fixed 0x1D (token, then width f32, height f32 and node uid, which are not read) |
| 13 | Hinge | walked only | fixed 0x25 |
| 18 | MapOverlay | type = flags low nibble; icon token u64 at 5; node uid u64 at 0x0D | fixed 0x15 |
| 19 | Ferry | port token u64 at 5; train flag = flags bit 0; node uid at 0x15 | fixed 0x29 |
| 22 | Garage | walked only | list(8) at 0x21 |
| 23 | CameraPoint | walked only | tags list(8), +8 |
| 34 | Trigger | action tokens | tags list(8), node list(8), action list (see below); +4 if exactly one node |
| 35 | FuelPump | walked only | list(8) at 0x15 |
| 36 | RoadSide | walked only | board list (0x18 each), template text, overrides; layout differs below 906 |
| 37 | BusStop | walked only (layout not read) | fixed 0x1D |
| 38 | TrafficRule | walked only | tags list(8), node list(8), +0x0C |
| 39 | BezierPatch | walked only | vegetation list at 0xF6, one quad block |
| 40 | Compound | inner items and nodes | see below |
| 41 | Trajectory | walked only | nodes list(8), +8, list(0x1C), list(0x10), list(8) (min version 895) |
| 42 | MapArea | node uids of the outline (ring closes implicitly); color u32; flags; hidden = flags bit 3 (0x08) | list(8) at 5, then color u32 |
| 43 | FarModel | walked only | +8, list(0x14), list(8), list(8) |
| 44 | Curve | walked only | mask-driven blocks (min version 907) |
| 45 | CameraPath | walked only | four list(8), list(0x28) |
| 46 | Cutscene | flags u32 (viewpoint when low byte is 0) | tags list(8), +8, action list |
| 47 | Hookup | walked only | string at 5 (u64 length and bytes), +8 |
| 48 | VisibilityArea | walked only | list(8) at 0x15 (min version 891) |
| 49 | Gate | walked only | +8, node list(8), two strings each followed by 4 bytes |

Notes:

- Prefab body: token at 5; at 0x15 a list of u64 (parts, meaning unverified); then a node list (`i32 N`, `N` uids); then a list of u64 (connections, meaning unverified); 8 bytes; the origin byte; 1 byte; `N * 0x0C` bytes; 8 bytes.
- Trigger action list: per action a u64 token and an `i32` override count (negative means no further data); then override values (4 bytes each), a parameter list (each a string: `i32` length, 4 bytes of padding, bytes), a target list (8 bytes each) and 8 bytes.
- Compound: contains whole items and nodes. At body 0x0D an `i32` child count, the child items (full items with their own headers), then a node list (0x38 each). A compound inside a compound is refused (`Corrupt`), which bounds recursion. Inner items and nodes are added to the sector's lists.
- Strings in Hookup and Gate carry a 64-bit length in front.
- The 32 kinds above are all those seen; 23 of them occur in `.base` files and the 9 kinds of codes 9, 11, 13, 23, 40, 43, 45, 47 and 49 (mover, no-weather area, hinge, camera point, compound, far model, camera path, hookup, gate) were met in `.aux` files (ASSUMPTION: they do not occur in `.base` files; not checked). Most model items are in `.aux`: the `.base` files of base + DLC hold 3,081 model items (230 buildings); with `.aux` files, 1,243,747 model items, of which 177,382 are buildings.
- The walk proves sizes, not meanings. Only node and road positions and orientations were verified against recorded truck drives (section 11.6); other fields hold what is described here on the evidence of their use (ASSUMPTION).

### 9.3 Service, overlay and trigger meaning

- Service item type byte (base game, 4,592 items): 0 = gas station (3,385; 3,380 of them have a gas spawn point within 60 m), 1 = service station (331), 2 = truck dealer (145), 5 = recruitment agency (137), 7 = tollgate (18), 4 = 576 items on hotels, service stations, warehouses and gas stations (meaning unresolved; it is not the motorway rest area). Types 0, 1, 2, 5 agree with the spawn points of the prefab they sit on. Service items are not used for drawing.
- Map overlay type (flags low nibble): 0 = road shield or icon (token names the picture: road number shields such as `d_a3`, `fr_e15`, and `toll_ico` 368, `border_ico` 164, `weigh_ico` 32), 1 = parking, 4 = landmark. 3,266 overlay items in base + DLC.
- Ferry item: base + DLC has 90 ferry ports and 2 train terminals.
- Trigger action tokens seen in real data: `hud_parking`, `sv_unlock`, `cam7_on_off`. `hud_parking` marks a place to park and sleep.
- Viewpoints are Cutscene items whose low flag byte is 0 (137 in base + DLC); other cutscenes are scripted scenes.
- Company items: 1,899 in base + DLC (289 distinct companies).
- Map area color: 0 road, 1 light, 2 dark, 3 green, 4 to 8 navigation colors the map never shows. Flags: bit 0 drawn over roads, `0x1000_0010` secret.

## 10. Nodes, roads and road looks

### 10.1 Nodes

A node is 0x38 bytes:

| Offset | Type | Field |
|---|---|---|
| 0x00 | u64 | node uid |
| 0x08 | i32 x3 | x, y, z in 1/256 m (x east, y up, z south) |
| 0x14 | f32 x4 | rotation quaternion w, x, y, z |
| 0x24 | 16 bytes | not read |
| 0x34 | u32 | flags; bits 8 to 15 are the id of the country the node lies in (`country_id` of the country definitions) |

Items refer to nodes by uid. Node positions are `i32 / 256` in meters. A node's facing is its quaternion applied to the game's forward axis (-Z): a node with no rotation faces north. As `[east, south]` the direction is `east = -2 (xz + wy)`, `south = -(1 - 2 (x^2 + y^2))`, normalized (zero if the quaternion points straight up or down). The same heading convention is used by the telemetry fixture (see [telemetry.md](telemetry.md)).

Heights: node `y` is the game's terrain height; values outside -500 to 5000 m are treated as placeholders and not used as elevation.

### 10.2 Roads

A road item joins two nodes. Its centre line is a cubic Hermite curve between the two nodes with end tangents equal to the nodes' facing directions scaled by the distance between the nodes; the world reader draws it as 12 straight segments. Roads are `hidden` (not shown on the game's map) or `secret` (flag bit 16). Roads whose node is missing from the loaded sectors are skipped.

Road item counts, base + DLC: 257,936 (139,931 hidden); with the map mod set: 368,744 (202,164 hidden).

### 10.3 Road looks

A road item names its look by token; looks come from `def/world/road_look*.sii` (example below). "Left" and "right" are relative to the road's direction (start node to end node).

```text
road_look : road.look1
{
    name: "Road 2 lanes double"
    road_size_left: 12.5
    road_size_right: 12.5
    road_offset: 2.0
    lanes_left[]: traffic_lane.road.motorway
    lanes_right[]: traffic_lane.road.motorway
}
```

`road_offset` is the gap in the middle (central reservation), `road_size_*` the width of a side in meters. Lane type names (`local`, `expressway`, `motorway`, ...) carry speed class, rank and traffic rules but **no width**. Each lane type's `speed_class` comes from `traffic_lane*.sii`; each country's `speed_limits*.sii` gives per vehicle class (`car`, `truck`, `bus`) and per lane speed class a `limit`, `urban_limit` and `max_limit` in km/h (0 means none; the first value of a class wins, so a mod's file after the game's does not override it). A road's limit follows from its look's lanes and the country of its node.

Measured, base + DLC (with the installed map mods in parentheses):

- 374 look definitions in 11 files (1,349 in 34 files; 1,348 distinct tokens, 1 redefined with different content, first kept). Every road finds its look.
- Lane counts are present in every look: 1+1 lanes 147,976 roads (57 %), 0+1 38,478, 0+2 23,019, 2+2 18,737, 0+0 15,534 (no traffic lane), 0+3 9,246, 3+3 2,119, plus 10 rarer layouts (17 in all). `0+n` is a one-way road.
- Widths are not available for most roads: only 32 of 374 looks state a side size; 14,036 roads (5.4 %) have a look that states a width (14,271, 3.9 %, with the mods). Of 30 looks with a left size and lanes, 18 differ from 4.5 m times their lanes (motorway-type looks are 8, 12.5 or 17 m for 2 or 3 lanes, because sizes include shoulders). The other 342 looks give no `road_size_*`; they name a road template (`template_right: "/road_template/..../x.pmd"`). That `.pmd` is a materials-and-parts descriptor of a few KB; the vertex geometry is in a separate `.pmg`. These template models are not read for roads, so road width and true lane positions are not known.
- Lane position of the truck relative to the road item's centre line, on recorded drives: on a 1+1 look the truck holds the right-hand lane, +1.84 to +1.92 m right of the centre line in the item's direction and -2.35 m against it. On other looks the offset is not a function of the lane count (four 2+2 looks gave 2.4, 3.8, 5.6 (a 3+3 look) and 6.6 m). On one-way looks every position travels with the item's direction but the lane can be on either side of the centre line (+1.94 m on a motorway, -1.78 m on a one-lane exit); `lanes_right` does not say which side. No per-item flag explaining the side was found (unresolved).
- A hypothesis on the road template geometry header, from five templates and not used: a `.pmg` has the same header as building models (section 14); the box centre was left of the item for an exit lane and right for a two-lane one-way, but a symmetric box (-4.76 to 4.75 m) sat 1.65 m from the truck's lane, so the box alone does not give the lane. It includes shoulders and edges.

## 11. Prefabs

A prefab is a junction, ramp, roundabout, depot, service area and so on, placed on map nodes. Three pieces are needed: the prefab **item** in a sector (token and world nodes), the **definition** (token to descriptor path, section 7) and the **descriptor** `.ppd` (the prefab's own geometry).

### 11.1 Descriptor (.ppd)

Versions: 21 and later are read; below 21 gives `UnsupportedVersion`. Versions seen in real files: 25 (base + DLC: all 4,265; map mod set: 9,711 of 9,716) and 24 (5 in the map mod set). The layouts for 21 to 23 come from the format reference and no real file confirms them (ASSUMPTION). From version 22 the table pointers move by 4 bytes ("shift"), and from version 24 a spawn point is 4 bytes longer.

Header:

| Offset | Type | Field |
|---|---|---|
| 0x00 | i32 | version |
| 0x04 | i32 | node count |
| 0x08 | i32 | navigation curve count |
| 0x10 | i32 | semaphore count |
| 0x14 | i32 | spawn point count |
| 0x20 | i32 | map point count |
| 0x24 | i32 | trigger point count |
| 0x2c (+4) | u32 | node table offset |
| 0x30 (+4) | u32 | navigation curve table offset |
| 0x3c | u32 | semaphore table offset (version 25; not read for others) |
| 0x3c (+4) | u32 | spawn point table offset |
| 0x4c (+4) | u32 | map point table offset |
| 0x50 (+4) | u32 | trigger point table offset |

"(+4)" means the offset is 4 higher for versions above 21 (0x30, 0x34, 0x40, 0x50, 0x54). Every table must fit the file (counts times entry size, plus offset); otherwise node and map point tables give `Corrupt`, while the spawn, trigger and navigation curve tables read as empty (not worth refusing a descriptor for). Spawn, trigger and curve tables over 10,000 entries read as empty.

Node (0x68 bytes): `f32 x` at 0x10, `f32 z` at 0x18 (prefab-local meters); direction x at 0x1c, z at 0x24; 16 lane slots (i32) at 0x28 (-1 = unused). Slots 0 to 7 name the navigation curves that start at the node (traffic entering the prefab), slots 8 to 15 those that end at it (traffic leaving). A slot naming a missing curve is dropped. The node's lane count is the number of used slots.

Map point (0x30 bytes): road look byte at 1 (low nibble = lane type code; 13 means an area such as grass or a building footprint, not a road); color flags byte at 2; nav flags byte at 5 (bit 1 = hidden control point); `f32 x` at 0x08, `f32 z` at 0x10; neighbour indices (`i32`, up to 6) at 0x14; neighbour count at 0x2c (more than 6 is `Corrupt`). A neighbour index must be below the point count.

Navigation curve (0x84 bytes, one lane of traffic inside the prefab): `u32` flags at 0x08; start x at 0x10, z at 0x18; end x at 0x1c, z at 0x24; start rotation quaternion (w, x, y, z) at 0x28; end rotation at 0x38; length at 0x48; up to 4 next-curve indices (`i32`, -1 = none) at 0x4c; count at 0x6c; the id of the semaphore its traffic obeys (`i32`, -1 = none) at 0x74. Curves are directed. If any curve is unreadable or non-finite, none are used (one bad curve would shift every index). Counts are checked; `next` indices outside the table are dropped. Navigation curves are used for lane and traffic direction; the straight links between map points are what is drawn.

Of the flags, bits 5 and 6 (`0x60`) say which vehicles the lane is for: `0x60` all, `0x20` small ones only, `0x40` large ones only, 0 the player only. The names are those of SCS's own [Blender Tools](https://github.com/SCSSoftware/BlenderTools) (`PNCF` in `consts.py`), and the field's place is that of [ConverterPIX](https://github.com/mwl4/ConverterPIX), which copies it unchanged. Measured, base + DLC: about 4 % of the ways through placed junctions have lanes for small vehicles only, and another 6 % have such a lane beside one for trucks.

Spawn point (0x20 bytes, 0x24 from version 24): `f32 x` at 0x00, `f32 z` at 0x08, `u32` type at 0x1c. Trigger point (0x30 bytes): action token `u64` at 0x04, `f32 x` at 0x1c, `f32 z` at 0x24.

Semaphore (0x54 bytes, a traffic light or a barrier): `f32 x` at 0x00, `f32 z` at 0x08; type `u32` at 0x1c; id `i32` at 0x20 (-1 = none); profile token `u64` at 0x38. Several can share an id, and the id is not the place in the table. Section 11.7 says which are traffic lights.

Measured, base + DLC: 4,265 definitions in 37 files (4,265 distinct tokens, 0 defined twice with different descriptors); all 4,265 descriptors found and parsed; 3,870 have road links, 388 only control links, 7 only area outlines. With the installed map mod set mounted: 9,716 definitions in 82 files, all with a descriptor; 9,000 with road links, 624 only control links, 16 only area outlines, 76 draw nothing.

### 11.2 Spawn point types and trigger actions

| Type | Meaning | Basis |
|---|---|---|
| 3 | gas station | folder agreement in the data (every descriptor of the gas folders has one); also in SCS's Blender-tools numbering |
| 4 | service (repair) | folder agreement; 331 merged service icons |
| 6 | weigh station | reference numbering (SCS Blender tools); not independently checked against folders |
| 7 | truck dealer | folder agreement |
| 13 | company | reference numbering; appears in company and depot prefabs |
| 15 | buy garage | reference numbering |
| 16 | recruitment agency | folder agreement |
| 18 | bus station | folder agreement |
| 14 | garage (seen with type 3 in the player-garage prefabs) | observed, not used for drawing |
| 1, 2, 9, 19, 20, 25 | unknown | appear in company and depot prefabs |
| 10 | unknown | appears in border, hotel, port and warehouse prefabs |
| 5, 8 | truck stop and hotel (reference numbering) | the game has no map icon for them (no material under `material/ui/map`); unverified beyond that |

The game does not document these numbers. Only types 3, 4, 6, 7, 15, 16 and 18 become facilities; all other types are read and ignored.

Trigger actions seen: `hud_parking` (902 points in base + DLC), `sv_unlock`, `cam7_on_off`. Rest areas ("sleep" icon on the in-game map) are `hud_parking` trigger points, plus parking map overlay items and trigger items carrying the `hud_parking` action. Whether the game shows an icon for every `hud_parking` point is unverified (about 5,800 remain after merging; company yards have their own parking points; ASSUMPTION: a parking point at a depot also has a bed).

### 11.3 Placement

A prefab item lists the world nodes it hangs on; the descriptor lists the same connection points in its own coordinates. The pairing rule that fits the data:

- Item node `i` is descriptor node `(origin + i) mod n`, where `origin` is the byte stored in the prefab item (0 to 5) and `n` the descriptor's node count.
- The prefab is turned so that the pinned node's descriptor direction equals the world node's forward direction (no half turn), and moved so the pinned node sits on its world node. The code pins item node 0 to descriptor node `origin mod n`. A prefab point `p` goes to the world by rotating `p - pinned_position` by the angle and adding the world node position.

The rule is rejected if the item lists a different number of nodes than the descriptor has.

Measurement over base + DLC: largest distance of any node of a placed prefab from where the map puts it, for the four possible rules:

| Pairing | Half turn | Within 0.5 m | Median | 90th percentile | Worst |
|---|---|---|---|---|---|
| node `i` = node `i` | no | 63.6 % | 0.002 m | 25.5 m | 1000 m |
| node `i` = node `i` | yes | 0.6 % | 56.9 m | 118 m | 2277 m |
| node `i` = node `(origin + i) mod n` | no | 100.0 % (rounded) | 0.002 m | 0.006 m | 3.05 m |
| node `i` = node `(origin + i) mod n` | yes | 0.0 % | 60.0 m | 118 m | 2277 m |

74,580 prefab items in base + DLC: every one has a definition and a descriptor; 27 list fewer than 2 nodes; 74,553 are testable. With the installed map mod set: 107,046 items, 1 without a definition, 96 under 2 nodes, 106,949 tested; same winner (median 0.002 m, 90th percentile 0.005 m, worst 3.05 m). The worst prefab (3.05 m) was not investigated. The simple "node `i` = node `i`" rule is right only when `origin` is 0, which is why it scores 63.6 %.

### 11.4 Drawn shape: road links and control links

Prefab road lines are the straight links between map points. Links touching an area point (lane type 13) are not road. A link is listed from both ends and kept once.

Control links: a descriptor flags some map points hidden (control points). When the descriptor has a second, visible skeleton (more map points than `nodes + 1`, as in a crossroads with a hidden copy), links that touch a hidden point are control links and not road. When it has none (a plain T: three nodes plus the centre, four points, all flagged hidden), those hidden-flagged links are the road. Area outlines: chains of area points walked through unvisited neighbours; a ring needs 3 or more points; the color flags byte of the first point is kept. Color flag "light" is taken as paved (ASSUMPTION from the reference's color flags, not from the game).

The game's real lanes are the navigation curves; a curve in a prefab is drawn as the lines between its map points.

### 11.5 Descriptor path conventions

Some meaning lives in the descriptor's path, not in its fields:

- Roundabouts sit among the crossroads folders, so the file name is read: a name part (split on `_`, `.ppd` removed) equal to `round` or `rbt`, or starting with `roundabout`. `underground` or `surround` do not match. The name alone is not enough (forks carry `round` too, and some whole roundabouts lack it): the route graph also looks at the lanes (see [navigation.md](navigation.md)).
- Truck dealers: `.../truck_dealer/truck_dealer_<brand>.ppd` or `.../truck_dealer/<brand>/...`.
- Road works: a path containing `/roadwork/`. Level crossings: `rail<digit>_x_road` preceded by `_` or `/`.

### 11.6 Agreement with recorded drives

The prefab and road geometry were compared with the truck's real position on two recordings (distance to the nearest road curve or prefab link, moving positions only):

| Drive | Positions | Geometry | Median | Within 10 m | Notes |
|---|---|---|---|---|---|
| Iceland, about 1.0 km, rural | 883 | roads only | 2.12 m | 82.0 % | 159 positions over 10 m |
| | | + prefab road links | 2.08 m | 84.5 % | |
| | | + inside prefab area outline | | 99.8 % (881 of 883) | 135 of the remaining 137 are inside a depot yard or service area outline; 2 unexplained |
| Düsseldorf, about 6.3 km, city streets, motorway exits and joins, trams, two small roundabouts | 5,347 | roads only | 2.59 m | 87.7 % | |
| | | + prefab road links | 2.18 m | 99.8 % | farthest 11.9 m; 94.6 % of positions heading along the nearest line |

On one roundabout type (`round_narrow`, 2 instances, 4 nodes, 36 road links) 194 positions had a roundabout shape as their nearest line: median 1.02 m, 90 % within 2.05 m, worst 3.12 m. A median near 2 m is the truck's lane offset from the centre line, not a map error. Not checked: larger roundabouts and other roundabout types, ramps in DLC regions, map mods, left-hand traffic countries, ferries.

### 11.7 Traffic lights

Most junctions have places for traffic lights and few use them. A placed prefab has them when its item's flag bit 19 is set. Which of its semaphores are lights is said by their type: 2, 3, 4 and 7 are lights (plain, minor road, major road, blockable), 0 leaves it to the profile, and the others are barriers, models only and virtual ones, which the map does not use. The names are those of SCS's [Blender Tools](https://github.com/SCSSoftware/BlenderTools).

Profiles are in `def/world/semaphore_profile*.sii`: `tr_semaphore_profile : tr_sem_prof.<name>` with a list `type[n]` (or `type[]`) and perhaps `inherited`, a profile whose types count where this one gives none. The item's profile counts, or the descriptor's own when the item names none or one that is not defined. Entry `n` is for semaphore **id** `n`, and the last entry for every id past the end. Measured on the placed crossings of base + DLC: read by id, 6 lanes with a semaphore obey a mere model; read by place in the table, 1,794 do.

A light counts for a lane only when a navigation curve names its id; the traffic waits where that curve starts (median distance to the light: 4 m, against 5.5 m from its end). The signals of level crossings are left out. Base + DLC has 16,145 ways through a prefab with at least one light.

What a light shows, and for how long, is not in the telemetry SDK, so CabPilot knows only where lights are.

## 12. Facilities, overlays and icons

`scs-world::facilities` turns prefab spawn and trigger points, overlays, triggers and cutscenes into `Facility { kind, position, label }`. Hidden prefabs give none. Two of one kind within 25 m are merged (a station has several pumps; a rest area several trigger points).

| Kind (`name`) | Source | Icon material under `material/ui/map` |
|---|---|---|
| `gas` | spawn type 3 | `gas_ico` |
| `service` | spawn type 4 | `service_ico` |
| `weigh` | spawn type 6 | `weigh_station_ico` |
| `dealer` | spawn type 7 (label: brand from the prefab path; `mb` is Mercedes-Benz, `westernstar` is Western Star, `daf` and `man` upper case) | `dealer_ico` |
| `garage` | spawn type 15 | `garage_large_ico` |
| `recruitment` | spawn type 16 | `recruitment_ico` |
| `parking` | `hud_parking` trigger points in prefabs, trigger items with that action, overlay type 1 | `parking_ico` |
| `landmark` | overlay type 4; label from localization key `landmark_<token>`, else the photo album entry for the item uid | `photo_sight_not_captured` |
| `bus` | spawn type 18 | `bus_ico` |
| `viewpoint` | cutscene items with low flag byte 0; label from the photo album | `viewpoint` |

Real counts after merging, base + DLC: 1,934 gas, 5,784 parking, 331 service, 16 weigh, 145 dealers, 237 garages, 137 recruitment, 194 landmarks, 114 bus stations, 137 viewpoints. The map file holds no photo progress, so the captured (orange) landmark state cannot be shown; only the grey `photo_sight_not_captured` picture is available.

Icon files: `material/ui/map/<name>.mat` is a text material naming a texture (`source : "<file>.tobj"`; the name must end `.tobj`, contain only `[A-Za-z0-9_-./]` and no empty or `..` component, or the material is refused). All facility icons are signed-distance-field textures (material effect `ui.sdf.rfx`):

- The texture is 32 x 32 `B8G8R8X8` (DXGI 88) with a 256-byte row pitch.
- Each of the four bytes of a pixel is the distance to the edge of one shape (128 is the edge).
- Material rows `aux[1]` to `aux[4]` hold the four shape colors (RGBA, 0 to 1); `aux[0]` holds the picture size.
- How the fields are rendered is in [map-pipeline.md](map-pipeline.md). The distance-field colors and gamma step follow other projects' format notes; the result was compared by eye with the in-game icons, not against the game's shader (unverified).

Road shields and other road overlays are plain (non-distance-field) textures: `material/ui/map/road/road_<token>.mat` (833 distinct shields used on the map). Ferry ports and train terminals use the shield tokens `port_overlay` and `train_ico`.

Company logos: `material/ui/company/small/<company>.mat`, whose `source : "x.tobj"` names the picture; about 52 companies are variants of a group (for example `batisse_base`, `agrominta_a`) whose material points to the group's one picture, so the logo is found through the material, with `<company>.tobj` as the fallback. The source path must stay inside the logo folder. All 289 distinct companies of base + DLC resolve.

Not read: bus stop item layout (322 items), truck stop and hotel spawn points (types 5 and 8; the game has no map icon for them).

## 13. Cities, companies, countries, ferries

- **Cities.** A city item carries the token of the unit name after `city.`. `city_name` is the default display name (a block without a non-empty `city_name`, or with a name that is no token, is skipped); `country` (a country key such as `germany`, lower-cased; it names the country the city is in, as `country_data`'s unit does) is kept for the route graph. `city_name_localized` (`@@key@@`) is a key into the English localization (`locale/en_us`), read without its `@@` marks; the label is that text (Copenhagen for `København`, Cologne for `Köln`), else `city_name`. In the base game with the Scandinavia and the other maps, 393 of 400 city definitions have such a text and 79 of them differ from `city_name`. `population` is read if numeric. Mods add `def/city*.sii` beside the base files.
- **Companies.** Company items give the city token, the company token and node uids with a marker each. The company definitions under `def/company` are not parsed; only the token is used, and the logo comes from the logo material (section 12).
- **Countries.** `country_data : country.data.<key>` gives `country_id` (matches the node flag bits 8 to 15), `name` (in the country's own language) and `pos: (x, y, z)` (label position in world meters; x east, z south used). A block without name or position is skipped; the same country in two files is listed once (by name). Speed limits live in `def/country/<key>/`, where `<key>` is the part of the unit name after the last dot, lower-cased.
- **Ferries and trains.** A port definition gives a token and `ferry_name`. A connection `conn.<from>.<to>` has `connection_positions[n]` (`(x, y, z)` in 1/256 m, divided by 256 on reading) and `connection_directions[n]` (a vector, not normalized), `distance` (km) and `time` (game minutes); positions and directions must pair up by index or the connection is dropped. Each connection is one way; a line back is its own entry. Port positions come from the ferry items. Base + DLC: 69 lines drawn.
- **Traffic icons.** Level crossings and road works are recognised from prefab descriptor paths (section 11.5), traffic lights from semaphores (section 11.7); the game has no map icon for them.

## 14. Model definitions and buildings

`model_def : model.<name>` with `model_desc: "/<path>.pmd"` maps a token to a description file. A model counts as a building if its path starts with `model/` or `model2/` (the same tree in newer packs) followed by `building/`, or by `panorama/` and a path containing `building`. Its geometry file is the same path with `.pmg`.

The `.pmg` header (version byte 21, then the ASCII bytes `gmP`, so the word is `0x506d6715`):

| Offset | Type | Field |
|---|---|---|
| 0x00 | u8 | version (21; other values are `Corrupt`) |
| 0x01 | 3 bytes | `gmP` |
| 0x04 | 5 x u32 | piece, part, bone, weight, locator counts (not read) |
| 0x18 | u64 | skeleton hash (not read) |
| 0x20 | f32 x3 | box centre (not read) |
| 0x2c | f32 | box diagonal (not read) |
| 0x30 | f32 x3 | box start corner x, y, z (model's own axes, meters) |
| 0x3c | f32 x3 | box end corner x, y, z |

The box gives a rectangle on the ground (x and z) and a height (`end y - start y`). Non-finite values are `Corrupt`. The rest of the model format (vertices, materials) is not read.

Model items (kind 5) hold the model token, a node uid and a scale along the model's own axes (x, y up, z). The footprint is the box corners scaled by `(sx, sz)`, turned to the node's facing (angle `atan2(east, -south)` of the node's forward vector, so a node with no turn faces north), moved to the node position; height is the box height times `sy`. A model whose node has no usable facing, or a non-finite or non-positive result, has no footprint.

Measured (base + DLC): 1,855 building definitions, none without a readable `.pmg`; 177,382 buildings among the model items. Four footprint variants were tried against the visible roads: the formula above overlaps a road for 303 of 177,642 footprints (0.17 %), the reference's formula (box moved by its centre twice, turned half a turn the other way) for 682, other variants for 455 to 602. The height factor and extrusion opacity used for drawing are a look, not measured.

## 15. Photo albums and localization

- `locale/en_us/*.sui` and `*.sii`: `key[]: "name"` and `val[]: "text"` lines; keys and values pair by position (a file whose counts differ yields only the pairs both sides have). `\n` in a value becomes a space. The first value of a key wins. Only the English locale is read.
- `def/photo_album/viewpoints.sui` and `landmarks.sui`: `photo_album_item : album.<group>.<name>` blocks with `name: "@@key@@"` and `objects_uid[]: 0x...` (hex or decimal uids of items). The map uses it to name viewpoints (by cutscene item uid) and landmarks (by overlay item uid, when `landmark_<token>` has no text).
- A missing name leaves the icon without a label, never without the icon.
- Real data: a full Europe build gave 96 distinct labels in zoom-14 tiles.

## 16. The picture under the game map

The game draws a picture of the world under its map. It is read from `material/ui/map/`:

- `map0.tobj` to `map3.tobj`: four textures of the same size, laid out two by two, first column first: tiles 0 and 1 are above each other, with tiles 2 and 3 beside them. Otherwise, the single `map.tobj`.
- Each `.tobj` is a game archive texture or a file naming a DDS in the mounted archives. DDS formats: BC1, BC3 and BC7. Game archive and BC7 textures are limited to 64 MiB decoded per texture.
- Placement uses `ui_map_center: (a, b)` and `ui_map_size: (a, b)` from `def/map_data.sii` or `def/map_data/ui_map.sui`. The size is handled as kilometers in editor coordinates when `ui_map_camera_min` and `ui_map_camera_max` agree with the implied image edges. Otherwise it is converted from world kilometers using `map_factor: (a, b)` (degrees per meter) in `def/climate.sii`.

How the picture is used (land and coast, placement fitting) is in [map-pipeline.md](map-pipeline.md).

## 17. Units and coordinate conventions

| Quantity | Convention |
|---|---|
| World plane | meters; x east, z south (north is -z), y up (height) |
| Node position | `i32 / 256` meters; item position `f32` meters |
| Heading | node forward is the quaternion applied to -Z; identity rotation faces north |
| Sector | 4000 m square; index `floor(coordinate / 4000)`; name `sec` + sign and 4 digits for x, then z |
| Prefab-local coordinates | f32 meters, `[x, z]`, in the prefab's own frame; placement rotates about the vertical axis and translates |
| Model box | meters in the model's own axes (x, y up, z), scaled by the item's scale |
| Ferry connection positions | 1/256 m in the file; meters after reading |
| Speed limits | km/h; 0 means none |
| Country label and ui map center | world meters, x east and z south (center and size units: see section 16) |
| Quaternion order | `[w, x, y, z]` |

A road's left and right are relative to its direction (start node to end node). The meaning of left and right in countries with left-hand traffic (the Scotland DLC is in the base archives) was not checked.

## 18. Limits for untrusted input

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
- ZIP entry names with `..`, `.`, empty or `:` components are not exposed; `\` becomes `/`. Encrypted ZIP entries are refused.
- Names taken from a log, `versions.sii` or a profile that become path parts are validated first (no separators, `..`, drive or stream markers, control characters); Workshop ids must be digits; module names `[A-Za-z0-9_]+`; material texture sources stay inside their folder.
- Unsupported things return a named error: other hash methods, other HashFS versions, GDeflate on non-textures, other ZIP methods, encrypted ZIP entries, sector versions outside 880 to 907, kinds without a confirmed layout, descriptor versions below 21.
- Tests truncate valid archives, sectors and descriptors at every length and corrupt every byte (including all-ones counts) in both HashFS versions and ZIP; nothing panics or hangs. Memory use under attack was not measured, and no coverage-guided fuzzing has been run; the limits are what bounds allocation. See [testing.md](testing.md) and [security.md](security.md).

## 19. Known gaps

- Sector layouts for road, terrain, company, trajectory, curve, model and visibility-area items older than their minimum confirmed versions; road sides in 880 to 900 and 902 to 905. Sectors of other mods in versions 880 to 906 that hold those kinds are refused with `UnverifiedLayout`.
- Prefab descriptor versions 21 to 23 (no real file), and salted HashFS archives (no real file).
- Spawn point types 1, 2, 5, 8, 9, 10, 14 (as a drawn kind), 19, 20, 25; service item type 4; the unread bytes of the item header (0x18 to 0x33), node (0x24 to 0x33) and sector header (0x04 to 0x0f); the meaning of the prefab item's part and connection lists.
- Road widths and lane positions (road template `.pmd`/`.pmg` models are not read); which side a one-way look's lane is on.
- Bus stop item layout; `.data`, `.desc`, `.snd` sector files; textures with several mip levels or block-compressed formats; unpacked mod folders that carry map data.
- ATS (`map/usa`), other game versions, left-hand traffic semantics.
- Which of several overlapping subdirectory views the game mounts first; the game's own mount order for base archives versus file-name order.
- Larger roundabouts, ramps in other regions and a drive on a map mod have not been compared with a truck.
- The unread fields of the `ScsC` header (0x04 to 0x23 and 0x34 to 0x37) and any change of the container or key in a future game version.
