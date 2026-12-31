# map-tiles

The projection, the vector tile generator and the PMTiles package with its manifest. Nothing here knows the game's files or a screen: the caller gives road lines and outlines in game coordinates.

| Module | What |
|---|---|
| `mercator`, `tile` | The synthetic projection `cabpilot-mercator-v1`, and tile addressing |
| `vtiler` | Lines and outlines to compressed vector tiles; holds `LAYER_SCHEMA_REVISION` |
| `mvt`, `mvt_read` | The Mapbox Vector Tile encoder and its reader |
| `pmtiles`, `package`, `png` | The package, its manifest and fingerprint, and the small pictures in it |
| `backdrop`, `land`, `contour` | The picture under the game's map, the land and its coast, and the elevation bands |
| `dds` | Reads the small DDS pictures of mods: logos and road shields |
| `heights` | The heights of the ground as raster tiles, for shading slopes |
| `hills` | Made-up hills where the game has no ground, for both |
| `webp` | The lossless WebP encoder for the tiles of heights |
| `world` | The land, lakes and borders of the real world (`data/world.bin`), and the game's projection of it |
| `road` | Road classes |

The file format is the [map package specification](../../docs/protocol/map-package.md); land and elevation are in [Map pipeline](../../docs/map-pipeline.md#land-coast-and-elevation).

```sh
cargo test -p map-tiles
```

## Tiles

`map-tiles::vtiler` writes, for each zoom, every tile that has something in it. Settings (`VectorSettings::default`, part of `mapId`): extent 4096, buffer 64 units, simplification tolerance 0.75 units at the zoom being built. Roads below zoom 12 are an overview and are simplified by 2 units (a quarter of a pixel at the 512 px the style draws a tile), and pieces of road shorter than 6 units there are left out; they come from `chain_flat`, without levels. From zoom 12 roads and their shades are simplified by 0.2 units, so that a shade lies on its road. In the base game this took the package from 26.4 to 21.7 MB and the roads of a zoom 8 view from 204,000 lines to 13,000; against the old package, at most 1.6 percent of the road pixels of the busiest tile of a zoom (at zoom 8) moved by more than a pixel and none were added.

- **Default zooms 6 to 14.** At zoom 14 a tile unit is about 0.6 m. Overzooming avoids storing a deeper level for data that rarely provides measured road widths and lanes. Zoom 6 is low enough to show the full map of the game; a map that goes on to the whole world starts at zoom 4, and has only main roads and motorways below zoom 6.
- **Default region.** Build the whole map as one package per profile, with no country or DLC split.
- **Per shape:** simplify (Douglas-Peucker; lines and closed area rings; routes, coast and borders the same; elevation bands are already cut for the zoom and are not simplified), project to fractional tile coordinates, find the tiles it reaches with the buffer, clip to tile plus buffer (lines by polyline clipping, polygons by Sutherland-Hodgman), quantize to integer units (rounded; repeated points dropped; points on a far edge clamped inside the tile), encode as MVT, gzip.
- **Tile compression.** At high zooms, many tiles contain the same small patch of land or sea. For each zoom, the tiler caches up to 4,096 gzip results for MVT inputs of at most 256 bytes. It compares the full bytes before reuse. Each worker resets its deflate encoder between tiles so each tile remains an independent gzip stream. The PMTiles writer still deduplicates all compressed tiles across zooms.
- **Quantization and simplification error:** at most half a unit from quantization (about 0.3 m at zoom 14; computed), and 0.75 units from simplification (about 0.45 m at zoom 14, larger at lower zooms by design; less for roads, see above). The [marker alignment check](../../docs/testing.md#marker-alignment-tolerance) was run on zoom 14 data.
- **Points** (places, pois, logos) are written once, in the tile that holds them, with no buffer copy; the renderer places labels across tile edges.
- **Features:** roads are grouped per class, secret state and level (one feature per group per tile), their shades (`fades`) per level, rise and class; prefabs per color; buildings one feature per building (no holes); contours per elevation; water one feature per river or lake, with its islands as holes (the only layer with holes) and its rings cut where they cross (`untangled`; smoothing and simplifying move an island over the bank beside it, and a client that fills such a shape may color half a tile), and one for the sea in the tile; routes one per route per tile; coast one multi-line feature, from pieces of at most 64 points so that a continent is not tried against every tile of the map; borders the same, one feature per kind.
- **Layer order in a tile:** `contours`, `water`, `coast`, `borders`, `prefabs`, `buildings`, `routes`, `roads`, `fades`, `pois`, `logos`, `places`. Empty layers are omitted; an empty tile is absent.
- **MVT encoder:** the project's own (no crate), pinned by the byte sequences of the MVT specification's own examples for line strings, polygons and points; the project's reader decodes them back (used by tests). Polygon rings are written closed with a consistent winding.
- An attribute with no data is omitted, never invented. Stable game identifiers are kept apart from display labels.
- A new layer, attribute or changed meaning bumps `LAYER_SCHEMA_REVISION`, which is part of `mapId`, so installed packages are replaced by a rebuild.

## Height tiles

The builder interpolates missing heights while a separate pass measures the distance to sampled ground. Each occupied cell contributes its mean once at the next coarser level. Smoothing runs in row order because each cell uses the updated heights immediately above it and to its left.

The lossless WebP encoder evaluates all prediction modes together for each pixel. It sums their costs in scan order and keeps the first mode in a tie, so the compressed bytes stay reproducible.
