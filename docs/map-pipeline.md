# Map pipeline

How CabPilot turns the game's own files into one map package for a game profile, and how the Android app draws it. Everything here is checked against the code (`map-tiles`, `scs-world`, `crates/map-build`, `companion-service`, `scs-vfs`, the Android styles). Statements not grounded in code are marked ASSUMPTION; numbers that were measured once are marked with what they were measured on.

Related documents: the file format is [protocol/map-package.md](protocol/map-package.md); byte-level formats of the game files are in [game-formats.md](game-formats.md); the route graph written beside the package is in [navigation.md](navigation.md); live telemetry and the heading rule are in [telemetry.md](telemetry.md); the app sides are [apps/desktop/README.md](../apps/desktop/README.md) and [apps/android/README.md](../apps/android/README.md); trust boundaries are in [security.md](security.md); checks and tests are in [development.md](development.md) and [testing.md](testing.md).

## Summary

| Item | Value |
|---|---|
| Output | `<name>.pmtiles` (PMTiles v3, gzip MVT, extent 4096) + `<name>.pmtiles.manifest.json` + `<name>.pmtiles.cabroute` (route graph) |
| Manifest `schemaVersion` / PMTiles metadata `schema_version` | 1 |
| Layer schema revision (`LAYER_SCHEMA_REVISION`) | 8 |
| Projection | `cabpilot-mercator-v1`, synthetic, 1 game meter = 1 Mercator meter, centered on longitude 0, latitude 0 |
| Zoom range | 6 to 14, or 4 to 14 where the map goes on to [the rest of the world](#the-rest-of-the-world); whole map, no region split |
| One package per | game profile (its mods and map module) |
| [Layers](protocol/map-package.md#layers) | `contours`, `water`, `coast`, `borders`, `prefabs`, `buildings`, `routes`, `roads`, `fades`, `pois`, `logos`, `places` |
| Drawn by | MapLibre Native 13.9.0 on Android, from styles bundled in the APK; no network |
| Builder | `map-build` library, run by the desktop program as a child process of itself |

The package is built on the player's PC from the player's own game installation and is not redistributable: it contains the game's artwork (company logos, facility icons, road shields). See [Contributing](../CONTRIBUTING.md#ground-rules).

## Build flow

```mermaid
flowchart TD
    A[Desktop: pick profile] --> B[Plan: profile.sii mods and module + installed archives and version]
    B --> C[Source identity: sourceMapId]
    C --> D[Mount archives read-only in game order]
    D --> E[Library: definitions, prefab descriptors, road looks, cities, countries, ferries, models, localization]
    E --> F[Sectors: .base and .aux of map/module and of the maps apart]
    F --> G[Route graph .cabroute]
    F --> H[Geometry: road lines, prefab shapes and areas, map areas, buildings, routes, facilities, logos, shields, ground heights, water]
    H --> I[Land and coast: game's backdrop picture and the world past it, else road-derived]
    I --> J[Fit synthetic Mercator extent]
    J --> K[Per zoom: simplify, clip, quantize, MVT, gzip]
    K --> L[PMTiles writer + manifest + SHA-256]
    L --> M[Verify as a client would]
    M --> N[Desktop: check identity, publish atomically, replace older package]
```

The desktop runs the build as a [job of the companion service](../crates/companion-service/README.md#map-build-job).

Stages in code order (`crates/map-build/src/build/`, `run` in `mod.rs`):

1. **Resolve inputs.** A build always has a profile (the options are in [map-build](../crates/map-build/README.md#command-line)). `--without` names the parts the player [leaves out](#parts-that-can-be-left-out). `--bounds`, the zoom options and `--coast auto|background|roads` are for diagnostics; the desktop passes none of them.
2. **Mount.** Archives are mounted read-only: base archives first, then the profile's mods in the profile's order. Later mounts win, as in the game. The module the profile plays must equal `--module`.
3. **Parse.** `Library::load` reads the definitions, `Sectors::load` every `.base` and `.aux` sector of `map/<module>` and of the [maps apart](#maps-apart-from-the-world). Sectors that cannot be read are counted and listed as a warning; the build does not guess.
4. **Route graph.** Built from the same library and sectors, beside the ground and the coast, and written before tiling starts ([navigation.md](navigation.md)).
5. **Geometry.** Lines, areas, points and pictures are collected (next sections).
6. **Land, coast, borders, extent.** The land comes first, because the picture's land can extend beyond the roads and the extent must hold it.
7. **Tiles.** For each zoom, shapes are simplified, clipped to tile plus buffer, quantized and encoded ([map-tiles](../crates/map-tiles/README.md#tiles)).
8. **Package.** The writer produces the PMTiles file and the manifest, then the tool re-opens the package as a client would and checks it.
9. **Identity re-check.** Before the manifest is written, the source identity is computed again; if it differs from the one taken at the start, the build fails. Reason: a build takes seconds to minutes and must not certify inputs that moved under it.

### All cores

A build uses every core (`rayon`); the desktop starts it below normal priority, so that a game keeps what it needs. Definitions, sectors and the ground are read by many threads at once, each with a fork of the mounted archives (`Vfs::fork`). The route graph, the coast and the ground are made side by side. The game's world picture, the water, the bands, the coast field and the tiles of a zoom are cut into parts.

The same inputs give the same package and route graph to the byte, whatever the number of cores: parts are put together in a fixed order, or in a way that has none (the highest of two heights, the union of two masks). Keep it so, since `sha256` and the check of a change rest on it.

The world picture is kept as one bit a pixel, land or sea, and its pieces of land as runs of pixels in a row: a picture can have 900 million pixels. Each thread parses a few sectors at a time. Once the graph, ground, coast and borders are ready, the builder releases the parsed sectors, definitions, backdrop and mounted archives. It keeps the bounds of the initial view and uses the same road segments to build both sets of polylines. The tiler indexes the geometry for one zoom and encodes up to 1,024 tiles at a time.

### Build time and memory

Measured at `a491552c` with [`scripts\bench-map-build.ps1`](development.md#measuring-map-builds) on a Ryzen 5 7500F (12 threads) with 32 GB of RAM, one build at a time, for the whole map at its default zooms. The time is that of the fastest run, and the memory the most that any run took, of two or more. [The rest of the world](#the-rest-of-the-world) is about 2 s and 20 MB of the base game's build (a zoom 14 tile for every place on land). The desktop app runs the same library in a child process; the app's own memory is not counted. Peak RAM is the builder's peak working set and committed is its peak pagefile usage, both as Windows reports them, in GiB.

| Setup | Game version | Sectors | Time | Peak RAM | Committed | Package | Route graph |
|---|---|---|---|---|---|---|---|
| ETS2, base game and DLC maps (no mods) | 1.62.4.2 | 2,296 | 36 s | 2.4 | 2.5 | 133.2 MB | 53.3 MB |
| ATS, base game and DLC maps (no mods) | 1.62.3.2 | 1,850 | 29 s | 2.3 | 2.4 | 110.8 MB | 47.1 MB |
| ETS2, ProMods Europe (24 mods) | 1.62.4.2 | 3,068 | 55 s | 3.0 | 3.2 | 168.2 MB | 72.8 MB |
| ATS, ProMods Canada and a background map (6 mods) | 1.62.3.2 | 1,946 | 34 s | 3.3 | 3.5 | 128.3 MB | 49.7 MB |

The size of the game's world picture ([Where the land comes from](#where-the-land-comes-from)) shows in the time and the memory: 4096 x 4096 px in the base game, 10000 x 10000 px with ProMods Europe and 30000 x 30000 px in the ATS set, which needs the most memory although it has a third fewer roads than ProMods Europe.

## Inputs: profile, game log, and map identity

### What comes from where

| Source | Gives | Reason |
|---|---|---|
| Profile's own `profile.sii` (read-only) | active mods in order, map module, profile name | A profile can be built without having been played on this PC |
| Game installation and user folder | `version.scs`, base archives and installed DLCs, local and Workshop mods | The desktop finds the installation through Steam or Settings; ZIP mod `base` and installed `dlc_*` subfolders are mounted at the root |
| Game log (`game.log.txt`) | the live session marker, profile, version and actual mounts | Live verification uses what the running game actually mounted |
| Mounted archives | everything drawn where the game's map is | It is the game's own map |
| World data in the program (Natural Earth, public domain) | land and lakes past the game's picture, borders | The game has none of it; the build stays offline ([The rest of the world](#the-rest-of-the-world)) |

The profile file is parsed under caps (4 MB file, 16 MB text after decompression, at most 1000 mods, names validated); a damaged or unexpected file is an error, never a guess. Nothing is written to a profile.

A mod that is an unpacked folder is mounted like an archive if it has a `map`, `prefab*` or `def/world` folder, and every file in it (path, size, modification time) is part of the source identity. A folder without them (sounds, trucks, weather) is never mounted or hashed. A folder that carries map data is refused if it holds a link, names that differ only in case, or `base` or `dlc_*` parts; the live identity is checked every two seconds, which lists such a folder each time.

An active mod that is [not installed](../crates/scs-vfs/README.md#game-log-and-active-mods) is left out of the map and of the source identity, because the game cannot load it either. The **Maps** page names it. So is a Workshop mod that has no package for the game's version, and the manifest warnings name that one too, because a map mod among them can leave roads out.

A mod whose archive [cannot be read](../crates/scs-vfs/README.md#game-log-and-active-mods) is not mounted either, but it stays in the source identity, because the game may load it and show something the map lacks. The **Maps** page and the manifest warnings name it. Where the archive opens and a file the map needs in it cannot be read, such as an encrypted road look or sector, the build fails and names the mod. Encrypted data is never decrypted. A file that is only marked as encrypted, over plain data, [is read](../crates/scs-archive/README.md#zip).

### Two identities

| Identity | Meaning | Hashed | Not hashed |
|---|---|---|---|
| `sourceMapId` (`blake3:...`) | "these game files and these mods" | prefix `cabpilot-source-map-v2`, game, game version, module, number of base archives; then per archive of the game and per mod [with map data](#mods-that-are-not-part-of-the-map), in mount order: file name, size, modification time in nanoseconds, mount subfolder (empty for a whole archive) | the other mods, archive content, paths, bounds, zoom, projection, style, profile |
| `mapId` (`blake3:...`) | "this exact package build" | `cabpilot-package-v1`, `sourceMapId`, profile id, parser version, layer schema revision, vector schema version, projection type and parameters, zoom range, extent, buffer, simplification tolerance, `--dir`, module, coast mode, `COAST_VERSION`, the version of the world data and its borders if they are drawn, `--bounds` if given | archive details directly (they are in `sourceMapId`), the Android style |

Rules:

- Fields are length-framed (`"ab","c"` differs from `"a","bc"`). No path of the user's machine is hashed or stored.
- Both are metadata fingerprints, not content hashes: hashing tens of gigabytes per build is too slow. An archive replaced by a file with the same name, size and modification time is not detected; the consequence is a stale map in a very rare case.
- Two profiles with the same mods draw the same map and have the same `sourceMapId`; the profile is part of `mapId`, so each has its own package.
- The Android style is not part of `mapId`: styles ship in the APK and change without a new package. The layer schema revision is.

### Mods that are not part of the map

Sound, truck, trailer and weather mods change nothing on the map, and Steam updates them at any time. So only mods with a file that the builder reads are part of `sourceMapId`. An update of another mod, or turning it on or off, leaves a built map the right one. `scs-vfs` (`map_data.rs`) decides by the names of the files, per mounted part of a mod:

| Counts | Where |
|---|---|
| Every file | `map`, `def/city`, `def/company`, `def/country`, `def/ferry`, `def/map_data`, `def/photo_album`, `locale/en_us`, `material/ui/map`, `material/ui/company` |
| `def/city*`, `def/company*`, `def/map_data*`, `def/climate.sii` | directly in `def` |
| `model.*`, `prefab*`, `road_look*`, `semaphore_profile*`, `sign.*`, `terrain_material.*`, `terrain_profile.*`, `traffic_lane*` | `def/world` |
| `.ppd` | anywhere |
| `.pmg` of a building, sign or speed camera, by its path | anywhere but the large folders below |
| `.mat` | `umatlib`, and `ground`, `road`, `terrain` and `water` in `material` |

- `automat`, `sound`, `unit` and `vehicle` are not looked into, and `locale/en_us/local_module.*` does not count: those are the texts of one mod, and the game's own come first.
- In doubt a mod counts: one that cannot be opened or listed, and an unpacked folder that is mounted.
- ASSUMPTION: no mod changes the map only through geometry or a material in an unusual place, a translation of another mod's module, or a file that its listing does not name. If one did, a map built before it was added would still count as the right one.
- The table follows what a build reads. A build that reads a new kind of file has to add it there.

`map-build identity <game.log.txt>` names the mods that are not part of the map.

### Session-bound identity and the freshness gate (live match)

The marker may be drawn only if the Android device's package matches what the running game loaded. This is deliberately stricter than the build, because a profile file cannot prove what a running game mounted: it is saved during play, and it lists mods the game may have skipped. The live identity therefore comes from the game log ([lines used](../crates/scs-vfs/README.md#game-log-and-active-mods)).

- The desktop resolver polls the log every 2 s on a worker. It requires the exact session line the plugin wrote (`[CabPilot] session <generation>`), a completed map load whose mod count equals the declared count, and archive mounts (under Proton their Windows paths are resolved in the game's prefix) it can pair with the resolved mods.
- Which mods have map data is inside them, and the desktop process opens no archive. So it takes a fingerprint of the metadata of everything that is mounted, and asks the map-build child (`identity`) for the `sourceMapId` that goes with it. The answer stands while the fingerprint does, so the child runs once per load, for about 1.5 s with the 32 mods of a ProMods profile. A failure is asked about again after 15 s.
- It refuses files modified after the estimated game start, and an ambiguous log is refused rather than certified. Mounting several views of one archive is refused when two of them serve the same file path, because the order is not in the log.
- A new telemetry session, a stale pose or a new incomplete load invalidates the previous match. A read that collides with the game writing the log does not: the last match of the same session stands for up to three such polls.
- When identity fails, the desktop names the reason once two polls agree. The Android device is not sent the reason.
- The app then [draws the truck](../apps/android/README.md#when-the-truck-and-route-are-drawn) only on a package with the same `sourceMapId`. Unknown or mismatched identity hides the marker, not the map or the gauges.

## Geometry collected

### Roads and prefabs (`roads`, `prefabs`)

The layers and their attributes are in the [package format](protocol/map-package.md#layers). How they are filled:

- **Road class.** A side whose [lane variant](../crates/scs-map/README.md#road-looks) is `motorway`, `expressway` or `local_road` is of that class. Otherwise it goes by the lane type names of the road's look, and the larger side counts: any `motorway` lane (ATS: `freeway`) gives `motorway`; else any `expressway` lane (ATS: `divided`) gives `main`; else `local`. A road with no lanes, no known look or a missing node is not drawn and is counted in the manifest warnings.
- **Prefab roads** (junctions, exits, roundabouts) become lines from the placed prefab's shape ([Placement](../crates/scs-world/README.md#placement)). Each piece takes the class of the road hanging on the prefab's node nearest to it (the widest, where several do), so that a prefab is as wide as the roads it joins. Class `junction` is left for a prefab with no road at any of its nodes.
- **Gates.** Some prefabs show no road on the game's map, only an area: the gates of borders and toll stations, some petrol stations and depots. The roads would end on both sides of them. Such a prefab gets a straight line between two of its nodes where a drawn road ends at each, a navigation curve leads from the one to the other, and the line keeps within about 25 degrees of the direction of both nodes; so a way that bends across a yard is not drawn. A road ends at a node when it hangs on it or on another node within 1 m, since some gates lie over roads without sharing their nodes. Where a drawn road links the two places already, nothing is added.
- **Hidden.** What the game flags as hidden (not shown on its map) gets class `hidden`, and no tile carries it. It still counts for the land the roads imply and for the route graph. Hidden prefabs add no filled areas. What is also secret is not `hidden` but a secret road.
- **Secret.** A road or prefab road with the game's secret flag carries `secret` = `1` and is never chained to a non-secret line. The style draws it dashed in its own `secret-roads-*` layers, which an Android setting shows or hides.
- **Prefab areas.** Each visible prefab's filled outline becomes a `prefabs` polygon with the color of the prefab's flags (bit 1 `light`, bit 2 `dark`, bit 3 `green`, else `other`). The flags are those of the game's own [SCS Blender Tools](https://github.com/SCSSoftware/BlenderTools): light for areas one can drive or walk into, dark for buildings, green for grass and what is closed off.
- **Map areas** (rest-area ground, car parks, green spaces) are added to the same layer. Hidden areas, areas whose flags match the mask `0x1000_0010` (the secret flag; ASSUMPTION: from another project's reading), navigation colors 4 to 8 and areas with a missing node are left out.
- **Levels.** A road that passes over another carries `level` `1`, `2` over a road of level 1, and `3` over one of level 2. The style draws the levels over the ground one after the other. The distances below are constants in `build/levels.rs`.
  - Where two pieces of items that share no node cross on the map and their heights there differ by at least 4 m, the higher one is over the lower one. In the base game 4,318 of 4,321 crossings of unconnected visible roads differ by 4 m or more, mostly 6 to 12 m.
  - A level goes on along the road past the crossing, over every branch, so that it does not begin or end in the middle of an interchange. Roads side by side at one height get the same level. Where three levels are not enough, or two roads pass over each other in turns, the lower road gives way near the crossing.
  - A road with a level is cut where it turns back on itself (a prefab's fork), so each branch ends flat instead of in a round tip.
- **Shades.** Near a crossing the road below sinks away and the one above stands out, by color alone. The `fades` layer holds those stretches with their `rise`: 16 where the road passes over another, -16 where it passes under one, fading to 0 along the road, over every branch. A road that is over one and under another near by goes evenly from the one to the other; roads side by side are evened out.
  - A road on the ground has round ends and a shade has flat ones, so from zoom 14 the style draws the shades of the ground once more with round ends, under the flat ones (`fades-ends-*`). Without them the tip of a shaded road would keep the road's own color.
  - The style draws a shade over its own road without a casing, so the road and its casing stay one unbroken line under it. A shade also covers a little past the end of a level, with `rise` `0` if need be: there the casing of one carriageway would else run over the one beside it.
  - A drawn piece of road is short before chaining (`PIECE_MAX_M`), since a level or a shade changes only between pieces.
- **Chaining.** Pieces of one class, secret state and level that meet end to start are joined into polylines before tiling, where exactly two runs of that kind end. Simplification can thin a polyline but not pieces of two points: in the base game a zoom 8 view went from 204,000 road lines to 13,000. Below zoom 12 roads are chained without their level, so that a bridge does not cut them.

### Buildings

A building footprint is the bounding box of its model (from the `.pmg` header), scaled and turned to the model node's facing, with `height` in whole meters. Models are taken from `.base` and `.aux` sectors (most buildings are only in `.aux`); the model definition must be a building (path under `model/building/` or a panorama path containing `building`). Models under 1 m tall (fences, walls) are dropped. So is a building that covers a drawn road (its footprint comes within 4 m of the middle of the road) whose height there differs from that of the building's node by 4 m or more: it stands over a tunnel or under a bridge, and since the map has every building on the ground, it would stand on the road. A building at the height of the road, such as a gatehouse or a car wash, stays. The tiler carries buildings from zoom 12 (`BUILDINGS_MIN_ZOOM`).

### Ferry and train lines (`routes`)

One line per pair of terminals (the connection with intermediate points is preferred, else the one starting at the smaller token). Ports come from the ferry definitions; positions from the ferry items (the node position when the node exists). A connection with intermediate points is a smooth curve through them using the direction given at each. Attributes: `kind` (`ferry` or `train`), `name` (the two terminal names sorted and joined with ` – `; may be empty). A terminal is named like a city: the English text of `ferry_name_localized`, else `ferry_name`.

### Facilities and icons (`pois`)

Facilities come from inside placed prefabs (spawn points and trigger points) and from map overlay and trigger items. Kinds: `gas`, `service`, `weigh`, `dealer`, `garage`, `recruitment`, `parking` (a place to park and sleep), `landmark`, `bus`, `viewpoint`. Rules:

- Hidden prefabs give none. Two of one kind within 25 m count as one (a station has several pumps).
- First zoom: 11 for `gas`, `parking`, `landmark`, `bus`, `viewpoint`; 10 for the rarer `service`, `weigh`, `dealer`, `garage`, `recruitment`.
- `name` is set only where the game provides one, from its English localization: the brand of a dealer (taken from the prefab path), the name of a landmark or viewpoint (from the game's photo album definitions). A missing name leaves the icon without a label, never without the icon.
- Each kind's icon is the game's own picture, stored in the package as `facility-<kind>` (PNG). The game's icons are signed-distance-field textures; the builder samples the four distance channels between texels, turns them into coverage and adds them up with the material's shape colors, at four times the stored size.

### Logos, shields, traffic icons (`logos`)

One point per company site, road overlay item or terminal, from zoom 12 (traffic lights from 13); the `logo` attribute names a picture in the package:

| Picture name | Source |
|---|---|
| `<company unit name>` | The company's small logo: the texture its material names (`material/ui/company/small/<name>.mat`), with `<name>.tobj` as fallback. A company whose logo cannot be read is counted and listed (a few names) in the warnings. |
| `road-<token>` | Road shield, toll, border or weigh overlay picture (`material/ui/map/road/road_<token>.mat`); also the ferry terminal (`road-port_overlay`) and train terminal (`road-train_ico`) pictures, placed at the terminal node. The few that are distance fields (toll, border, weigh station, quarry, the terminals) are drawn out like the facility icons. A hyphen never occurs in a company name, so names cannot collide. |
| `traffic-roadwork`, `traffic-railcrossing`, `traffic-light`, `speed-camera` | Drawn by `map-build` itself (the game has no map icon for them); road works are prefabs whose path holds `/roadwork/`, level crossings are `rail<N>_x_road` prefabs; hidden prefabs excluded. A traffic light is one point per crossing, at the middle of the places where its traffic waits; prefabs with lights within 40 m are one crossing (see [Traffic lights](../crates/scs-map/README.md#traffic-lights)). The picture shows all three lamps because the state is not known. A speed camera is a sign or model that fines the driver, not one that warns of it ([Speed cameras](../crates/scs-map/README.md#speed-cameras)); those within 40 m, as one for each direction, are one point where the first stands. |

**One size.** The game's pictures are of 32 to 128 pixels and fill them more or less, and those drawn by `map-build` are different again. Each is cut to what is seen of it and scaled to cover the area of a square of 64 pixels (`standard_png`), at most 2.2 sides wide and 1.25 high. The styles draw every picture at the same scale, so a road number, a logo, a gas station and a traffic light look equally large.

All pictures are PNG, stored in the package after the tile data (index in the metadata key `cabpilot_images`, offsets counted from the end of the tile data). The Android app and the desktop preview load at most 4,000 pictures of at most 256 KiB each. A logo path that leaves the logo folder or holds characters outside `a-z A-Z 0-9 _ - . /` is rejected.

**Pictures of mods.** Every picture read from the game (facility icons, logos, shields) is a texture inside a game archive or, as mods have them, a plain `.tobj` file that names a DDS file in the mounted archives. Read from DDS files are BC1, BC2, BC3 and BC7 blocks and plain pixels of four bytes, the largest mip level only, up to a million pixels (`map_tiles::decode_dds`). A material names its texture as `source : "x.tobj"` or, in the older form, as `texture : "x.tobj"`. A picture that cannot be read is looked for again without the last mod that had a part in it, so the logo under it, in the end the game's own, is drawn. This also covers textures packed into an archive in a form that is not read (multiple mip levels, block-compressed). Only a picture that no archive has in a readable form is counted as missing.

### Places (`places`)

One point per city at the mean of its city items, with its rank by population ([ranks and first zooms](protocol/map-package.md#layers)). `name` is the English text of the definition's `city_name_localized` key, else `city_name`; the route graph names the city the same way, so a search for `Copenhagen` finds it. Countries are places of rank `0`, with the position of the country definition and named in the same way: the English text of `name_localized`, else the English name by its `iso_country_code`, else `name` (which is in the language of the country). Map mods often name a text they do not bring (`@@Kazakhstan@@`). The code is not used when two countries share it, since mods give the code of a country to its islands and to places they make up. The one with the most roads comes first in a tile, as a renderer finds room for the names in that order. A country is named only if a road is in it (by the country id of the road's nodes) or within 5 km of its label: a map also defines countries it has nothing in (ProMods has China, the base game a hidden winter land). Cities with no definition are left out and counted. Where the map goes on to [the rest of the world](#the-rest-of-the-world) the game's countries begin at zoom 5; the countries the game does not have are not named.

### Maps apart from the world

The game can load further maps with a module: `map/<module>.external.sii` names their folders (`external_map_data`, `map_root_path`). In the base game of ETS2 that is `map/event2023`, the Winterland of the yearly event: 331 roads round (-160000, 124000), past the southwest corner of the world, which the player gets to by a gate and not by road.

- Their sectors are read like the module's and join them, so their roads, buildings, companies and cities are drawn, found and routed on in the same package, also outside the time of the event. No road or ferry leads there, so there is no route from the rest of the map.
- One that cannot be read is left out and the build goes on.
- They say nothing of how the world lies: their roads are not compared with the game's picture and do not widen `home`. Their land is derived from their roads and laid over the sea as an island.
- They get no country name; their city has the same one.

## Land, coast and elevation

The game has neither a coast line nor a height map. It has roads, a world picture under its own map screen, ground surfaces near the roads, and heights on the nodes that roads and prefabs hang on.

### Where the land comes from

`--coast auto` (the default and what the desktop uses) tries the picture, then falls back to the roads. `background` is an error if the picture cannot be used; `roads` never reads it.

**1. The picture under the game's map (preferred).** The game draws a world picture behind its map: land in one color, sea in another, made for that map by whoever made the map (the game, a map mod, a background mod). It is the one coast that is right for any map the game can draw, including maps that are not Earth.

- **Source and placement.** The files, their formats and the definitions that place them are in [map-build](../crates/map-build/README.md#the-picture-under-the-game-map). The last mount that has a file wins. A picture placed in editor coordinates (Grand Utopia) keeps its declared placement; a geographic one can be moved by up to 4000 m to where most road points lie on land: the smallest move within 0.1 percent of the best share. ETS2 needs none, in the base game and with ProMods under a background mod (98.3 percent of the road points on land), since the picture is sized by the scale of the map as the game does. ASSUMPTION: the same holds in ATS; it was not built with this scale.
- **Land and sea.** The color of pixel (0, 0) is the sea, and a pixel further than six units per channel from it is land. For editor-scale images, where that corner can be land, the builder looks for a color most of the border shares, and rejects the picture if there is none. Ponds under 64 pixels are painting specks and are filled; real lakes stay as holes. ATS draws the borders of the states in the color of its sea, 4 pixels wide: sea that no square of 7 pixels fits in, and that reaches over a 32nd of the picture or more, is such a line and becomes land (`drawn_lines.rs`). Narrow sea in the pictures of ETS2, ProMods, Grand Utopia and a background mod reaches over a fiftieth at most and stays.
- **Acceptance.** At least 90 percent of the road points must lie on the picture's land after everything below is fitted; otherwise the roads are used. This also refuses a picture whose placement units are not what the code assumes.
- **Land of the build.** All of the picture's land, also far beyond the roads, on a grid of 62.5 m where it fits within 40 million cells. The package extent grows to hold it (about 276 km a side for the base game with 11 DLC maps, against 212 km for roads only). A picture too large for that grid, such as one of the whole world, is used up to 50 km from the roads; past that its land is drawn in cells of 250 m or larger, in place of [the real world's](#the-rest-of-the-world).
- **Roads at the coast.** Geographic pictures get land in the 250 m cells of the roads within 250 m of their land, to account for alignment errors. A road farther out leaves the sea under it, because it is a bridge or a tunnel: with the Scandinavia map the Great Belt and the Øresund stay open (the Little Belt is narrower than a cell and closes). Editor-scale pictures keep water under bridges.
- **Towns at sea.** A map may put a town farther off the picture's coast than that (Nuuk and Alat in ProMods Europe). Buildings and paved or green areas tell a town from a bridge: where enough of them stand together within 500 m of a road, the ground becomes land and small gaps to the coast are closed (`Built` in `land.rs`). It grows from the coast outward and never cuts the sea in two, so a town on a strait or a gulf does not close it. A town with no coast near becomes an island; a pier or a camp stays over water.
- **Landmasses at another scale.** The picture has one scale (about 1:19) but the game draws Britain's roads at about 1:15, so some road networks get a placement of their own after the global one. Pictures over 120 million pixels are not fitted.
  - *Which:* networks are roads that run into each other; the largest is the mainland. A smaller one of at least 400 lines and 200 road points is fitted when fewer than 97 percent of its points are on land and no larger network is mostly on the same piece of land.
  - *How:* a scale (0.95 to 1.45), a turn (within 3 degrees) and a move (within 15 km) that bring the road points nearest to land, with no more scale than they need. Of several coasts that would hold the roads the nearest is taken. A placement is kept only if it puts at least 5 more of every 100 road points on land and at least 90 percent in all.
  - *What moves:* the piece of land the network is on, and the pieces nearest to it that no other network owns (Ireland, Hebrides, Orkneys).
  - *What never moves:* a piece of land with at least 8 of the mainland's sampled road points on it, whichever small network is nearest. Without this rule a 426-road fragment at the Great Belt bridge took Zealand 4.5 km to the west and left Copenhagen in the sea. Nor does land that the picture's edge cuts off.
  - The build prints each landmass moved with its scale and the share of its roads on land before and after.

**2. Road-derived land (fallback).** Used when there is no readable picture or the roads do not sit on it.

- Every road and prefab road line is marked on a grid of 250 m cells and grown by 750 m, gaps narrower than 3 km are closed, and every empty region that the outside of the map cannot reach is land (a lake, a forest with no road). A strait or gulf connected to the outside stays sea.
- The sea is kept open along every ferry line, so that a narrow strait with roads on both sides (the Channel, about 4 km wide in the game) and a gulf only ferries reach (the Baltic) stay sea.
- Limits: the coast is the outermost road plus about 750 m, so it is rough to a kilometer or two; a long coast stretch with no road is inferred; where the map ends the land ends in a straight line that the coast layer draws like a shore; a strait narrower than about 3 km (the Bosphorus) is closed; lakes are land.

### The rest of the world

The game's picture ends somewhere (in the base game at North Africa and western Russia). Where that picture shows the real world, the land goes on past it to the whole world, from [Natural Earth](https://www.naturalearthdata.com/) at 1:50 million: land, lakes and [borders](#borders-borders), 150 KB in the program (`crates/map-tiles/data/world.bin`, made by [`world-data`](../tools/world-data/README.md)). There are no roads, cities, heights or names out there, and borders only near the roads of the map.

- **When.** All of these hold; otherwise the build prints the reason and the map ends as the picture does:
  - the land comes from the picture, the picture is not one in editor coordinates, and there is no `--bounds`;
  - `def/climate.sii` says `map_projection: lambert_conic` and gives its numbers;
  - the picture is used whole ([Land of the build](#where-the-land-comes-from)): a larger one has its own land there;
  - at least 90 percent of the picture is land or sea as the real world is there, compared every 1000 m. Measured: 95.3 percent in the base game of ETS2, 97.7 in ATS with a background map mod.
- **The part that counts.** A picture can be larger than what is painted on it (the ATS background map's land ends in a straight line across South America, with sea past it). Each side is moved in to where the most cells agree, but never nearer than 10 km to the roads. That part is the package's [`home`](protocol/map-package.md#manifest), which the apps show first. A map with a [map apart](#maps-apart-from-the-world) always has one: without a world past it, the box round its own land.
- **Projection.** The game places the real world with a Lambert conformal conic projection: two standard parallels, an origin, an offset and degrees per game meter, all in `climate.sii` (the keys are spelled `standard_paralel_1` and `_2`; `map_offset` is x, then z, although the comment beside it says the opposite). A cone cannot show the whole world: the far south grows without end and there is a cut opposite the origin. So the game's own projection holds near the origin and turns smoothly into the Lambert azimuthal equal-area projection about the same point, which shows the whole world as one disk, about 1,340 km of game wide. The turn starts 40 degrees of arc from the origin and is complete at 60, sooner toward the cut and the pole (`crates/map-tiles/src/world.rs`). Far continents have the right area and are bent toward the rim.
- **Where the two coasts meet.** Over the last 8 km inside the edge of the picture's part, the coast is a mix of both (their distances to the coast, weighted), so it has no step.
- **Two grids.** The picture's land keeps its fine grid; the world has one of 250 m cells. The tiles take the picture's land in a box one sector inside its grid and the world's outside it. A coast is cut at that box and is two open lines there; the fine and the coarse line can be up to a cell apart.
- **Country names** are only those the game's map has ([Places](#places-places)); every other country is bare land.

### Coast layer

The land grid is read as a field of coverage (0 to 1) at the corners of a coarser spacing, and the coast is where coverage crosses one half; marching squares turn it into curves (not steps) and into one convex piece of land per cell the coast crosses. The spacing per zoom is at most half the elevation cell, but never finer than the grid itself:

| Zoom | Land field spacing |
|---|---|
| up to 7 | 1000 m |
| 8 | 500 m |
| 9 | 250 m |
| 10 | 125 m |
| 11 to 14 | 62.5 m (with the picture); road-derived land and the rest of the world stay at their 250 m cells |

From zoom 11, where a cell is more than a pixel or two, the coverage is smoothed first (`LandField::smooth`), or the coast would show the steps of the grid at every turn:

- Each corner takes a weighted mean of those round it. The coast, the flat land and the banks at river mouths all come from the smoothed field, so they still meet.
- Land or water that is narrow (a river of the picture, a small lake or island, a spit) is smoothed less, or it would shrink to a line. The tip of a cape or a bay does not count as narrow.
- No island goes and no strait closes: a corner changes sides only where that joins and parts nothing.
- In the base game with DLC 0.058 percent of the points of roads lie in the sea with it and 0.055 without in ETS2, 0.004 either way in ATS. It makes a package about 13 percent larger.

The `coast` layer holds closed rings as line features with no attributes, simplified for the zoom, at every zoom. The coast of the world is cut into open lines where it meets that of the picture, and the coast is open at river mouths, where the lines of the banks join it ([Water on the land](#water-on-the-land-water)). The style draws it over the elevation bands.

### Borders (`borders`)

The picture under the game's map has the borders of the countries drawn on it, in ETS2 and in the map and background mods looked at. CabPilot follows those lines (`drawn_borders.rs` in `map-tiles`), so the borders are where the player sees them in the game, and then moves them a little to agree with the roads (`borders.rs`). A picture without them gets those of the real world, from Natural Earth like [the rest of the world](#the-rest-of-the-world), put on the game's plane by the same projection.

- **Reading the picture.** What has the color most of the land has is land, and so is what has another one that covers it broadly (at least 1 percent of the land, and a fifth of that 5 pixels from any other color), as the deserts of some pictures. The rest of the land is lines. The lines part the land into pieces. A piece that is nowhere broader than 4 pixels is a part of the line, as where the outline of a coast fades into the sea. Every node of a map carries the id of its country, and the definition of most countries has an ISO code (`iso_country_code`: `deu`, or `usnv` for a state of the USA), so a piece is the country most nodes on it are in, 30 at least. The lines are given to the pieces on both sides, in cells of about 60 m, and the border is where two countries meet. Dashed lines part nothing.
- **Where the picture has a country elsewhere.** A country with less than 88 percent of its nodes on its own land (or at sea within 500 m of it) is drawn at another scale or place than its roads, as Britain in the base game. It gets its real borders.
- **Where the picture does not divide two countries**, such as Serbia and Kosovo, only the border between them is the real one. Of the lines round both, each piece is the border of the one with the nearest node.
- **No picture with borders** (that of ATS has those of the states in the color of its sea), or fewer than half of the countries on their own land: all borders are the real ones.
- **Straits.** The outlines of two coasts touch in a narrow strait, and an island with no roads says not whose it is. Such a line is left out if it is shorter than 15 km and no real border is within 5 km of its middle.
- **When.** Only where at least 90 percent of the picture is land or sea as in the real world, near the center of the projection if not everywhere: farther out the real world is bent and the picture is not. There the real borders are left out too. A map of another world (Grand Utopia), one with editor coordinates and a build with `--bounds` get none.
- **Which.** Borders between countries, and between the states of the USA and the provinces of Canada, that have a road of one of the two within 10 to 20 km of game. ETS2 has those of countries only, since its countries have no states. Of the real ones, lines that Natural Earth marks as disputed, indefinite or a line of control are left out (Crimea, a part of Kashmir); the border of Kosovo is not marked so and is drawn. A country of a mod without an ISO code has only the borders its neighbors give it.
- **Why they are moved.** The game lays its roads by hand. A road passes the border a median of 0.5 km of game from the real line in ETS2 and 0.3 km in ATS (90 percent within 1.3 and 0.9 km), which shows from zoom 10 on.
- **How they are moved.** Two things pull a line: a road that goes from one country to the next pulls it to where it does, and a road that lies in one country but beyond its line pulls it 100 m past itself. Nothing pulls farther than 3 km. Each point moves by the mean of the pulls, a nearer one counting more, and what they say fades over about 4 km, so away from the roads the lines stay as they were.
- **No folds.** Two pulls that differ by more than half of the distance between them would fold the line; the later one is dropped. The passing roads are heard first.
- **Result.** Share of the roads on the wrong side of a border of their country, which the build prints: 0.95 percent with the lines of the picture and 0.21 with the moved ones in the base game of ETS2 with its map DLCs, 1.36 and 0.51 with ProMods, RusMap and a background mod, 1.21 and 0.33 with more map mods and a background mod of the whole world in several colors. With the real lines it is 4.0 and 0.9 in the base game of ETS2, 3.1 and 0.7 in ATS.

### Water on the land (`water`)

Rivers, lakes and canals are the ground surfaces of the sectors with a water material ([format](../crates/scs-map/README.md#ground-and-water)), so they fit the bridges and banks a driver sees. The shape of the coast is that of the land above. The water moves it only beside its sheets, as told below.

- **Where there is any.** The game models water only near its roads (half of the surfaces are within 20 m of one, 99 percent within 450 m). A river is therefore drawn in pieces where roads come near it.
- **At sea.** A surface with less than half of its area on the land is left out, and so is each quad with none. A quad on the coast is kept whole: past the coast it has the color of the sea.
- **Under the ground** (`relief.rs`). The game lays water in sheets that go on under the ground beside them. So the ground over the water is read too: strips, patches and the ground beside the roads, with their heights. The highest ground in each 3 m cell is compared with the level of the water, and only water above it is drawn. It is read in the pass that also gives the [heights](#elevation-bands-contours).
  - *Limits:* 2 million blocks of 192 m with water and 200,000 with ground over it, so that a damaged file cannot fill the memory. Past them no ground is known, and water is drawn over the roads. The build prints both counts, and says so when a limit is reached. ETS2 has 73 and 42 thousand; with ProMods, its add-ons and a background mod of the whole world 152 and 79 thousand.
- **High above the ground** (`water.rs`). Map mods leave sheets of water behind that hang at a slant over dry land, one in the whole load order looked at: over El Tor, 92 m up. A broad sheet is left out if it falls by 10 m or more and most of the road points under it are in the open more than 50 m below. In the open means that the ground is at the height of the road; over a tunnel it is higher. Level sheets stay however high they are: real water is up to 48 m above roads that are out of sight. None is left out in ETS2 with its DLC.
- **Where no ground is known** (`water.rs`, `flood.rs`). Far from the roads there is often none, and the ground of prefabs is not read. There a surface is drawn unless something says that it is partly under the ground: buildings stand on it, or it is a broad sheet that crosses the coast or has points of a road at about its level; a road higher up is a bridge. In such a doubtful surface the water goes on from where it is certain until it comes to ground above it: towards the sea however far that is, elsewhere up to 500 m, and over what is then left with water and ground on all sides, such as the middle of a lake. A sheet that ends at most 300 m short of the sea counts as going to it. The water of a sheet goes on in those beside it. Reason: the shore of a harbor or a fjord is known, since the player drives along it, and what lies behind that shore is dry. It does not go through a gap in the known ground narrower than about 20 m, and keeps 45 m from buildings and 21 m from roads on the ground. The sea of the picture counts as certain only if some of the surface itself is, or a sheet would reach inland from the coast. A sheet that nothing speaks against is drawn up to its edge, but not behind the ground on its shore: the sheet of a lake is a square that goes on under the land.
- **Ways out for ferries** (`ferries.rs`). The game has water only as far as one sees it from the road, so land can lie between a harbor and the sea. From each ferry terminal the easiest way to the sea of the drawn coast is looked for, or to the other terminal if the line is short, and a channel up to 240 m wide is opened along it.
  - *The way* is at most 1 km beside the line of the ferry and within the first 4 km of it. Water that is there costs least, then low ground; height, distance from the line and roads cost more. Hills 20 m above the water and buildings are not crossed.
  - *Its width* follows the ground: 45 m to each side are always water, and the rest as in a doubtful surface.
  - *This water is made up*, and the line of the ferry stays that of the game, so it may still cross a headland beside the channel.
  - *Measured* in ETS2: of 136 ends of ferry lines 124 reach the sea and 7 the other bank. The other 5, at Ålesund, Argostoli and Lixouri, have hills or buildings in the way or no sea near the line. No more buildings are in water than without the channels.
- **Far from the roads** (`far_water.rs`). A map mod can lay the sea in sheets of many kilometers, past the far shore of a gulf or behind a town on the coast. Nobody sees them there, and the map of the game has land. So where a sheet that is open to the sea goes on over the land of the picture, the land stays from 1 km from the nearest road on, and behind a road from 300 m on. Behind means farther from the sea than the road is.
  - *What stays water:* the way from the water before a road to the sea, lakes, water less than 190 m wide, and what ends for the most part at known ground or at other water, as the head of a bay.
  - *A pool left over* between the road and the cut goes too, if a fifth of its rim or more is the cut.
- **Between the sheets of the sea** (`headlands.rs`). The game lays the sea in sheets only where one sees it from a road, and the coast of the picture can be a kilometer farther out. Between two sheets its land would stand out into the sea with straight sides. Such land becomes water where it is less than about 2 km wide between the sheets, and the corners of wider land beside a sheet are cut.
  - *Which sheets:* those open to the sea and at least 190 m wide. A river or a lake opens nothing.
  - *What stays:* land within 96 m of a road, a building or ground more than 1 m above the sea; and what is as narrow on the picture itself (a cape, a spit, an island), with the land that joins it to the rest.
  - *Measured:* 9 square kilometers in ETS2 with its map DLCs, 41 with ProMods, RusMap and a background mod. ASSUMPTION: it fits ATS as well; that was not measured.
- **Cut off by a sheet** (`cut_off.rs`). A sheet beside a road can be narrower than the land of the picture there. What is left between it and the sea would be an island with a straight side, or hang on the coast by a thread. Such a piece of up to 5 square kilometers becomes water, with necks narrower than about 140 m.
  - *Which pieces:* those that the picture joins to the rest of the land and the game has nothing on, with a third of their shore or more at sheets. Islands of the picture stay. A cape of the picture on such a piece goes with it (north of Shalateen on a map mod).
- **Tidy coast** (`flood.rs`). The coast of the picture is rough, so land that is nowhere in the game can stay between the water and the sea. Strips up to 60 m wide and pieces cut off from the rest, up to 1 square kilometer, become water. So do strips up to 300 m wide that are sea on the picture and became land only for a [town](#where-the-land-comes-from) near them. Ground known to be above the sea, buildings and roads on the ground keep the land they are on. The water then goes 24 m past the coast, so that no line of it stays between the two.
- **One shape.** The quads go into one mask of 3 m cells, in which narrow gaps are closed, so strips that meet become one river. A gap with higher ground in it, such as a dike, stays. Its outlines are the shapes, with islands as holes. Water under 150 square meters and islands under 500 are left out.
  - The mask stores each 64-cell row as a single word. When growing or shrinking a block, the builder looks up the block and its eight neighbors once for all 64 rows. When tracing outlines, it skips cells surrounded by water within the block and checks cells on the rim against neighboring blocks.
- **Smooth banks** (`shore.rs`). The game's lakes are often squares whose corners lie hidden under the ground, and its rivers have steps where strips meet. Each outline is smoothed by a share of the mean width of the water: a square lake becomes round at its corners, a stream keeps its shape. Past the coast (the smoothed one) nothing is smoothed, or a river would end short of the sea.
- **Lines.** From zoom 9 the banks of water at least 4 pixels wide are lines of the [coast layer](#coast-layer), and the coast is left out where it would cross a river mouth.
- **In a tile.** Water or an island smaller than 32 square tile units (half a pixel) is left out of that zoom.
- **Measured**: 14,101 surfaces drawn as 5,888 shapes, 754 left out at sea and 1,684 under the ground in ETS2 with its DLC; 11,853 as 5,004, 58 and 714 in ATS with ProMods Canada. The share of the buildings in water stays small although water goes on over places without known ground: 0.23 percent instead of 0.22 in ETS2, 0.09 instead of 0.08 in ATS.

### Elevation bands (`contours`)

- **Heights** are those of the ground itself: the strips beside the roads, the terrain patches and the ground of the sectors ([format](../crates/scs-map/README.md#ground-and-water)), the highest in the middle of each 12 m cell, of which the bands take one every 50 m (`heights.rs`). The sheets of water count as ground, so a lake lies at its level. Where no ground is known the nodes of roads (both ends) and of prefabs count, hidden ones too. Heights from -500 m up to but not including 5000 m are taken; others are placeholders. Game heights are squeezed: 1 percent of the ground of ETS2 is above 187 m, and the highest is 545 m.
- **Hidden ground** is left out (`Heights::drop_sunk`), or it would be a dark pit in the shading and low country in the colors. Where two sheets of terrain overlap, one goes down out of sight under the other, often by hundreds of meters.
  - *How it is told from a valley:* it ends at a cliff, up to the ground that hides it. From the foot of each cliff the ground is followed as long as it rises, to near the top of the cliff, and all of that goes. The floor of a valley does not rise from the foot of its walls, so it stays.
  - *Where nothing lies on top* there is no cliff. There it is followed up from the bottom of a deep pit or from where it falls off to an edge with no ground beyond, lower than 20 m below the sea and with no road near by about as low (an open mine is real), to a little below the sea or the ground beside it, whichever is higher.
  - *Measured:* 1.6 percent of the ground goes in ETS2 and 0.9 in ATS. Of the deepest gorges and basins the floors stay, and some pieces of their walls go, where the estimate between the floor and the rim takes their place.
- **How far the ground goes.** The game models it along its roads: in ETS2 86 percent of the cells within 200 m of a road have ground, 54 percent from 200 to 500 m, 23 percent from there to 1 km and 9 percent from there to 2 km.
- **Between them** the height is an estimate. The heights are averaged per grid cell. A cell without any takes the mean of the grid of twice the cell, or four times and so on, whichever is the finest that has one, evened out with its neighbors. The surface between the corners of the grid is cut at the band limits. Pieces are clipped to the land, so bands end exactly on the coast.
- **Made-up hills** (`map-tiles/src/hills.rs`) are added to the estimate, which alone is a blur beside the last known slope of a mountain range. They are noise, shaped as ridges with valleys between them, and stand for no real place.
  - *How high:* by how uneven the known ground is there, the standard deviation of its heights within some 2.5 km, spread to where none is known. So mountains go on as mountains, and plains stay nearly plain. They lie a little above the estimate, because the roads it comes from keep to the valleys.
  - *Where:* only on cells without a point. They begin at the edge of the known ground and have their full height 700 m from it, so there is no step, and they fade with the estimate far from everything.
  - *Size:* ridges 3 km apart, and five sizes more, each about half of the one before. A grid leaves out those smaller than two of its cells.
  - The same place always gets the same hills, so the bands and the shading agree at every zoom.
- **Far from everything** (land the picture draws far beyond the roads) heights count up to 12 km away and fade to level ground (0) over the half of that nearest the limit; past it the ground is level. Reason: past the roads there is nothing to tell plains from mountains; Africa or Russia are one plain, and so is the rest of the world, whose land is flat pieces of `elevation` `0` at every zoom.
- **Band height** 10 m. `elevation` is the lower limit in meters, written as a string. In both games half of the ground of the zoom 11 tiles with roads lies below 20 to 30 m and 90 percent below 80 to 90 m, so the styles have most of their colors there. Bands of 25 m show as steps from zoom 11 on; those of 10 m make the package larger, by 20 percent for ETS2 and 17 for ATS (measured without the made-up hills).
- **Zooms.** Every zoom has bands. The cells are about three pixels up to zoom 11 ([sizes](protocol/map-package.md#layers)), and zoom 12 to 14 have the bands of zoom 11: finer ones would show little more and make the package larger. A map without any height has its land as flat pieces of `elevation` `0`, so that the style can draw the land apart from the sea, which is the background.
- **Joined pieces.** The pieces of a band are joined within blocks of 16 cells, and where a line between two bands crosses the diagonal of a cell its corner is left out. A polygon has no holes: a block with a hilltop or a hollow in a band is made in quarters.
- **One pass.** The ground is read once, for the heights and for [what covers the water](#water-on-the-land-water), many sectors at a time: about 5 s for ETS2, beside the coast and the route graph.
- **Limit:** hills away from the roads are made up. A mountain that no road comes near is not where it is in the real world, and may be missing.

### Heights for the shading

A renderer that has the heights themselves can light the slopes. They are in the package as [raster tiles of their own](protocol/map-package.md#heights) (`map-tiles/src/heights.rs`), and the Android styles draw them as a `hillshade` layer over the bands.

- **Heights** are the points, the estimate and the made-up hills of the [bands](#elevation-bands-contours), one height for each pixel, in steps of 0.1 m.
- **Zooms** 6 to 10 over the whole map, tiles of 512 pixels. A pixel is 76 m at zoom 10. A map too large for a grid of 40 million cells starts at a coarser zoom.
- **Two more zooms where the ground is known**, with pixels of 38 m and 19 m, from all the 12 m cells of the ground. Between those points the heights are those of the zoom before, with the smaller ridges of the made-up hills that fit the pixels. A tile without such a point is left out, and the renderer enlarges the one above it. Reason: away from the roads the ground is an estimate, and smaller pixels would add size and no shape. Pixels of 10 m show the edges of roads and blocks of houses rather than the shape of the land.
- **Small shapes brought out.** In these two zooms a height is `h + 0.5 x (h - m)`, where `m` is the mean round it, weighted by a bell of 80 m. An even slope stays as it is, and a bank or a ridge stands half as high again over its surroundings. The made-up hills are added after that and stay as they are, or they would change where a tile of these zooms ends. So these heights are for shading, not for reading a height from.
- **Edges of the tiles.** The two pixels at an edge get one height, and those behind them lie as far above it as below it, so the slope is the same on both sides. Reason: MapLibre Native works out and blends the slopes of each tile without the ones beside it, and where the slope changes at an edge it draws a straight line.
- **The sea** has the heights of the coast nearest it, fading to 0 over 12 km, and points in it are left out. Reason: an estimate from the hills behind a coast would go on into the sea, and make the coast itself look like a slope.
- **The sea stays plain.** The renderer shades the sea as it does the land, so a package with heights has the sea as polygons too, in the [`water` layer](protocol/map-package.md#layers), which the styles draw over the shading. They are what the land leaves of the coast field (`sea_pieces` in `map-tiles/src/contour.rs`), so they meet the land at the coast with no gap. They make the package about 3 percent larger. The sea outside the game's part has no heights and is only the background.
- **No hills out at sea.** In the two finer zooms the made-up hills end some 8 to 16 pixels off the coast. Reason: the sea is drawn over them, and uneven ground takes much room (12 MB for ETS2).
- **Packed without loss.** The tiles are lossless WebP from an encoder of our own (`map-tiles/src/webp.rs`), 30 percent smaller than as PNG. The upper bytes of a height hardly change from pixel to pixel; blocks where they do not change at all share a set of codes that spends no bits on them. The encoder of the `image-webp` crate has one set of codes for a tile and saves 3 percent.
- **Size and time:** 48.5 MB for ETS2 and 40.4 MB for ATS, 3 to 5 s of the build.

The desktop preview draws with the same styles, so it shows the shading too.

### Parts that can be left out

The desktop asks before each build what goes into the map, and passes what does not as `--without`. The package names it in its manifest ([`leftOut`](protocol/map-package.md#manifest)), and it is part of `mapId`. The size is that of the package of ETS2 without only that part; with all of them it is 133.3 MB, and with none 43.1 MB.

| Part | What is left out | Size without it |
|---|---|---|
| `shading` | the [heights for the shading](#heights-for-the-shading) | 80.1 MB |
| `water` | the [water on the land](#water-on-the-land-water); the sea and the lakes of the world outside the game stay, and so does the sea in the `water` layer of a map with shading | 131.0 MB |
| `elevation` | the [bands](#elevation-bands-contours): the land is flat pieces of `elevation` `0` | 104.6 MB |
| `buildings` | the `buildings` layer; buildings still count as land for the coast | 126.8 MB |

Roads, places, icons, ferry lines and the route graph are always there. The map is as up to date as any other: what was left out is the player's choice and no reason to build again.

## Projection (`cabpilot-mercator-v1`)

The builder fits the road lines, prefab areas and land into a square with a 64 m margin and rounds its span up to a multiple of 1024 m. The span need not be a power of two because the tiles use the global Web Mercator grid. The synthetic placement works for both real and fictional maps and leaves telemetry and routing in game units. See [the projection specification](protocol/map-package.md#projection-cabpilot-mercator-v1) for the formulas and bounds rules.

## Constraints that are rules

- Treat archives as untrusted input: read only the entries needed, cap sizes, refuse unreadable or unexpected files instead of guessing, parse in a killable child process.
- Never publish a map that failed the post-build checks or was built from inputs that changed during the build.
- The Android app draws only from the APK and the verified package; no network resource in a style.
- Game artwork exists only in the map file built on the player's own PC; never in the repository, APK or a release.
- Partial or uncertain data is left out and counted in the warnings, not drawn as if known.

## Known limitations and open items

| Item | State |
|---|---|
| Road widths and lanes | Not decoded. Only about 5.4 percent of roads state a width in their look; the rest use road-template models whose geometry is not read. Roads are drawn by class with widths set in the style. |
| Roundabouts and map mods | The [recorded marker alignment checks](testing.md#marker-alignment-tolerance) do not cover larger roundabouts or map mods. |
| Captured landmarks | Cannot be shown as captured: the map file holds no photo progress; all landmarks use the not-captured icon. |
| City labels | Six city items of three cities have no definition in the mounted archives (cause not found), so they get no label. Names are the English localization where the game has one (393 of 400 cities in the base game with its map DLCs), else the default `city_name`; other languages are not read. The label is at the mean of a city's items, which can be kilometers apart, so it can stand off the middle of the city. |
| Facilities | Whether the game shows every parking point is unverified; two close points are merged within 25 m, which may join two real ones. Truck-stop and hotel spawn points and bus-stop items are not drawn. |
| Hidden roads | Not in the tiles, so they cannot be shown; they are still in the route graph, where they cost more. |
| Coast | Road-derived coast is rough to a kilometer or two. A picture in a block format other than BC1, BC3 or BC7 falls back to it. Where the picture is used whole and does not show the real world, land stops at its edge and the coast runs along it. |
| Water | In pieces, near roads only. Far from the roads, where no ground is known, harbors and wide lakes with buildings or a shore road on their sheet end 500 m from the certain water, and a sheet with nothing built on it and no known ground may reach too far inland. Where a sheet ends far short of the coast of the picture, its straight edge is drawn as a shore, and the land past it stays (the coast by Galveston). Land between two sheets of the sea goes, real or not, if the game has nothing on it. A small island of the picture that touches the water of a sheet and has nothing on it is lost. |
| Rest of the world | Far continents are bent, because the game's map has to stay where its roads are. Its coast is rough to about 250 m of game (5 km of the real world). |
| Borders | In ETS2 up to 1 in 200 roads is on the wrong side of a border, in ATS 1 in 140. A line ends where the real coast is, which can be a little off the coast of the game. |
| Elevation | The ground of the game near the roads; elsewhere an estimate from it with made-up hills. |
| Packages | Only `.pmtiles` with `schemaVersion` 1 are listed or read. There is no migration: a map of another layer revision or route graph version shows as out of date and is built again. |
| Unpacked mods | Checked against synthetic folders only: no real unpacked map mod has been built or compared with a live load. ASSUMPTION: the game logs its mount as it does a sound pack's, and reads its names without regard to case. |
