# map-build

Builds a map package, its manifest and the route graph from the game's files, without changing them. The package is a library and a [command line](#command-line) of the same name; the desktop app carries the library behind `--map-build`.

| Module | What |
|---|---|
| `build` | `map-build build`: collects shapes (`collect`), pictures (`pictures`), which road passes over which and how it fades near there (`levels`), the coast (`coast`), the borders (`borders`) and the water on the land (`water`, the ground over it in `relief`, its shape in `shore`), the heights of the ground (`heights`), writes the package (`package`) and says what was left out (`report`) |
| `route` | The route graph: which way traffic can drive |
| `profiles` | `map-build profiles`: the game profiles, what each plays with and the map each would make |
| `icons` | The game's map icons |

It always runs in a process of its own, because archives and profiles are untrusted. The stages, the inputs and what is drawn are in [Map pipeline](../../docs/map-pipeline.md); adding a layer is in [Extending the map](../../docs/development.md#extending-the-map).

```sh
cargo test -p map-build
```

## Command line

Builds a map without the desktop app: `cargo run --release -p map-build -- <arguments>`.

```text
map-build build <game folder> --out <package.pmtiles> --user-dir <game user folder> --profile <ID> --profile-file <profile.sii>
          [--dir map/europe] [--module europe] [--bounds minx,minz,maxx,maxz]
          [--min-zoom N] [--max-zoom N] [--coast auto|background|roads]
          [--without shading,water,elevation,buildings]
map-build profiles --user-dir <game user folder> --root <profiles folder> [--root ...] [--game-dir <game folder>] [--only <ID>]
map-build identity <game.log.txt>
map-build profile <profile.sii>
```

- `build` needs `--user-dir`, `--profile` and `--profile-file` together; there is no `--mod` option (a profile's mods come from its own `profile.sii`). `<ID>` is the profile's folder name (the hex of its UTF-8 name). Defaults: `--dir map/europe`, `--module europe`, zoom 6 to 14, or 4 to 14 for a map that goes on to the whole world (maximum allowed 24), whole map when `--bounds` is absent (game meters, x east, z south), `--coast auto`, nothing left out (`--without` takes any of the [four parts](../../docs/map-pipeline.md#parts-that-can-be-left-out), with commas between).
- Output: `<out>` (PMTiles v3), its manifest `<out>.manifest.json`, and the route graph `<out>.cabroute`. Details in [map-pipeline.md](../../docs/map-pipeline.md) and [navigation.md](../../docs/navigation.md). The build fails if the profile's mods or game files change while it runs.
- `profiles` is what the service runs to list profiles: it looks only in the `--root` folders and prints one `@cabpilot` message per profile, with profile names and paths in it.
- `identity` prints the module, archive counts, the `sourceMapId` the game log implies and the mods that are [not part of the map](../../docs/map-pipeline.md#mods-that-are-not-part-of-the-map), and says it in a `@cabpilot` message for the service; `profile` lists a profile file's map module and active mods.
- Exit code 2 and a message on stderr on any error.

The service runs the same code as `cabpilot --map-build build ...` and publishes the result into `maps/` (see [apps/desktop/README.md](../../apps/desktop/README.md)). `cargo run -p companion-service --example build_map -- [--data-dir DIR] [--user-dir DIR] [--game-dir DIR] [--tool PATH] [--profile NAME] [--list-profiles]` runs that job with its states printed; use a scratch `--data-dir`.

## The picture under the game map

The game draws a picture of the world under its map. It is read from `material/ui/map/`:

- `map0.tobj` to `map3.tobj`: four textures of the same size, laid out two by two, first column first: tiles 0 and 1 are above each other, with tiles 2 and 3 beside them. Otherwise, the single `map.tobj`.
- Each `.tobj` is a game archive texture or a file naming a DDS in the mounted archives. DDS formats: BC1, BC3 and BC7. Game archive textures are limited to 64 MiB decoded per texture. The blocks of a DDS are decoded where they are looked at, so its size is bounded by that of its file.
- Placement uses `ui_map_center: (a, b)` and `ui_map_size: (a, b)` from `def/map_data.sii` or `def/map_data/ui_map.sui`. The size is handled as kilometers in editor coordinates when `ui_map_camera_min` and `ui_map_camera_max` agree with the implied image edges. Otherwise it is in kilometers of the real world, divided by the [scale of the map](../scs-map/README.md#text-definition-files-sii--sui) (19 in Europe). Where the scale cannot be read, the size is estimated from `map_factor: (a, b)` (degrees per meter) in `def/climate.sii`, which comes out 1.2 percent too narrow in Europe.

How the picture is used (land and coast, placement fitting) is in [map-pipeline.md](../../docs/map-pipeline.md).

## What becomes an edge

| `EdgeKind` | Source | Notes |
|---|---|---|
| Road | A road item between its two nodes, and zero-length joints between items | Both ways, one way when the road's look has lanes on one side only |
| Junction | Lane path through a prefab that is not a roundabout | From the prefab's navigation curves (below) |
| Roundabout | Lane path through a roundabout prefab | Carries `exit`: the exit number it takes (1 is the first after the entry, 0 unknown) |
| Ring | A piece of a roundabout built out of several junctions and road pieces (below) | Found by shape; a route names the exit |
| Line | A ferry or train line | Both directions |
| UTurn | The turn round where a road ends in nothing | 60 s (`map_route::TURN_ROUND_S`), more than a turn over lanes for small vehicles costs |

Rules the builder applies:

- **Direction.** Where two items meet at a node there is one vertex per direction, so a route cannot turn round on the spot. Where three or more meet, each pair is joined by a zero-length edge, never an item with itself. Only a dead end has a U-turn edge (a yard with one gate would otherwise be a trap).
- **Prefabs.** A prefab is reduced to turn edges: from each node traffic can enter, the cheapest path over the prefab's navigation curves (Dijkstra) to every node it can leave through becomes one edge. Turns the game forbids are therefore absent. This is the only source of turn restrictions.
- **Lanes** (`lanes.rs`). Where traffic enters a junction or roundabout by lanes, 8 at most, each is followed over the navigation curves to every way out it can reach. Left to right is measured across the road, not taken from the order in the file, so left-hand traffic needs no special case. A lane's arrow shows the way out by how far it turns: under 30 degrees straight on, under 60 slight, under 110 a turn, under 160 sharp, else back. Of several ways under 30 degrees the straightest is straight on and the others are slight, and where the road parts to both sides both are. A lane only small vehicles may take is drawn but never one to use. In a roundabout a lane does not lead to a way out it reaches only by going round again ([Lanes](../../docs/navigation.md#turn-by-turn)). Lanes less than 0.5 m apart, or that run against each other, have no known order: that way in has no lanes.
- **Excluded.** Secret roads and secret prefabs. Roads whose lanes are all railway or tramway lanes (a lane with no known speed class counts as road unless its name contains `.rail.`).
- **Cost** is length divided by speed, times a penalty (at least 1, so a cost is never below free-flow time; the A* heuristic depends on it): hidden roads and hidden prefabs 2.5; prefabs with spawn points (depots, stations, parkings: a destination, not a way through) 4; a way through a prefab whose lanes are for small vehicles only 10. Such a lane is used only when no lane for trucks leads there, and the way is kept: the flag governs the game's traffic, not where the player can drive.
- **Speed of a road** is the game's truck limit: the fastest speed class among the lanes of the road's look, or of the [lane variant](../scs-map/README.md#road-looks) the road names for a side, then that country's truck limit for the class (`limit`, else `max_limit`), clamped to 2 m/s to 33.4 m/s. The country comes from bits 8 to 15 of the flags of the road's nodes; a road whose nodes carry none takes the country of the nearest 1 km square that has one (up to four squares away). `slow_road` is treated as `local_road`. ATS's `freeway` and `divided_road` classes rank as ETS2's `motorway` and `expressway`, and `rail_*` classes are not driven. If the tables give nothing, class constants apply: motorway 25 m/s, expressway 19, local 13. Junction lanes use 15 m/s. The built-in-area limit (`urban_limit`) is not used because nothing in the map says where built-up areas are.
- **Closed roads.** A road the game keeps trucks, buses or cars off ([how it says so](../scs-map/README.md#vehicles-kept-off-a-road)) keeps its edges, marked with those vehicles. Either of its nodes is enough. The ways through prefabs are not marked: the roads before and after them are.
- **Class of a road** is what the mode that keeps off highways goes by: `motorway` and `freeway` are highways, `expressway` and `divided_road` divided roads, `local_road` and `slow_road` local ones, by the same fastest lane or variant as the speed. A look whose lanes are in no table goes by the names of its lanes, as the [map](../../docs/map-pipeline.md) does. Junctions have no class.
- **Ferry and train lines.** Each line of `def/ferry/connection` is an edge from where traffic arrives at one terminal to where it leaves the other, both directions, along the same curve the map draws (`route::ferry_curve`), at 20 m/s. A terminal reaches the road by the end of the pier it stands on when its berth is within 30 m of a pier prefab's line (`pier_end`); otherwise it joins every road node nearest to it (to within 1 cm: items often end in nodes of their own at one spot) within 250 m. The same map always gives the same graph file. Waiting time and fare are not in the cost. Beside the edge the graph keeps the `distance` (km) and `time` (game minutes) of the line's definition as its crossing, those of the way back where a line is listed one way only; a line without both has none. They do not affect the search.
- **Places.** Each company depot and each city center is a named place (city token, company token) used to find a job's destination.
- **Yards.** Most depots, and all garages, dealers and repair shops, are prefabs with no navigation curves, so they have no edges and the road ends at their gate. One with spawn points is kept as a yard: its ground, the largest of its map areas (the others are the buildings and lawns on it), and its gates, the vertices from which the roads that meet at its nodes lead away. A company adds to these every other area its loading points are on: those of its prefab, and for the points that are on none of them the map areas (some prefabs are but an entrance or 5 m of road, with the ground drawn beside it). In one base-game build 3,964 grounds were kept.
- **Companies.** A company item names the prefab of its yard. The company's place in the graph is the yard's gate: the node of it that a road or another prefab leads to; of several those that something shown on the map leads to, and of these the nearest one to the site. Hidden roads are often closed in the game: 32 of 1,899 companies in one build have a hidden gate nearer than a shown one, 16 of them one that cannot be driven to. For the same reason a yard is left by its hidden gates only where it has no other. Where nothing meets a prefab without lanes (177 of 1,899 companies in one build), the gate is the nearest node within 100 m that a road leads to. ASSUMPTION: that road is the one that leads in; its distance is the same at every placement of most such prefabs. With no gate the place is the site itself, where the logo is, which can be across the road from the yard.
- **Roundabouts** (`PrefabDescriptor::is_roundabout`): decided from the lanes, the file name being a hint. A prefab whose file name says `round`, `rbt` or `roundabout...` is one when a lane loop in it is 30 to 400 m round with `4π·area/length²` of 0.8 or more, or, with no closed lane (turbo, tram), when at least three ways in and three ways out are joined with at most one way out missing per way in. Any other prefab is one when such a loop has 0.85 or more and no point nearer its middle than 0.6 of the farthest, it joins at least three arms and it has no spawn points. So a fork named `round` is a junction, and a roundabout named only by its folder is still one.
- **Roundabout exits** (`number_exits`): the nodes of a roundabout are ordered by angle around their middle; the direction round is the direction its turns sweep, so left-hand traffic needs no special case (left-hand traffic itself is unverified). The first exit is the first node after the entry reached going round; a node nobody leaves by is not an exit; a turn that leaves where it entered (turning round) passes every other exit and takes the one after.
- **Roundabouts of several items** (`GraphBuilder::mark_rings`): much of the map builds a roundabout from ordinary junctions and road pieces. A loop of one-way pieces through junctions (a road that is also driven the other way never counts) is one when it is 30 to 800 m round, turns the same way all along (a step may swerve 30 degrees back), has `4π·area/length²` of 0.85 or more (a square block is 0.79), no point nearer its middle than 0.6 of the farthest, and at least three arms. A block of one-way streets with wide corners passes that too, so one is none when 0.6 of the way round or more is straight, in sides of 0.12 of it or more each. That leaves out 15 of 81 in one ATS build and 1 of 453 in one ETS2 build.
- **Edge shapes** are simplified to within 0.3 m (`SHAPE_TOLERANCE_M`).
- **Spatial searches.** Terminals and company gates share an index of road nodes sorted by x. Loading points look up map areas in 256 m strips along z. Areas spanning more than 64 strips are checked separately to bound the size of the index. The builder checks exact distances in node ID order and tests polygons in map order, so ties and overlapping areas give the same graph as a full scan.

The build prints what it read and left out: counts of roads, one-way roads, prefabs with turns and without lanes, ways through a junction or roundabout that begin with more than one lane, roads with a limit versus class speed, rail roads left out, roundabouts, ferry terminals and how they were joined, and an agreement count between inferred one-way roads and the prefab lanes at their ends.

To inspect a graph build, run `map-check route-components <graph.cabroute>`. The strongly connected components help explain destinations outside the main road network.
