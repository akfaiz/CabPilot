# world-data

Makes `crates/map-tiles/data/world.bin`, the land and lakes of the world that the map builder draws past the game's own picture, and the [borders](../../docs/map-pipeline.md#borders-borders) ([Map pipeline](../../docs/map-pipeline.md#the-rest-of-the-world)). It is needed only to change that file.

```text
world-data <folder with the GeoJSON files> <world.bin>
```

The input is [Natural Earth](https://www.naturalearthdata.com/) 5.1.2 at 1:50 million, public domain, as GeoJSON from the tag `v5.1.2` of [nvkelso/natural-earth-vector](https://github.com/nvkelso/natural-earth-vector/tree/v5.1.2/geojson): the files `ne_50m_<name>.geojson` with the names

- `land` and `lakes`;
- `admin_0_boundary_lines_land` and `admin_1_states_provinces_lines`, the borders;
- `admin_0_countries` and `admin_1_states_provinces`, to look up what lies on each side of a border, since the lines do not say it.

Borders that are marked as anything but an international boundary (disputed, indefinite, a line of control) are left out, and so is a line with no two countries on its sides.

Raise `WORLD_VERSION` in `crates/map-tiles/src/world.rs` when the file changes, so that packages are built again.
