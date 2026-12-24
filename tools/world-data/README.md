# world-data

Makes `crates/map-tiles/data/world.bin`, the land, lakes and country names of the world that the map builder draws past the game's own picture ([Map pipeline](../../docs/map-pipeline.md#the-rest-of-the-world)). It is needed only to change that file.

```text
world-data <folder with the GeoJSON files> <world.bin>
```

The input is [Natural Earth](https://www.naturalearthdata.com/) 5.1.2 at 1:50 million, public domain, as GeoJSON from the tag `v5.1.2` of [nvkelso/natural-earth-vector](https://github.com/nvkelso/natural-earth-vector/tree/v5.1.2/geojson): `ne_50m_land.geojson`, `ne_50m_lakes.geojson` and `ne_50m_admin_0_countries.geojson`. From the countries only the English name, the place of the label and its first zoom are kept.

Raise `WORLD_VERSION` in `crates/map-tiles/src/world.rs` when the file changes, so that packages are built again.
