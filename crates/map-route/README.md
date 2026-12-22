# map-route

The directed road graph of the game's map: its file format, snapping a position to a road, A* routing, following a route and finding places by name. It uses only the standard library and knows nothing of the game's files. `map-build-core` fills the `GraphBuilder`; `companion-server` loads the `RouteGraph` and answers route requests.

| Module | What |
|---|---|
| `graph`, `rings` | Vertices and edges, and roundabouts built out of several junctions |
| `format` | The `.cabroute` file |
| `router`, `forks` | Snapping, A* and the splits worth telling |
| `guide` | Where along a route the truck is, and how far is left |
| `search` | Finding a city or a depot by name |

These are CabPilot routes, not the game's own GPS route. How the server and the app use them is in [Navigation](../../docs/navigation.md); how edges are made is in [map-build](../map-build/README.md#what-becomes-an-edge).

```sh
cargo test -p map-route
```

`tests/real_region.rs` skips itself without the [real map region](../../docs/development.md#building-the-real-map-region).

## File format

Format (version 10, all little-endian, defined in `crates/map-route/src/format.rs`), in the order of the file. Coordinates are game meters, x east and z south.

| Part | Since version | Content |
|---|---|---|
| Header | 2 | magic `CABROUTE`, version, the `sourceMapId` the graph was built for (at most 512 bytes), the vertex, edge and shape-point counts |
| Vertices | 2 | x, z as f32 |
| Edges | 2 | sorted by origin: `from`, `to`, cost in seconds, length in meters, kind byte, exit byte |
| Shapes | 2 | shape starts, then shape points |
| Places | 2 | city token, company token or 0 for a city, x, z |
| Stops | 3 | kind and x, z of the places the map also marks: 0 gas station, 1 place to park and sleep, 2 repair service (since 4), 3 garage (since 8) |
| Names | 4 | 0 city, 1 company or 2 the country of a city (since 5); token; at most 128 bytes of UTF-8 |
| Crossings | 6 | the edge of a ferry or train line, its distance in meters and its time in seconds, both as the game counts them |
| Traffic lights | 7 | an edge and the point of its shape where traffic waits |
| Yards | 9 | the corners of the ground, at most 255, and the vertices its gates lead to |
| Line kinds | 10 | the edge of a line, 0 ferry or 1 train, by the `train` flag of the game's terminal |

The reader checks every count against the bytes left and every index against its table. Versions 2 to 9 are still read: such a graph keeps routing but lacks the later parts until the map is built again. Any other version is refused and the server then answers `no_route_data`, as for a map with no graph.

## Routing

`Router::route(from, to[])` is A* over vertices with the straight-line distance divided by 33.4 m/s (`FASTEST_MPS`) as the heuristic. It is admissible because no edge costs less per meter.

Where a search starts and ends:

- The start edge counts only the part ahead of the truck, and each target edge only the part before the destination point. A target ahead on the truck's own edge needs no search.
- **On a pier** all the ferry and train lines of the terminal lie on one another, so a truck on one of them starts on every line within 10 m, and the search takes the one that leads there, or the end of an incoming one to drive off the pier.
- **At the mouth of a junction** (the first 5 m), such as the gate of a company, the search starts on every way through it: the truck has taken none yet, so the way it stands does not choose between left and right.

The result is the polyline, its length, its time (the sum of edge costs, penalties included) and `stretches`: where the route runs through anything that is not plain road, in meters along it, with kind and roundabout exit.

- A pass over a ring of several items is one roundabout stretch from the turn onto it to the turn off it. Its exit is the number of places with a way off that the route passes, the one it takes included (0 when it ends on the ring).
- The edge the truck starts on is not a stretch, unless it is a ferry or train line and the truck is on its first half, at the terminal.
