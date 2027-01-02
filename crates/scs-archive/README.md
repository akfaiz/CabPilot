# scs-archive

Read-only access to the game's archives: HashFS versions 1 and 2, and the ZIP archives many mods use, and mods shipped as unpacked folders. Archives are untrusted: every size, count and offset is checked against the file's real length and against `Limits`, and nothing is written to disk.

| Module | What |
|---|---|
| `hashfs`, `cityhash` | The HashFS container and the hash of its paths |
| `zipfs` | ZIP archives |
| `folder` | Unpacked mod folders |
| `shared` | One open file for several readers: `Archive::fork` gives another thread a reader of its own without opening the archive again |
| `texture` | Textures of HashFS version 2 archives |

`open` picks the reader from the file's first bytes. A caller that writes files must not use entry names as paths without its own checks. What was measured on, shared conventions and the limits are in [Game file formats](../../docs/game-formats.md).

```sh
cargo test -p scs-archive          # builds its archives in memory; needs no game file
```

## Archives

The container is chosen from the first four bytes, never from the file extension: `SCS#` is HashFS, `PK\x03\x04` or `PK\x05\x06` is ZIP, anything else is `NotHashFs`. A folder is [served as it is](#folders). All three implement one `Archive` interface (`exists`, `is_directory`, `read`, `list`, `walk_files`, `hidden_names`, plus texture reads). Paths use `/`, no leading or trailing slash; the root is the empty path. Lookups are exact (case-sensitive) in this reader.

### HashFS (`SCS#`), versions 1 and 2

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
| 0x01 | texture image info | two u32 words (see [Textures](#textures)) |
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

### Entry lookup: CityHash64

A path is hashed with CityHash64, version 1.0.3 of Google's algorithm (not interchangeable with 1.0.2 or 1.1). The hashed string is `<salt in decimal, only if the salt is nonzero><path>` with no leading or trailing slash. The root directory is the empty string. The hash selects the entry directly; the archive stores no names for files, only for directory listings.

- Evidence: every one of the 900,000+ listed paths of the base game and of the installed mod archives hashes to an existing entry. 13 hashes taken from real archives (path lengths 0 to 69) and 29 reference vectors from a C implementation (lengths 0 to 257, reaching the multi-block loop) are pinned in tests.
- All 118 game archives are version 2 with salt 0. A nonzero salt was never seen in a real archive, those of the game or 25 HashFS archives of mods and the Workshop: the salt rule is implemented from a format reference and tested only synthetically (ASSUMPTION: unverified against real data).
- The hash function was written after reading a public MIT-licensed Rust port of CityHash; the Google notice is kept in the source. Details: [licenses/README.md](../../docs/licenses/README.md).

### Directory listings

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

### Folders

`FolderFs` lists a folder once, when it is opened, within `max_entries` and 32 levels of depth, and `scan_folder` gives the same listing with sizes and times without reading a file. A symbolic link or junction anywhere inside refuses the whole folder, so nothing outside it is reached through one, and so does anything that is neither a file nor a folder. Names are served in lower case and looked up without regard to case (ASSUMPTION: as the game does); two names that differ only in case refuse the folder. Names that are not UTF-8 are left out and counted.

### ZIP

Stored and deflate entries only. Other methods give `Unsupported`; encrypted entries give `Encrypted`: there is no decryption and no password. Some mods only mark their entries as encrypted, over plain data and with false checksums. An entry with that mark is read if its bytes prove to be plain: stored bytes of exactly the declared size, or a deflate stream that gives exactly that size and ends where the entry ends. Its checksum is not compared, so damage that keeps the size goes unnoticed in such an entry. An entry without the mark must match its checksum. The ZIP central directory is read through a library; entry names are then normalized:

- `\` becomes `/`; leading and trailing `/` are removed.
- An entry whose name is empty, has an empty, `.` or `..` component, or a component containing `:` is never exposed: it cannot be listed, found or read. These are counted as skipped (`hidden_names`).
- Directories are implied by file paths.
- The size in the central directory is a claim: inflating stops one byte past it, and a different result is `Corrupt`.

### Bomb handling

zlib inflation (tables and entries) is capped at `expected + 1` bytes, so a stream larger than declared is refused after one extra byte. Entry offset plus stored size must lie inside the file (checked before any seek). Uncompressed entries require `stored == size`.

## Textures

Textures live only in HashFS v2 archives. A texture path (`.tobj`) has no plain data. Its metadata words give (checked on the 264 company logos of `base.scs`, all alike):

| Word type | Content |
|---|---|
| 0x01 image | word A: `(width - 1)` in bits 0..16, `(height - 1)` in bits 16..32. Word B: `mip count - 1` in bits 0..4, DXGI format number in bits 4..12 |
| 0x02 sampler | not read |
| 0x82 and above (observed 0x84) | pixel data descriptor, same 16-byte layout as plain entries, compression 3 |

Compression 3 is DirectStorage GDeflate. Stream header: `u8 4`, `u8 0xfb` (bitwise not of 4), `u16` tile count, `u32` flags (tile size index in bits 0..2, size of the last tile in bits 2..20; 0 means a full tile), then the tiles. Tiles hold up to 64 KiB of pixels each. The decoder is the C code of a public libdeflate fork, through the `gdeflate-sys` crate; it is the only `unsafe` in the reader. Input length, output size and tile count are checked first, and the output buffer is exactly the declared size.

- One-tile form (`read_texture`): after the flags word comes one `u32` (the compressed size of the single tile), then the tile. Limit: 64 KiB of pixels, stored size at most 64 KiB + 64. All 264 company logos are one tile.
- Multi-tile form (`read_large_texture`, caller gives a pixel limit): flags must have tile size index 1 (64 KiB). After the header comes one `u32` per tile: entry 0 is the stored size of the last tile, entry `i >= 1` is the offset of tile `i` in the data that follows (tile 0 is at offset 0). The last tile must end exactly where the data ends. The stored size is bounded by `limit + limit/8 + 64 KiB`.
- Pixel formats read (DXGI numbers): 28 and 29 (RGBA, linear and sRGB), 87 and 91 (BGRA), 88 and 93 (`B8G8R8X8`, the fourth byte is not alpha). Everything is returned as RGBA with R and B swapped for BGRA/BGRX. Only single-level (one mip) 8-bit images are read; block-compressed formats (BC1, BC3, BC7) and multi-mip textures give `Unsupported`, and the map builder draws the logo under such a one instead.
- Row pitch: every row starts at a multiple of 256 bytes and the last row is not padded. A 128-pixel-wide image has no padding; a 32-pixel-wide image has 128 bytes of padding after each 128-byte row. Reading this without the pitch produces streaks.
- Measured: the 264 company logos of `base.scs` are all 128 x 32, one level, format 91, 16 KB.
- `.tobj` files of mods are text-like files that contain the path of a `.dds`; that form is handled by the map builder (a path ending `.dds`, starting `/`; see [Pictures of mods](../../docs/map-pipeline.md#logos-shields-traffic-icons-logos)), not by `scs-archive`.
