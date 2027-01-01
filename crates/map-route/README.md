# map-route

The directed road graph of the game's map: its file format, snapping a position to a road, A* routing, following a route and finding places by name. It uses only the standard library and knows nothing of the game's files. `map-build` fills the `GraphBuilder`; `companion-server` loads the `RouteGraph` and answers route requests.

| Module | What |
|---|---|
| `graph`, `rings` | Vertices and edges, and roundabouts built out of several junctions |
| `format` | The `.cabroute` file |
| `router`, `forks`, `straight`, `turns`, `lanes`, `round_lanes` | Snapping, A*, and the splits, crossings, turns and lanes worth telling |
| `jogs` | Takes sideways steps that no road has out of the line of a route |
| `guide` | Where along a route the truck is, and how far is left |
| `search` | Finding a city, depot, dealer or landmark by name; `PlaceIndex` is only that part of a graph, for the desktop's map preview |

These are CabPilot routes, not the game's own GPS route. How the server and the app use them is in [Navigation](../../docs/navigation.md); how edges are made is in [map-build](../map-build/README.md#what-becomes-an-edge).

```sh
cargo test -p map-route
```

`tests/real_region.rs` skips itself without the [real map region](../../docs/development.md#building-the-real-map-region).

## File format

Version 1, all little-endian, defined in `crates/map-route/src/format.rs`, in the order of the file. Coordinates are game meters, x east and z south.

| Part | Content |
|---|---|
| Header | magic `CABROUTE`, version, the `sourceMapId` the graph was built for (at most 512 bytes), the vertex, edge and shape-point counts |
| Vertices | x, z as f32 |
| Edges | sorted by origin: `from`, `to`, cost in seconds, length in meters, penalty (at least 1, already in the cost), class byte (0 unknown, 1 local, 2 divided, 3 highway), kind byte, exit byte |
| Shapes | shape starts, then shape points |
| Places | city token, company token or 0 for a city, x, z (of a company the gate of its yard, where known) |
| Stops | kind and x, z of the places the map also marks: 0 gas station, 1 place to park and sleep, 2 repair service, 3 garage |
| Names | 0 city, 1 company or 2 the country of a city; token; at most 128 bytes of UTF-8 |
| Crossings | the edge of a ferry or train line, its distance in meters and its time in seconds, both as the game counts them |
| Traffic lights | an edge and the point of its shape where traffic waits |
| Yards | the corners of the ground, at most 255, and the vertices its gates lead to |
| Line kinds | the edge of a line, 0 ferry or 1 train, by the `train` flag of the game's terminal |
| Coach stops | 0 the coach station of a city or 1 a tourist stop; the token of the city or viewpoint; x, z |
| Lanes | an edge through a junction or roundabout; how many lanes go in (2 to 8, or 1 on a piece of a `Ring`, where it says which lane it comes out in) and come out (1 to 8); for each lane in, from left to right, a byte of the directions its arrow shows and a byte of the lanes this way comes out in, 0 where a truck cannot take it from that lane |
| Closed roads | last in the file, which may end before it: an edge and the vehicles the game keeps off it (1 trucks, 2 buses, 4 cars, added up) |

The reader checks every count against the bytes left and every index against its table. Any other version is refused: the server answers `no_route_data`, as for a map with no graph, and the desktop asks for the map to be built again.

## Routing

`Router::route(from, to[], drive)` is A* over vertices. A `Drive` is a `RouteMode` and a `Vehicle`, a truck, a coach or a car; a mode alone is for a truck. It looks for the least weight, and the mode says what an edge weighs:

| `RouteMode` | Weight of an edge |
|---|---|
| `Best` | its cost in seconds, 0.01 s for each meter and 15 s for each stop at a traffic light |
| `Shortest` | its length times its penalty; a turn round is 1,000 m |
| `SmallRoads` | its cost in seconds, times 4 on a highway or a ferry or train line and times 2 on a divided road |

An edge that is closed to the vehicle weighs 50 times as much in every mode (`CLOSED`), and the time of the route is the real one. It is not left out, because a place can be on one and the way around can be very long. Measured with 5,276 short routes for a truck and as many for a coach around every place with such roads in both games: a truck took a closed road 166 times where 163 cannot do without, and a coach 154 times where 149 cannot. The rest would have been 6 to 12 km longer. With 10 in place of 50 it was 9 and 47 more than need be.

ASSUMPTION: the game's own weights are not known. These were chosen by [`route-sim`](../../tools/map-check/README.md#route-quality-check-route-sim) for what the game says of each mode.

The heuristic is the straight-line distance times the least a meter can weigh in that mode. It is admissible because no edge weighs less per meter: none is faster than 33.4 m/s (`FASTEST_MPS`) or has a penalty below 1.

A turn round costs 60 s (`TURN_ROUND_S`), also where the file says less. ASSUMPTION: about what a truck with a trailer needs in a yard.

Where a search starts and ends:

- The start edge counts only the part ahead of the truck, and each target edge only the part before the destination point. A target ahead on the truck's own edge needs no search.
- **On a pier** all the ferry and train lines of the terminal lie on one another, so a truck on one of them starts on every line within 10 m, and the search takes the one that leads there, or the end of an incoming one to drive off the pier.
- **At the mouth of a junction** (the first 5 m), such as the gate of a company, the search starts on every way through it: the truck has taken none yet, so the way it stands does not choose between left and right.

The result is the polyline, its length, its time (the sum of edge costs, penalties included, whatever the mode) and `stretches`: where the route runs through anything that is not plain road, in meters along it, with kind, roundabout exit and how far the road bends there. The junctions of one crossing are one stretch, and it has a bend only where the route turns. The turn in an interchange built as one junction begins where its ramp does. A bend that the game builds as a junction counts as plain road, and so does one past a dead end or a side road ([Turn by turn](../../docs/navigation.md#turn-by-turn)). A step sideways between a road and its carriageways is taken out of the line ([Steps between carriageways](../../docs/navigation.md#turn-by-turn)). `forks` holds the splits and the crossings gone straight over, and `lanes` the junctions where only some of the lanes lead on ([Lanes](../../docs/navigation.md#turn-by-turn)).

- A pass over a ring of several items is one roundabout stretch from the turn onto it to the turn off it. Its exit is the number of places with a way off that the route passes, the one it takes included (0 when it ends on the ring).
- The edge the truck starts on is not a stretch, unless it is a ferry or train line and the truck is on its first half, at the terminal, or a junction or roundabout the truck is in the first 5 m of, such as the one at a gate. The edge a route ends on is one when it is a junction or roundabout driven to its last 5 m.
