# Map pipeline

How CabPilot turns the game's own files into one map package for a game profile, and how the tablet draws it. Everything here is checked against the code (`map-tiles`, `scs-world`, `crates/map-build`, `companion-service`, `scs-vfs`, the Android styles). Statements not grounded in code are marked ASSUMPTION; numbers that were measured once are marked with what they were measured on.

Related documents: the file format is [protocol/map-package.md](protocol/map-package.md); byte-level formats of the game files are in [game-formats.md](game-formats.md); the route graph written beside the package is in [navigation.md](navigation.md); live telemetry and the heading rule are in [telemetry.md](telemetry.md); the app sides are [desktop-app.md](desktop-app.md) and [apps/android/README.md](../apps/android/README.md); trust boundaries are in [security.md](security.md); checks and tests are in [development.md](development.md) and [testing.md](testing.md).

## Summary

| Item | Value |
|---|---|
| Output | `<name>.pmtiles` (PMTiles v3, gzip MVT, extent 4096) + `<name>.pmtiles.manifest.json` + `<name>.pmtiles.cabroute` (route graph) |
| Manifest `schemaVersion` / PMTiles metadata `schema_version` | 3 |
| Layer schema revision (`LAYER_SCHEMA_REVISION`) | 26 |
| Projection | `cabpilot-mercator-v1`, synthetic, 1 game meter = 1 Mercator meter, centered on longitude 0, latitude 0 |
| Zoom range | 6 to 14, whole map, no region split |
| One package per | game profile (its mods and map module) |
| Layers | `contours`, `coast`, `prefabs`, `buildings`, `routes`, `roads`, `pois`, `logos`, `places` |
| Drawn by | MapLibre Native 13.8.0 on Android, from styles bundled in the APK; no network |
| Builder | `map-build-core` library, run by the desktop program as a child process of itself |

The package is built on the player's PC from the player's own game installation and is not redistributable: it contains the game's artwork (company logos, facility icons, road shields). See [security.md](security.md).

## Build flow

```mermaid
flowchart TD
    A[Desktop: pick profile] --> B[Plan: profile.sii mods and module + installed archives and version]
    B --> C[Source identity: sourceMapId]
    C --> D[Mount archives read-only in game order]
    D --> E[Library: definitions, prefab descriptors, road looks, cities, countries, ferries, models, localization]
    E --> F[Sectors: .base and .aux of map/module]
    F --> G[Route graph .cabroute]
    F --> H[Geometry: road lines, prefab shapes and areas, map areas, buildings, routes, facilities, logos, shields, heights]
    H --> I[Land and coast: game's backdrop picture, else road-derived]
    I --> J[Fit synthetic Mercator extent]
    J --> K[Per zoom 6..14: simplify, clip, quantize, MVT, gzip]
    K --> L[PMTiles writer + manifest + SHA-256]
    L --> M[Verify as a client would]
    M --> N[Desktop: check identity, publish atomically, replace older package]
```

Stages in code order (`crates/map-build/src/build/`, `run` in `mod.rs`):

