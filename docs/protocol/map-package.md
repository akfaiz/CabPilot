# Map package

The file format the desktop builder writes, the companion server serves and the Android app hands to MapLibre Native. Nothing in a package or manifest holds a path of the user's machine.

A map is two files, published together:

- `<name>.pmtiles`: a PMTiles v3 archive holding gzip-compressed Mapbox Vector Tiles;
- `<name>.pmtiles.manifest.json`: the manifest, published **separately** so that it can carry the digest of the finished package.

A route graph, `<name>.pmtiles.cabroute`, sits beside them. It is not part of the map package and is never listed as a map (see [`../navigation.md`](../navigation.md)).

Both files are written as `.partial` and renamed when complete. A client must still check them.

Writer and reader: crate `map-tiles` (`pmtiles.rs`). Android reader: `PmtilesArchive` in the `core` module. How a package is built is in [`../map-pipeline.md`](../map-pipeline.md).

## Projection `cabpilot-mercator-v1`

For drawing only. Game space: x east, z south, meters; distances, routing, telemetry and heading stay there.

A square game extent `[originX, originX + span) x [originZ, originZ + span)` is placed on the Web Mercator plane (EPSG:3857 conventions, sphere radius `R = 6378137` m) so that its center is at longitude 0, latitude 0, **1 game meter = 1 Mercator meter**, north up:

```
cx = originX + span/2          cz = originZ + span/2
mx =   x - cx                  my = -(z - cz)               (Mercator meters)
lon = degrees(mx / R)          lat = degrees(2*atan(exp(my / R)) - pi/2)
```

Inverse: `mx = radians(lon) * R`, `my = R * ln(tan(pi/4 + radians(lat)/2))`, `x = mx + cx`, `z = cz - my`.

- Centered on the equator, the scale error of Mercator is about 1/cos(lat), about 0.02 % at the north and south edge of a 276 km map and 0.5 % at the edge of one that shows the whole world (1,286 km), so MapLibre's own scale bar is close to game meters. A real-world position is never implied: the numbers are synthetic.
- Bounds are half-open: a position outside the extent has no marker. It is never clamped to the edge.
- Tile addressing is standard Web Mercator XYZ. Tiles exist only at the zoom range in the manifest (computed, not measured: zoom 14 is about 2,446 m per tile at the equator, so the roughly 276 km extent of the base game with its DLC maps is about 113 tiles per side at its deepest level).
- Rust and Kotlin both pass the cases in [`fixtures/mercator.json`](fixtures/mercator.json): the center, extent corners and out-of-bounds points at zoom 6 and 14. The numbers come from a separate Python implementation of these formulas.
- **Bearing.** MapLibre bearing is degrees clockwise from north. The mapping from the game's heading to bearing is one rule, fixed by the heading fixture ([`fixtures/heading-convention.csv`](fixtures/heading-convention.csv)) and not re-derived on the Kotlin side.

## Package archive

