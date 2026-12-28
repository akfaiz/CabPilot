# scs-vfs

The game's file system over several archives, and what the game mounted: a path found in more than one archive is served from the last mount that has it, which is how DLC and mods replace files. It also reads the game log and the player's profiles, all read-only.

| Module | What |
|---|---|
| crate root (`Vfs`), `subdir` | Ordered mounts, one folder of an archive served as its root, and forks of the mounts for other threads |
| `game` | `Game`: ETS2 or ATS, and what differs between them (names, program, Steam app id). An installation is ATS if it has `bin/win_x64/amtrucks.exe` |
| `installation` | The map inputs of an installation and a profile |
| `mods` | Which mods the game had active, from its log |
| `profile`, `profile_sii` | Finding profiles, and reading name, map module and mods from `profile.sii` |
| `save` | The [checkpoints](#checkpoints-in-a-saved-game) of the in-game map in the newest saved game |
| `active_map` | The [map identity](../../docs/map-pipeline.md#two-identities) of a planned build or of a running game |

What was measured on, shared conventions and the limits are in [Game file formats](../../docs/game-formats.md).

```sh
cargo test -p scs-vfs
```

## Virtual file system and mount order

`scs-vfs` mounts archives in an order; a path present in several mounts is served from the last mount that holds a file at it. Directory listings are merged over all mounts (sorted, de-duplicated; a mount whose listing is damaged contributes nothing). `is_directory` is true if any mount has the directory. Texture reads go to the last mount that has the path.

Mount order used:

1. Game archives: for a profile build, the known base archives and installed `dlc_*.scs` files, sorted by path. They must include `base.scs`, `base_map.scs` and `def.scs`, and must all lie directly in the game folder. The pack-set version is read from `version.sii` inside `version.scs`. For a by-hand diagnostic mount, every `.scs` file directly in the game folder in file-name order.
2. Mods, in the profile's order (the game's order), later mods over earlier ones.

The game's log of one ETS2 install shows another order than by name for its base archives (`base_vehicle` before `base_share`, `def` before `core`; the DLC archives by name, after `def`). 95 paths are in more than one of its base and DLC archives with different content, 64 of them under `asset/`; for every one of them both orders end with the same archive. The rule "last mount wins" is the game's convention but was not observed on a file that two mods both contain. For prefab definitions no token had two different descriptors; for other files override behavior was not measured.

Subdirectory mounts: the game can mount a mod archive with a "requested subdirectory": only that folder is visible and it serves as the archive's root. The profile build recognizes ZIP mod `base` and `dlc_*` directories (one part per installed matching DLC); nested ZIP parts are unsupported. `scs-vfs` mounts each view as an archive of its own, named `file#folder`; the archive's root files and the other folders are not visible. The folder name must be a plain name (`[A-Za-z0-9_.-]`, not `.` or `..`) and must exist. Mounting several views of one archive is refused when two of them serve the same file path (the game's precedence would matter).

An unpacked mod (a folder instead of an archive) is mounted only if it carries map data. See [Game log and active mods](#game-log-and-active-mods).

## Game log and active mods

The game writes `game.log.txt` in the user folder (default `<user profile>/Documents/<game name>/`; the path can be configured). It is plain text and describes the last session only. Lines have the form `H:MM:SS.mmm : <message>`. The log is untrusted text and is read with bounds: at most 32 MiB, decoded as lossy UTF-8, and a snapshot is refused if it does not end in a newline or if its length or modification time changed while it was read (the caller retries).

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
| `[CabPilot] session <hex>` | written by the CabPilot plugin after initialization (see [Init sequence](../telemetry-plugin/README.md#init-sequence)) |

Of several lists in one file, the last wins. Unknown lines are ignored; parsing cannot fail. The list order is the order the game mounts the mods (observed: the mods the log lists resolve to the archives its own mount lines name).

Resolving a mod to files:

- Local mod: `<user folder>/mod/<package>.scs`, then `.zip`; else a folder `<package>` (reported as an unpacked folder).
- Workshop mod: folder `<library>/steamapps/workshop/content/<app id>/<id>/`, app id 227300 for ETS2 and 270880 for ATS (the library is the one the game folder is in). Its `versions.sii` holds `package_version_info` blocks with `package_name`, repeated `compatible_versions[]` (patterns such as `1.62.*`, where `*` matches the rest) and `informational`. The first non-informational package that fits the game version is used; a package listing no versions fits every version. The package is then `<package>.scs`, `.zip`, or a folder.
- A package name must be one path component (no separators, `..`, `:`, NUL or control characters); a Workshop id must be all digits. Anything else is unresolved.
- An unpacked folder mod carries map data if its top level has a `map` folder, a folder starting with `prefab`, or a `def/world` folder (case-insensitive). Then it is mounted in its place in the order, and the map identity holds the path, size and modification time of every file in it. Without any of those it is neither mounted nor hashed, but it is named in the identity. A folder that cannot be inspected or is not a plain folder is refused, and so is a map folder that [cannot be read](../scs-archive/README.md#folders) or that has `base` or `dlc_*` parts. Observed: Workshop sound packs are mounted by the game as folders. ASSUMPTION: it mounts a map folder the same way; none has been tried.
- Mods mounted by subfolder appear once per folder; the log's `[zipfs]` lines are paired in order with the `mod pool` mount lines of the same archive file name. An announced folder with no mount, more mounts than folders, the same archive mounted whole and by folder, an unreadable `[zipfs]` line or an invalid folder name make the mount list ambiguous and the identity is refused.

How the mount list is turned into a map identity is described in [Two identities](../../docs/map-pipeline.md#two-identities). Limits of the log as a source: it reflects the last session, and the game's own overlay order for overlapping subdirectory views is unverified.

## Profiles and profile.sii

Profile folders live under `<user folder>/profiles` and `<user folder>/steam_profiles`, and under Steam Cloud at `<steam>/userdata/<account id>/<app id>/remote/{profiles,steam_profiles}` (for the Steam folder the game is in, any library listed in its `libraryfolders.vdf`, or the default install). Of one profile found in several places, the newest `profile.sii` is used.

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

## Checkpoints in a saved game

The game writes a save to `<profile folder>/save/<slot>/game.sii`. Of a profile found in several places, the newest `game.sii` of all its slots is used, autosaves and quick saves included. It is only read. It is a `ScsC` container as above, and what is inside is a `BSII` file: little-endian, `BSII`, the version (`u32`, only 3 is read), then blocks that begin with a `u32`:

- 0: the description of a kind of unit. A byte (0 ends the file), the number of the kind (`u32`), its name, then for each field its type (`u32`, 0 ends the list) and its name. Type 0x37 is followed by a count and that many pairs of a `u32` and the word it stands for. A string is a `u32` length and its bytes.
- Any other number: a unit of that kind. Its id, then the values of its fields in the order described. An id is a byte `n` and `n` numbers of 8 bytes; with `n` 0xFF, one number.

| Type | Value |
|---|---|
| 0x01 | string |
| 0x35 | 1 byte |
| 0x29, 0x2B | 2 bytes |
| 0x05, 0x25, 0x27, 0x2F, 0x37 | 4 bytes |
| 0x03, 0x07, 0x31, 0x33, 0x41 | 8 bytes |
| 0x09, 0x11 | 12 bytes (0x11: three `i32`) |
| 0x17 / 0x19 | 16 / 32 bytes |
| 0x39, 0x3B, 0x3D | id |
| any of these and 1 | a `u32` count and that many |

Two fields are read: `stored_gps_ahead_waypoints` (0x3A), the ids of the checkpoints still ahead in order, and `nav_node_position` (0x11) of the units they name, x, y and z in 1/256 m. An unknown type, another version or a file that ends early is an error. A save written as text (the game's `g_save_format 2`) is refused.

Checked against the newest saves of three ETS2 profiles: a checkpoint placed at a ferry port was read back as that port, on a point of the route graph to the centimeter. ATS saves were not read (ASSUMPTION: the same).