1. **Resolve inputs.** `map-build build <game folder> --out <package.pmtiles> --user-dir <ETS2 user folder> --profile <ID> --profile-file <profile.sii> --dir map/<module> --module <module>`. The `--user-dir`, `--profile` and `--profile-file` options are all required; a build without a profile does not exist. `--bounds`, `--min-zoom`, `--max-zoom` and `--coast auto|background|roads` are optional and used for diagnostics; the desktop passes none of them.
2. **Mount.** Archives are mounted read-only in the order the profile plan gives (base archives in the parser's deterministic order, then the profile's mods in the profile's order; a mod mounted by subfolder is mounted once per folder). Later mounts win, as in the game. The module the profile plays must equal `--module`, otherwise the build stops.
3. **Parse.** `Library::load` reads definitions (prefabs and descriptors, road looks, cities, countries, ferry ports and connections, building model sizes, localization). `Sectors::load` reads every `.base` and `.aux` sector of `map/<module>`. Sectors that cannot be read are counted and listed as a warning; the build does not guess. Byte layouts are in [game-formats.md](game-formats.md).
4. **Route graph.** Built from the same library and sectors and written beside the package as `<package>.cabroute` ([navigation.md](navigation.md)). It is written before tiling starts.
5. **Geometry.** Lines, areas, points and pictures are collected (next sections).
6. **Land, coast, extent.** The land is estimated first because the picture's land can extend beyond the roads and the extent must hold it.
7. **Tiles.** For each zoom, shapes are simplified, clipped to tile plus buffer, quantized and encoded (tiles section).
8. **Package.** The writer produces the PMTiles file and the manifest, then the tool re-opens the package as a client would (size and SHA-256 first) and checks the stored tile count.
9. **Identity re-check.** Before the manifest is written, the source identity is computed again from the profile and files; if it differs from the one taken at the start, the build fails ("the profile's mods or the game files changed during the build"). Reason: a build takes seconds to minutes and must not certify inputs that moved under it.

## Inputs: profile, game log, and map identity

### What comes from where

| Source | Gives | Reason |
|---|---|---|
| Profile's own `profile.sii` (read-only) | active mods in order, map module, profile name | A profile can be built without having been played on this PC |
| Game installation and ETS2 user folder | `version.scs`, base archives and installed DLCs, local and Workshop mods | The desktop finds the installation through Steam or Settings; ZIP mod `base` and installed `dlc_*` subfolders are mounted at the root |
| Game log (`game.log.txt`) | the live session marker, profile, version and actual mounts | Live verification uses what the running game actually mounted |
| Mounted archives | everything drawn | Nothing is taken from outside the game's files |

The profile file is parsed under caps (4 MB file, 16 MB text after decompression, at most 1000 mods, names validated); a damaged or unexpected file is an error, never a guess. Nothing is written to a profile.

A mod that is an unpacked folder is accepted only if it has no `map` folder, no `prefab*` folder and no `def/world` folder (all that the builder reads). Such a folder is never mounted or hashed, but it is named in the source identity, so adding or removing one changes the map identity. A folder with map data refuses the identity.

### Two identities

| Identity | Meaning | Hashed | Not hashed |
|---|---|---|---|
| `sourceMapId` (`blake3:...`) | "these game files and these mods" | prefix `cabpilot-source-map-v2`, game, game version, module, number of base archives; then per archive in mount order: file name, size, modification time in nanoseconds, mount subfolder (empty for a whole archive); number of mod folders and, for each, its parent folder name and its own name | archive content, paths, bounds, zoom, projection, style, profile |
| `mapId` (`blake3:...`) | "this exact package build" | `package-build-v4-mvt`, `sourceMapId`, profile id, parser version, layer schema revision, vector schema version, projection type and parameters, zoom range, extent, buffer, simplification tolerance, `--dir`, module, coast mode, coast version (7), `--bounds` if given | archive details directly (they are in `sourceMapId`), the Android style |

Rules:

- Fields are length-framed (`"ab","c"` differs from `"a","bc"`). No path of the user's machine is hashed or stored.
- Both are metadata fingerprints, not content hashes: hashing tens of gigabytes per build is too slow. An archive replaced by a file with the same name, size and modification time is not detected. Reason for accepting it: speed; consequence: a stale map in a very rare case.
- The Android style is not part of `mapId`: styles ship in the APK and change without a new package. The layer schema revision is.
- `sourceMapId` is independent of the profile: two profiles with the same mods draw the same map and have the same `sourceMapId`. The profile is part of `mapId`, so each profile has its own package.
- Package integrity is separate: the manifest's `sha256` covers the whole `.pmtiles` file.
- `mapId` is opaque to Android; the tablet never compares it with the game.

### Session-bound identity and the freshness gate (live match)

The marker may be drawn only if the tablet's package matches what the running game loaded. This is deliberately stricter than the build:

- After successful initialization the plugin writes `[CabPilot] session <generation>` to the game log. The desktop resolver (polling every 2 s on a worker) requires that exact generation, a completed map load whose mod count equals the declared count, and archive mounts it can pair with the resolved mods. It refuses files modified after the estimated game start (derived from the generation timestamp and elapsed log time). A new telemetry session, a stale pose or a new incomplete load invalidates the previous match. A read that collides with the game writing the log is not a failure of the match: the last match of the same session stands for up to three such polls.
- An ambiguous log is refused rather than certified: missing, repeated or unpairable mounts, an announced subfolder with no mount, a repeated mount with no folder, the same archive mounted whole and by folder, or a folder name that is not a plain name. Mounting several views of one archive is refused when two of them serve the same file path, because the order is not in the log.
- When identity fails, the desktop names the reason (plugin not in the log, plugin too old to write the session line, log from another run, no finished map load, a named mod missing or unusable, an unpacked mod with map data, a file changed since the game started). A reason is shown only after two polls (4 s) agree. The tablet is not sent the reason.
- The tablet draws the truck only if all hold: the telemetry link is connected and fresh; the snapshot's game and `sourceMapId` equal the package's; the heading is finite; the position is inside the package extent (half-open; never clamped). Unknown or mismatched identity hides the marker, not the map or the gauges.

The identity of a build comes from the profile and installation; the live identity comes from the log. A profile file cannot prove what a running game mounted (it is saved during play, and it lists mods the game may have skipped). When the two agree the packages match; when they do not, the marker stays hidden.

## Desktop build job

The desktop service starts its own executable with `--map-build`. `profiles --user-dir <dir> --root <profiles folder> [--game-dir <dir>] [--only <ID>]` reads each profile and the mods it names and answers, per profile, with what a build of it needs (module, mods, `sourceMapId`, profile file) or why it cannot be built. Before a build the service asks again for that one profile, then runs `build` to mount archives, read map data and build the package. On Windows the child has no console window and runs at below-normal priority so a build during a drive does not make the game stutter.

**States** (`MapBuildState`): `Idle`, `Running(phase)`, `Succeeded(tiles, size, mods, warnings, replaced, profile)`, `Failed(problem)`, `Canceled`. Phases `Starting`, `Reading`, `Tiling`, `Publishing` come from the tool's messages and only move forward. One job at a time; starting while one runs is refused. A failure is a value that the desktop puts into words with what to do about it.

**Progress** is an estimate from announced steps, not a measurement of work (`map_progress.rs`). It never goes back. Each step is a `BuilderEvent` on a line of its own.

| Message | Percent |
|---|---|
| `mounted` | 8 |
| `libraryLoaded` | 16 |
| `sectorsRead` | 50 |
| `linesCollected` | 58 |
| `tilingStarted` (first and last zoom) | 60 |
| each `zoomBuilt` | 60 to 94, split over the zoom levels with weight 1, 2, 3, ... (higher zooms hold more tiles) |
| `packageWritten` | 96 |
| publishing | 99 |

The weights come from timing builds on one machine and one profile. ASSUMPTION: other setups may show stalls; the land and coast estimate runs between 58 and 60 percent and the route graph between 50 and 58, so those steps appear as pauses. If stalls matter, the tool should print real counts.

**Publishing rules** (`publish` in `map_build.rs`):

1. The tool writes into a staging folder (`maps-build` beside `maps` in the service data folder), which the job empties before and removes after.
2. The staging folder must have exactly one package visible to the server's catalog reader. Its source identity, profile id, game (`ets2`) and module must match the build plan; its `mapId` must have a `blake3:` prefix and at least 12 lowercase hexadecimal characters. Otherwise nothing is published.
3. File name: `ets2-<module>-<first 12 hex of the map id>.pmtiles`. Moves happen in this order: route graph, package, manifest. The server lists a map only when its manifest exists, so a half-published map is never offered.
4. Replacement: packages with the `ets2-` prefix that share game, module, `sourceMapId` and profile but have a different `mapId` are removed (manifest first, then package and graph). Another profile's package of the same mods, packages of other mod sets, and any file the player put in the folder are never touched.
5. Cancel stops the child process and publishes nothing; a known-good package is never replaced by a canceled, failed or checked-and-rejected build.
6. Deleting a map from the desktop removes its manifest first, then the package and graph; refused while a build runs.
7. The package and manifest are each written as `.partial` and renamed when complete, so a cut-off build leaves nothing at the final name.

## Geometry collected

### Roads and prefabs (`roads`, `prefabs`)

- **Road class.** A road's class comes from the lane type names of its look: any `motorway` lane gives `motorway`; else any `expressway` lane gives `main`; else `local`. A road with no lanes (or no known look, or a missing node) is not drawn and is counted in the manifest warnings.
- **Prefab roads** (junctions, exits, roundabouts) become lines from the placed prefab's shape. Each piece takes the class of the road hanging on the prefab's node nearest to it (the widest, where several hang on one node), so that a prefab is as wide as the roads it joins; in the base game 59% of the nodes where exactly two visible items meet joined a prefab to a road of another class, which showed as a step in width. Class `junction` is left for a prefab with no road at any of its nodes. Placement of a prefab from its descriptor and nodes is in [game-formats.md](game-formats.md).
- **Hidden.** Roads and prefab road shapes the game flags as hidden (not shown on its map) get class `hidden`, whatever their look, and no tile carries them: `chain` and the tiler leave the class out. They still count for the land the roads imply (coast, contours, extent) and for the route graph ([navigation.md](navigation.md)). Hidden prefabs add no filled areas. A hidden road or prefab that is also secret is not `hidden`: it is a secret road, classed by its lanes (`junction` for a prefab).
- **Secret.** A road or prefab road with the game's secret flag carries `secret` = `1` and is never chained to a non-secret line. It is always written. The style draws it dashed in its own `secret-roads-*` layers and keeps it out of the solid layers and the casing; the Android setting *Show secret roads* (default on) shows or hides those layers.
- **Prefab areas.** Each visible prefab's filled outline becomes a `prefabs` polygon whose `color` (`light`, `dark`, `green`, `other`) is read from the prefab's color flags (bit 1 `light`, bit 2 `dark`, bit 3 `green`, else `other`; bit 0 "drawn over roads" is not kept). ASSUMPTION: the mapping follows TsMap's reading of those flags, not game documentation; `light` is taken to mean paved.
- **Map areas.** The game's map-area items (rest-area ground, car parks, green spaces) are added to the same `prefabs` layer with index 0 `other`, 1 `light`, 2 `dark`, 3 `green`. Hidden areas, areas whose flags match the mask `0x1000_0010` (the secret flag; ASSUMPTION: the mask follows another project's reading of the flags), navigation colors 4 to 8 and areas with a missing node are left out.
- **Levels.** A road that passes over another carries `level` = `1` (over a road on the ground) or `2` (over a road of level 1); roads on the ground carry none. Each drawn road piece and each prefab road piece is tested against the others in a 64 m grid: where two pieces of items that share no node cross on the map and their heights at the crossing differ by at least 4 m, the higher one is over the lower one. Heights are the nodes' height, linear between a road's two nodes; a prefab has one height, the mean of its nodes. Pieces beside a piece that is over another road, on the same road, are over it too. Hidden roads take no part. Levels above 2 are written as 2. A road with a level is cut where it turns back on itself by more than 120 degrees (a prefab's fork, walked out one branch and back along the other: 12 such places in the base game), so each branch ends flat instead of in a round tip; on the ground it stays whole. ASSUMPTION: the 4 m threshold; in the base game 4,318 of 4,321 crossings of unconnected visible roads (prefabs left out) differ by 4 m or more, mostly 6 to 12 m. The style draws a road with a level again over everything on the ground, with a soft shadow, level 1 before level 2.
- **Chaining.** Straight pieces of one class, secret state and level that meet end to start exactly are joined into polylines before tiling: first the ones that follow each other, then runs that meet anywhere, where exactly two runs of that kind end (a junction of three or more stays as it is; a road over another is still cut where it folds back). A road is thus whole polylines, which simplification can thin; as pieces of two points it could not (in the base game 99 percent of the 204,000 road lines in a zoom 8 view were under one pixel long, and after joining 13,000 remained).

### Buildings

A building footprint is the bounding box of its model (from the `.pmg` header), scaled and turned to the model node's facing, with `height` in whole meters. Models are taken from `.base` and `.aux` sectors (most buildings are only in `.aux`); the model definition must be a building (path under `model/building/` or a panorama path containing `building`). Models under 1 m tall (fences, walls) are dropped. The tiler carries buildings from zoom 12 (`BUILDINGS_MIN_ZOOM`).

### Ferry and train lines (`routes`)

One line per pair of terminals (the connection with intermediate points is preferred, else the one starting at the smaller token). Ports come from the ferry definitions; positions from the ferry items (the node position when the node exists). A connection with intermediate points is a smooth curve through them using the direction given at each. Attributes: `kind` (`ferry` or `train`), `name` (the two terminal names sorted and joined with ` - `; may be empty).

### Facilities and icons (`pois`)

Facilities come from inside placed prefabs (spawn points and trigger points) and from map overlay and trigger items. Kinds: `gas`, `service`, `weigh`, `dealer`, `garage`, `recruitment`, `parking` (a place to park and sleep), `landmark`, `bus`, `viewpoint`. Rules:

- Hidden prefabs give none. Two of one kind within 25 m count as one (a station has several pumps).
- First zoom: 11 for `gas`, `parking`, `landmark`, `bus`, `viewpoint`; 10 for the rarer `service`, `weigh`, `dealer`, `garage`, `recruitment`.
- `name` is set only where the game provides one, from its English localization: the brand of a dealer (taken from the prefab path), the name of a landmark or viewpoint (from the game's photo album definitions). A missing name leaves the icon without a label, never without the icon.
- Each kind's icon is the game's own picture, stored in the package as `facility-<kind>` (128 x 128 PNG). The game's icons are signed-distance-field textures; the builder samples the four distance channels between texels, turns them into coverage and adds them up with the material's shape colors, at four times the stored size.

### Logos, shields, traffic icons (`logos`)

One point per company site, road overlay item or terminal, from zoom 12 (traffic lights from 13); the `logo` attribute names a picture in the package:

| Picture name | Source |
|---|---|
| `<company unit name>` | The company's small logo: the texture its material names (`material/ui/company/small/<name>.mat`), with `<name>.tobj` as fallback. A company whose logo cannot be read is counted and listed (a few names) in the warnings. |
| `road-<token>` | Road shield, toll, border or weigh overlay picture (`material/ui/map/road/road_<token>.mat`); also the ferry terminal (`road-port_overlay`) and train terminal (`road-train_ico`) pictures, placed at the terminal node. A hyphen never occurs in a company name, so names cannot collide. |
| `traffic-roadwork`, `traffic-railcrossing`, `traffic-light` | Drawn by `map-build` itself (the game has no map icon for them); road works are prefabs whose path holds `/roadwork/`, level crossings are `rail<N>_x_road` prefabs; hidden prefabs excluded. A traffic light is one point per crossing, at the middle of the places where its traffic waits; prefabs with lights within 40 m are one crossing (see [game-formats.md](game-formats.md#117-traffic-lights)). The picture shows all three lamps because the state is not known. |

All pictures are PNG, stored in the package after the tile data (index in the metadata key `cabpilot_images`, offsets counted from the end of the tile data). The Android app loads at most 2,000 pictures of at most 256 KiB each. A logo path that leaves the logo folder or holds characters outside `a-z A-Z 0-9 _ - . /` is rejected. Texture formats the reader does not support (multiple mip levels, block-compressed logos) give no logo and are counted.

### Places (`places`)

One point per city at the mean of its city items, `name` the English text of the definition's `city_name_localized` key (else `city_name`, UTF-8; the route graph names the city the same way, so a search for `Copenhagen` finds it) and `rank` as a string. Countries are places of rank `0` (name and position from the country definition), carried from zoom 6. Cities with no definition are left out and counted.

| Rank | Population | First zoom |
|---|---|---|
| 0 (country) | n/a | 6 |
| 1 | 500,000 and up | 6 |
| 2 | 150,000 and up | 8 |
| 3 | 50,000 and up | 10 |
| 4 | less, or no population given | 11 |

## Land, coast and elevation

The game has neither a coast line nor a height map. It has roads, a world picture under its own map screen, and heights on the nodes that roads and prefabs hang on.

### Where the land comes from

`--coast auto` (the default and what the desktop uses) tries the picture, then falls back to the roads. `background` is an error if the picture cannot be used; `roads` never reads it.

**1. The picture under the game's map (preferred).** The game draws a world picture behind its map: land in one color, sea in another, made for that map by whoever made the map (the game, a map mod, a background mod). It is the one coast that is right for any map the game can draw, including maps that are not Earth.

- Source: the four tiles `material/ui/map/map0` to `map3` (laid two by two, first column first) or the single `material/ui/map/map.tobj`. Each can be a game texture or point to a BC1, BC3 or BC7 DDS file. The last mount that has a file wins.
- Placement: `def/map_data.sii` or `def/map_data/ui_map.sui` gives the picture's center (game position) and size (kilometers). If the camera limits match the image edges in editor coordinates, the size is used directly in game meters after converting from kilometers (Grand Utopia). Otherwise `def/climate.sii` gives the world degrees per game meter used to convert the size.
- Alignment: editor-scale pictures keep their declared placement. Geographic pictures can be moved by up to 4000 m (steps of 250 m) to the place where most road points lie on land (smaller move wins on ties).
- Land and sea: the color of pixel (0, 0) is the sea. For editor-scale images where that corner can contain land, the builder looks for a color within six units per RGB channel of a majority of border samples, including across compressed tiles. It rejects the picture if no such color is found. A pixel further than six units per channel from the sea color is land. Ponds under 64 pixels are painting specks and are filled; real lakes stay as holes.
- Acceptance: at least 90 percent of the road points must lie on the picture's land after alignment and landmass fitting; otherwise the picture is rejected ("only N percent of the road points are on its land") and the roads are used. This also refuses a picture whose placement units are not what the code assumes.
- Land of the build: all of the picture's land, including areas far beyond the roads. Geographic pictures get land in the cells (250 m) of the roads that lie at the picture's coast (within 250 m of its land), to account for alignment errors; a road farther out is a bridge and leaves the sea under it (in the base game with the Scandinavia map the Great Belt and the Øresund stay open; the Little Belt is narrower than a cell and closes); editor-scale pictures keep water under bridges. The land grid is 62.5 m where it fits within 40 million cells. The package extent grows to hold the land (about 276 km a side for the base game with 11 DLC maps, compared with 212 km for roads only).
- Cost: reading the picture takes about a second and up to a few hundred megabytes for a mod's 128 MB DDS (held while read).
- Landmasses that the game draws at another scale (Britain): the picture has one scale (about 1:19) but the game draws Britain's roads at about 1:15, so one placement cannot fit both. After the global alignment, road networks (roads that run into each other; ferries and trains do not join; networks under 400 lines are fragments; the largest is the mainland) that are not the largest, have at least 200 road points, have fewer than 97 percent of them on land, and are mostly on a piece of land no larger network is mostly on, get a placement of their own: scale (0.95 to 1.45), turn (within 3 degrees) and move (within 15 km) about the middle of their roads. The cost is the mean distance of road points from land (capped at 20 km) plus 300 m per unit of log scale, so no more scale than the roads need is taken. A placement is kept only if it puts at least 5 more of every 100 road points on land and at least 90 percent in all. The piece of land the network is on, and the pieces nearest to it that no other network owns (Ireland, Hebrides, Orkneys), move with it. A piece of land with at least 8 road points of the mainland's network on it (a network keeps a sample of about 4000 points, so that is some thousands of roads) belongs to the mainland and never moves, whichever small network is nearest: in the base game with the Scandinavia map, a 426-road fragment at the Great Belt bridge had taken Zealand 4.5 km to the west and left Copenhagen in the sea. Pictures over 80 million pixels are not fitted. The build prints each landmass moved with its scale and before/after land share.

**2. Road-derived land (fallback).** Used when there is no readable picture or the roads do not sit on it.

- Every road and prefab road line is marked on a grid of 250 m cells (starting at a sector corner; a sector is 4000 m), grown by 750 m with a Euclidean distance transform, gaps narrower than 3 km are closed (grow, then shrink by 1500 m), and every empty region that the outside of the map cannot reach over empty cells is land (a lake, a forest with no road). A strait or gulf connected to the outside stays sea.
- The sea is kept open along every ferry line (sea from 3000 m from its ends, 750 m to each side), and ferry lines also seed the flood fill of the sea, so that a narrow strait with roads on both sides (the Channel, about 4 km wide in the game) and a gulf only ferries reach (the Baltic) stay sea.
- Limits: the coast is the outermost road plus about 750 m, so it is rough to a kilometer or two; a long coast stretch with no road is inferred; where the map ends the land ends in a straight line that the coast layer draws like a shore; a strait narrower than about 3 km (the Bosphorus) is closed; lakes are land.

### Coast layer

The land grid is read as a field of coverage (0 to 1) at the corners of a coarser spacing, and the coast is where coverage crosses one half; marching squares turn it into curves (not steps) and into one convex piece of land per cell the coast crosses. The spacing per zoom is a quarter of the elevation cell, but never finer than the grid itself:

| Zoom | Land field spacing |
|---|---|
| 6, 7 | 1000 m |
| 8 | 500 m |
| 9 | 250 m |
| 10 | 125 m |
| 11 to 14 | 62.5 m (with the picture); road-derived land stays at its 250 m cell |

The `coast` layer holds closed rings as line features with no attributes, simplified for the zoom, at every zoom 6 to 14. The style draws it over the elevation bands.

### Elevation bands (`contours`)

- Heights are the nodes of roads (both ends) and of prefabs, hidden ones too, with a height from -500 m up to but not including 5000 m (others are placeholders). Game heights are squeezed (the Alps reach about 200 m).
- Estimate: points are averaged per grid cell; every grid corner takes an inverse-square-distance mean of the nearby cell averages (the first ring of cells with data and the next one); each cell is two triangles with linear height. Triangles are cut at the band limits into convex pieces; a run of cells inside one band is one rectangle. Pieces are clipped to the land (a cell the coast crosses is cut into pieces of the field's spacing), so bands end exactly on the coast and ground with no node takes the heights around it.
- Where there are no nodes (land the picture draws far beyond the roads) heights near the nodes count up to 12 km away and fade to level ground (0) over the half of that nearest the limit; past it the ground is level. Reason: no hills the game cannot tell of; Africa or Russia are one plain.
- Band height 25 m. `elevation` is the lower limit in meters, written as a string.
- Tiles of zoom 6 to 10 carry bands, cut finer as the zoom grows so a cell is about three pixels: 4000 m at zoom 6 and 7, 2000 m at 8, 1000 m at 9, 500 m at 10. Above zoom 10 there are no bands (they would be blocks); the layer then holds the land as flat pieces of `elevation` `0`, so that the style can draw the land apart from the sea, which is the background. Land far from the coast is a few large squares (blocks of up to 64 field cells, halved until wholly land or sea) and a cell the coast crosses is one piece clipped to the land.
- Limit: heights between roads are an estimate; in country with few roads the bands are broad. The default following view is above the elevation bands' zoom range.

## Projection (`cabpilot-mercator-v1`)

The builder fits the road lines, prefab areas and land into a square with a 64 m margin and rounds its span up to a multiple of 1024 m. The span need not be a power of two because the tiles use the global Web Mercator grid. The synthetic placement works for both real and fictional maps and leaves telemetry and routing in game units. See [the projection specification](protocol/map-package.md#projection-cabpilot-mercator-v1) for the formulas and bounds rules.

## Tiles

`map-tiles::vtiler` writes, for each zoom, every tile that has something in it. Settings (`VectorSettings::default`, part of `mapId`): extent 4096, buffer 64 units, simplification tolerance 0.75 units at the zoom being built. Roads below zoom 12 are an overview and are simplified by 2 units (a quarter of a pixel at the 512 px the style draws a tile), and pieces of road shorter than 6 units there are left out. In the base game this took the package from 26.4 to 21.7 MB and the roads of a zoom 8 view from 204,000 lines to 13,000; against the old package, at most 1.6 percent of the road pixels of the busiest tile of a zoom (at zoom 8) moved by more than a pixel and none were added.

- **Default zooms 6 to 14.** At zoom 14 a tile unit is about 0.6 m. Overzooming avoids storing a deeper level for data that rarely provides measured road widths and lanes. Zoom 6 is low enough to show the full map.
- **Default region.** Build the whole map as one package per profile, with no country or DLC split.
- **Per shape:** simplify (Douglas-Peucker; lines and closed area rings; routes and coast the same; elevation bands are already cut for the zoom and are not simplified), project to fractional tile coordinates, find the tiles it reaches with the buffer, clip to tile plus buffer (lines by polyline clipping, polygons by Sutherland-Hodgman), quantize to integer units (rounded; repeated points dropped; points on a far edge clamped inside the tile), encode as MVT, gzip.
- **Quantization and simplification error:** at most half a unit from quantization (about 0.3 m at zoom 14; computed), and 0.75 units from simplification (about 0.45 m at zoom 14, larger at lower zooms by design). The accuracy check below was run at zoom 14 data.
- **Points** (places, pois, logos) are written once, in the tile that holds them, with no buffer copy; the renderer places labels across tile edges.
- **Features:** roads are grouped per class, secret state and level (one feature per group per tile); prefabs per color; buildings one feature per building (no holes); contours per elevation; routes one per route per tile; coast one multi-line feature.
- **Layer order in a tile:** `contours`, `coast`, `prefabs`, `buildings`, `routes`, `roads`, `pois`, `logos`, `places`. Empty layers are omitted; an empty tile is absent.
- **MVT encoder:** the project's own (no crate), pinned by the byte sequences of the MVT specification's own examples for line strings, polygons and points; the project's reader decodes them back (used by the desktop preview and by tests). Polygon rings are written closed with a consistent winding.
- An attribute with no data is omitted, never invented. Stable game identifiers are kept apart from display labels.
- A new layer, attribute or changed meaning bumps `LAYER_SCHEMA_REVISION`, which is part of `mapId`, so installed packages are replaced by a rebuild.

## Layers

For layer names, attributes and zoom ranges, see the [map package layer schema](protocol/map-package.md#layers).

## Package and manifest

The [package specification](protocol/map-package.md#package-archive) defines the archive layout, metadata, separate manifest and client checks. Build warnings describe what was skipped, such as unreadable sectors, missing geometry, labels or pictures. A build with `--bounds` also warns that the map is partial.

## Rendering on Android

The [Android map screen](../apps/android/README.md#5-map-screen) describes styles, overlays and camera behavior. The [desktop preview](desktop-app.md#8-map-preview) renders a built package without live tracking.

## Accuracy evidence

See [Testing: marker alignment](testing.md#marker-alignment-tolerance) for the acceptance threshold, commands and recorded results. This check measures alignment with CabPilot's own geometry; it does not verify that the prefab outlines match the game's map.

## `map-check`

[`map-check`](development.md#map-check) mounts the game folder and any explicitly supplied mod archives for diagnostics. Those mounts do not prove live map identity.

## Constraints that are rules

- Treat archives as untrusted input: read only the entries needed, cap sizes, refuse unreadable or unexpected files instead of guessing, parse in a killable child process.
- Never publish a map that failed the post-build checks or was built from inputs that changed during the build.
- The tablet draws only from the APK and the verified package; no network resource in a style.
- Game artwork exists only in the map file built on the player's own PC; never in the repository, APK or a release.
- Partial or uncertain data is left out and counted in the warnings, not drawn as if known.

## Known limitations and open items

| Item | State |
|---|---|
| Road widths and lanes | Not decoded. Only about 5.4 percent of roads state a width in their look; the rest use road-template models whose geometry is not read. Roads are drawn by class with widths set in the style. |
| Roundabouts and map mods | The [recorded marker alignment checks](testing.md#marker-alignment-tolerance) do not cover larger roundabouts or map mods. |
| Captured landmarks | Cannot be shown as captured: the map file holds no photo progress; all landmarks use the not-captured icon. |
| City labels | Six city items of three cities have no definition in the mounted archives (cause not found), so they get no label. Names are the English localization where the game has one (393 of 400 cities in the base game with its map DLCs), else the default `city_name`; other languages are not read. The mean of a city's items as label spot is an ASSUMPTION; items of one city can be kilometers apart. |
| Facilities | Whether the game shows every parking point is unverified; two close points are merged within 25 m, which may join two real ones. Truck-stop and hotel spawn points and bus-stop items are not drawn. |
| Hidden roads | Not in the tiles, so they cannot be shown; they are still in the route graph, where they cost more. A package built before revision 17 carries them, and the styles keep a `roads-hidden` layer for those until the map is built again. |
| Coast | Road-derived coast is rough to a kilometer or two. A picture in a block format other than BC1/BC3 falls back to it. Land stops at the picture's edge and the coast runs along that edge. No land fill under the bands from zoom 11 up (the coast line shows, the ground color does not). |
| Elevation | Estimated; broad bands where roads are few. |
| Packages | Only `.pmtiles` with `schemaVersion` 3 are listed or read; a package built before a layer schema bump is rebuilt, not migrated. |
| Unpacked mods | An unpacked mod folder that carries map data is refused, not read. |