A PMTiles v3 archive ([specification](https://github.com/protomaps/PMTiles/blob/main/spec/v3/spec.md)), in this order:

```
header (127 bytes) | root directory | metadata (JSON) | leaf directories | tile data | pictures | heights
```

- The header says: version 3, clustered, directories and metadata gzip, tiles gzip, tile type MVT, the zoom range, the bounds in 1e-7 degrees (synthetic longitude and latitude) and the center zoom. Tile ids are the format's own (Hilbert curve; the tiles of lower zooms first). Tiles are addressed by XYZ, with no flipped row.
- Tile data is clustered in the order of the ids and **identical tiles are stored once** (a run of neighbors with the same bytes is one directory entry). Each tile is a gzip-compressed MVT, extent **4096**. Empty tiles are absent. The root directory and the header fit in the first 16 KiB, with leaf directories if they do not.
- The metadata is a JSON object: the TileJSON keys `name`, `format` = `pbf`, `bounds` and `center` (synthetic longitude and latitude), `minzoom`, `maxzoom`, `type` = `baselayer`, `version`, `description`, and `vector_layers` (each layer's id and fields, as an array at the top level; every entry carries the package-wide minimum and maximum zoom, the per-layer first zoom is applied by the tiler).
- CabPilot keys: `schema_version` (1), `map_id`, `source_map_id`, `profile_id`, `profile_name`, `game`, `module`, `parser_version`, `layer_schema_revision`, `projection` (the manifest block, as an object), `capabilities` (an array).
- **Pictures.** Company logos, facility icons and road shields are PNG files stored by name after the tile data. The metadata key `cabpilot_images` maps each name to `[offset, length]`, the offset counted from the end of the tile data (`tile_data_offset + tile_data_length` in the header). A PMTiles reader that does not know them ignores the bytes. This is the one part of the file that is CabPilot's own convention. The pictures are the game's artwork and exist only in the map file the user builds on their own PC; the styles use them as symbols. A client that does not draw logos can ignore them, and a package without them simply has no logos.
- <a id="heights"></a>**Heights.** The heights of the ground, for shading slopes: a PMTiles v3 archive of its own, whole, after the pictures. The metadata key `cabpilot_heights` is `[offset, length]`, counted as for the pictures; a package without heights has no key. Its tiles are lossless WebP (8-bit RGB without alpha, 512 x 512 pixels, no tile compression), at most zoom 6 to 12, in the encoding map renderers call `mapbox`: meters = -10000 + 0.1 x (65536 R + 256 G + B). A tile that would be 0 m all over is absent. So are those of the last two zooms where the ground is not known more finely than in the zoom before; a client enlarges the nearest tile above. In these two zooms small shapes stand out more than they are high ([formula](../map-pipeline.md#heights-for-the-shading)), so the tiles are for shading and not for reading a height from. In the two pixels at each edge the heights are shifted a little, for the slopes of neighbors to meet. Ground more than some pixels out at sea has no meaning, since the `water` layer lies over it. A renderer opens an archive only at the start of a file, so a client copies the bytes to a file of their own; they are covered by the package's `sha256`. A client that does not shade can ignore them.
- Generic PMTiles tools read the file. MapLibre Native (version pinned in `apps/android/gradle/libs.versions.toml`) reads it from the app's own storage as `pmtiles://file:///absolute/path.pmtiles`, offline, with gzip tiles (checked on an emulator).
- No scripts, SQL or URLs are read from the package.

## Layers

Each layer is filled only where the game data provides it; an attribute with no data is omitted, never invented. The layer schema revision is **8** (`LAYER_SCHEMA_REVISION`); it goes up whenever the content of a layer changes, and it is part of `mapId`, so a map of another revision is built again.

| Layer | Geometry | Attributes and content |
|---|---|---|
| `roads` | LineString | `class`: `local`, `main`, `motorway` (a prefab road has the class of the road it joins) or `junction` (a prefab road with no road at any of its nodes); roads the game does not show on its own map are left out. `secret` = `1` on a road or prefab road the game flags as secret (road flag bit 16, prefab flag bit 5), absent otherwise. `level` = `1`, `2` or `3` on a road that passes over another road (by height at their crossing) and a little way on from there, absent on the ground and below zoom 12. Below zoom 6 only `main` and `motorway` |
| `fades` | LineString | Stretches of the `roads` near a crossing of two roads at different heights, to be drawn once more over the roads of their level, as wide as them and without a casing. `class` and `level` as in `roads`; `rise`: a whole number (a string) from `-16` where the road passes under another to `16` where it passes over one, fading to `0` along the road. The features of a tile are in the order of level, then rise. No secret roads. Only in tiles of zoom 12 and up. How it is made: [Roads and prefabs (`roads`, `prefabs`)](../map-pipeline.md#roads-and-prefabs-roads-prefabs) |
| `prefabs` | Polygon (filled, no holes) | `color`: `light`, `dark`, `green`, `other`, the color the game's own map gives the area, from the prefab's color flags. The layer also holds the game's *map area* items (the paved ground of a rest area, car parks, green spaces) with the same values: index 0 (road) is `other`, 1 `light`, 2 `dark`, 3 `green`; hidden and secret areas and the navigation colors (4 to 8) are left out. In [SCS Blender Tools](https://github.com/SCSSoftware/BlenderTools) `light` is for areas one can enter, `dark` for buildings and `green` for grass and what is closed off; bit 0 of the flags ("drawn over roads") is not kept |
| `places` | Point | `name` (UTF-8) and `rank`. Rank `0` is a country name, in English where the game has it or its ISO code tells it, and carried from zoom 6, or from zoom 5 on a map that goes on to the whole world. A country with no road is not in the layer. Ranks `1` to `4` are cities, from the population: 1 from 500,000, 2 from 150,000, 3 from 50,000, else 4. One point per city, at the mean of its city items. A tile carries a place only from its first zoom (rank 1 from 6, 2 from 8, 3 from 10, 4 from 11). Cities with no definition are left out |
| `contours` | Polygon | `elevation`: the lower limit in meters of a band 10 m high (a string; game heights run from about -75 to 500). Ground colored by height, from the ground of the game and, where there is none, the nodes of roads and prefabs, over the land and up to its coast; between them the height is an estimate with made-up hills ([how](../map-pipeline.md#elevation-bands-contours)). Every zoom, cut finer as the zoom grows (cells of 4000 m up to zoom 6, 2000, 1000, 500, 250 and 125 m at zoom 7, 8, 9, 10 and 11, and those of zoom 11 above it). Land without heights is flat pieces, all `elevation` `0`. The pieces of a band touch and have no holes. The style draws the bands under everything, less opaque as the zoom grows, over the flat land from zoom 10 on; the sea is the style's background |
| `water` | Polygon (one feature for each water, islands are holes; one for the sea in a tile, of pieces that touch) | No attributes. Rivers, lakes and canals on the land, where the game has them: near its roads, so a river is in pieces. Every zoom, without what is too small to see there. It may reach a little past the coast, so a client draws them in the color of the sea, under the coast. In a package with [heights](#heights) the sea of the game's part is in it too, lakes that are holes in the land included, from zoom 6: a client draws the layer over the shading, which would else show on the sea. How it is made: [Water on the land](../map-pipeline.md#water-on-the-land-water) |
| `coast` | LineString | No attributes. The coast of the land, open at river mouths, and from zoom 9 the banks of the wider `water`: rings, simplified for the zoom, every zoom; a client may not take a line for closed, since tiles and long coasts are cut. It is the coast of the picture the game draws under its own map, put on the roads; where the map has no such picture, the land the roads imply (the outermost road plus about 750 m, lakes and empty ground inside the roads counted as land, and a sea kept open along the ferry lines). The style draws it over the `contours` bands, which end on it |
| `borders` | LineString | `kind`: `country`, or `state` for a border between two states of the USA or provinces of Canada. The borders near the roads of the map: those of the game's picture, or the real ones where it has none, moved near the roads to agree with the country each road is in. Every zoom, simplified for it. Only on a map that goes on to the whole world. How it is made: [Borders](../map-pipeline.md#borders-borders) |
| `buildings` | Polygon (one feature per building, no holes) | `height`: whole meters, as a string (the style reads it with `to-number`). The footprint is the bounding box of the building model from its `.pmg` header, scaled and turned to face where the model's node faces. Models under `model/building/` or a panorama path with `building` in it, from `.base` and `.aux` sectors, 1 m or taller, without those over a tunnel or under a bridge ([rule](../map-pipeline.md#buildings)). Only in tiles of zoom 12 and up. The styles draw an extrusion that shows when the camera is tilted |
| `routes` | LineString | `kind` (`ferry` or `train`), `name` (the two ends sorted and joined with ` – `, may be empty). One line per pair of terminals, a smooth curve through the connection's points when it has any |
| `pois` | Point | `kind`: `gas`, `service`, `weigh`, `dealer`, `garage`, `recruitment`, `parking` (a place to park and sleep), `landmark`, `bus` or `viewpoint`. `name` only when there is one: the brand of a dealer such as `Mercedes-Benz`, the name of a viewpoint or a landmark, from the game's English localization; the style writes it beside the icon from zoom 12. One point per facility found in the placed prefabs (spawn and trigger points) and in map overlay and trigger items, from zoom 10 or 11. The style draws it as `logo-facility-<kind>` |
| `logos` | Point | `logo`: the name of a picture in the package's pictures: a company's unit name (for example `itcc`), or `road-<token>` for a road shield, a toll or border icon, or a ferry or train terminal (`road-port_overlay`, `road-train_ico`), or `traffic-roadwork` and `traffic-railcrossing` for a road work and a level crossing, or `traffic-light` for a crossing with traffic lights, or `speed-camera` for a speed camera (pictures drawn by `map-build`, not the game's). One point per company site, road overlay item or terminal, from zoom 12, and per crossing with lights from zoom 13. The style draws it as `logo-<name>` |

Stable game identifiers are kept apart from display labels. Geometry is clipped to the tile with a buffer so joins stay seamless, and simplified per zoom; both are generator work, since the MVT format does neither.

## Manifest

```json
{
  "schemaVersion": 1,
  "mapId": "blake3:…",
  "sourceMapId": "blake3:…",
  "profile": { "id": "447269766572", "name": "Driver" },
  "game": "ets2",
  "module": "europe",
  "buildMode": "profile",
  "gameVersion": null,
  "parserVersion": "0.1.0",
  "layerSchemaRevision": 5,
  "projection": { "type": "cabpilot-mercator-v1", "originX": -93118.0, "originZ": -121962.0,
                  "span": 208896.0, "zPositive": "south", "earthRadiusM": 6378137 },
  "home": { "minX": -80000.0, "minZ": -110000.0, "maxX": 100000.0, "maxZ": 70000.0 },
  "tiles": { "format": "mvt", "compression": "gzip", "extent": 4096, "scheme": "xyz",
             "minZoom": 6, "maxZoom": 14 },
  "layers": ["roads", "fades", "prefabs", "places", "pois", "logos", "buildings", "routes", "contours", "water", "coast", "borders"],
  "tileCount": 0,
  "packageSize": 0,
  "sha256": "…64 lowercase hex…",
  "capabilities": ["roads", "fades", "prefabs", "places", "pois", "logos", "buildings", "routes", "contours", "water", "coast", "borders"],
  "warnings": []
}
```

The numbers are an illustration, not a real map. The profile is a made-up example.

- `schemaVersion` is the package format, currently **1**.
- `mapId` is the BLAKE3 fingerprint of what produced the map: parser and **layer schema** revisions, profile, projection and zoom range, generator settings (simplification, extent), and the name, size and modification time of every archive in mount order. Opaque to Android. The Android **style is not part of it**: styles ship in the APK and change without a new map.
- `sourceMapId` (also stored as `metadata.source_map_id`) is the identity of the loaded map inputs, independent of package projection, region, zoom and style. It hashes game, version, module and the ordered archives of the game and of the mods [with map data](../map-pipeline.md#mods-that-are-not-part-of-the-map) (name, size, nanosecond modification time, the folder a mod was mounted by; for an unpacked mod, the path, size and time of every file) with BLAKE3 and length-framed fields. Required: a manifest without it is not a package.
- `profile` (required; also stored as `metadata.profile_id` and `metadata.profile_name`) is the game profile the package was built for: `id` is the profile's folder name (its name as upper-case hex of the UTF-8 bytes) and `name` what the player called it. It is a label, not part of `sourceMapId`: two profiles with the same mods draw the same map. It **is** part of `mapId`, so each profile has a package of its own. A client checks that the metadata agrees with the manifest, as for `source_map_id`.
- `home` (optional; also an object in the metadata) is the game's own part of the map as a box in game meters, inside the extent. It is there when the package goes on far past the game's map, to [the whole world](../map-pipeline.md#the-rest-of-the-world) or to [a map apart](../map-pipeline.md#maps-apart-from-the-world), and says what to show first. A client without it, or with one that is not a box inside the extent, shows the whole extent. It has no part in the pose or identity checks.
- `sha256` is of the whole `.pmtiles` file.
- `layers` and `capabilities` report the layer IDs advertised by the builder. The `vector_layers` metadata describes those layers with package-wide zoom limits; a tile can omit a layer because of its zoom or because it has no features there.
- `leftOut` (optional, absent when empty) names what the player left out of the map: `shading`, `water`, `elevation`, `buildings` ([what each does](../map-pipeline.md#parts-that-can-be-left-out)). It is for showing; a client passes over a name it does not know.
- `warnings` carries build warnings (for example a missing node, a city with no definition).

## What a client must do

0. Packages are served by three routes of the LAN API ([`lan-api-v1.md`](lan-api-v1.md)). `GET /api/v1/maps` gives each entry a `schemaVersion`; a client that does not know the number **must skip the entry**. The server lists only `.pmtiles` files whose manifest says `schemaVersion` 1.
1. Fetch the manifest, then the package (Range and ETag are the transport's business).
2. Check size and SHA-256 against the manifest **before** opening; delete a file that fails.
3. Read the archive's metadata (its header says where; gzip JSON) with our own reader: `schema_version` is 1, `format` is `pbf`, `map_id` equals the manifest's, `source_map_id`, `profile_id` and `profile_name` equal the manifest's. Refuse otherwise. Only then hand the file path to MapLibre.
4. Use APK-bundled styles and glyphs and read tiles and map artwork from the verified package. Styles may not declare a sprite or fetch network resources.
5. During a live session, require the game and `sourceMapId` to match the package before drawing a fresh pose inside its bounds. The snapshot's `sourceMapId` must equal the package's; the package's own `mapId` is never compared. Unknown or mismatched identity hides the truck marker, not the map or the gauges.
6. Unknown `schemaVersion`: refuse, do not guess.
