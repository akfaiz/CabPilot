# map-check

Checks the map parsers, the route graph and recorded drives against real game files. Read-only.

Options anywhere on the line: `--dir X` (default `map/europe`) and `--mod FILE` (repeatable, mounted after the game's archives; this mount proves no map identity).

| Subcommand | Arguments | What it checks |
|---|---|---|
| `sectors` | `<archive>` | Parses every `.base` sector; each walk must end exactly at the end of its file. Exit 1 if any fails. |
| `drive` | `<game folder> <recording.cabrec>` | Distance of recorded positions to road curves, then to prefab shapes; prints median, 90 %, 99 % and shares within 3, 5, 10 and 20 m. This is the marker-alignment check (see [testing.md](../../docs/testing.md)). |
| `prefabs` | `<game folder>` | Prefab descriptors and where prefabs are placed against the nodes they hang on. |
| `looks` | `<game folder>` | Road look definitions; every road item's look is found. |
| `cities` | `<game folder>` | City items and their names. |
| `bus-stops` | `<game folder> [<x> <z>]` | Bus stop items, whether their nodes and prefabs are known, and with a point the nearest of them. |
| `companies` | `<game folder>` | The nodes a company item lists. |
| `countries` | `<game folder>` | Groups map nodes by the country id in their flags against the country labels. |
| `curves` | `<game folder>` | Prefab navigation curves against the nodes and each other. |
| `spawns`, `items`, `near` | `<game folder>`; `items <Kind>...`; `near <x> <z> [radius, default 50]` | Layout and placement diagnostics. |
| `route` | `<graph.cabroute> <recording.cabrec>` | Snaps a recording to the graph; compares graph road speed with the game's reported limit; for a recording that has a job and the game's own navigation values, compares them with the CabPilot route. |
| `route-sim` | `<graph.cabroute> [--mode M] [--count N] [--seed S] [--save FILE] [--compare FILE]` | Repeatable route quality measurement; exit 1 when a previously found route is lost. See [Route quality check](#route-quality-check-route-sim). |
| `clip-graph` | `<graph.cabroute> <out.cabroute> <minx,minz,maxx,maxz>` | Writes the part of a route graph inside a box of game meters as a graph of its own for the same map (vertices, edges with both ends inside, places, stops and coach stops inside, their names, yards with a gate inside). For a small graph to keep as a fixture. |
| `route-cities`, `route-components`, `route-random` | `<graph> <from> <to>`; `<graph>`; `<graph> <count>` | Route between two cities by game id; strongly connected components; routes between random vertices. |

The usage message printed on a bad command lists only part of these; the dispatcher in `tools/map-check/src/main.rs` is complete.

## Route quality check: `route-sim`

```text
map-check route-sim <graph.cabroute> [--mode best|shortest|small-roads] [--count N] [--seed S] [--save FILE] [--compare FILE]
```

Defaults: mode `best`, 300 pairs, seed 7. Pairs are random companies (any two places if the graph has fewer than two companies), at least 1 km apart, from a small built-in generator, so the pairs depend only on the seed and the graph's places. Start and end are snapped within 150 m with 3 m slack (the server uses 40 m with a heading for the truck; the check has no heading, so it tries up to four start edges). Output:

- routes found, and for each failure its reason: no road within 150 m of the start or the end, start or end outside the main network (by strongly connected component), both, or unexplained;
- length, length over the straight line, ferry and train routes, mean speed, meters a route drives back over road it already drove (retrace), search time;
- time, traffic lights per route, and the share of the way on highways and on divided roads;
- the maneuvers the app's rule would announce per 10 km and roundabouts per route (computed with a copy of the app's rule; a check of the rule on real roads, not of the app);
- a census of every company and city: how many have a road within 150 m and how many are in the main network.

`--save` writes one text line per pair (not committed: it depends on the player's game version and mods). `--compare` reads such a file and lists lost and gained routes and routes more than 5 % longer or slower; it exits with 1 when a route that was found is lost. A baseline saved in one mode can be compared with a run in another. Run it with `--compare` against a saved baseline before accepting a change to the graph builder or the router.

Related subcommands: `route <graph> <recording>` snaps a recorded drive to the graph, compares the road speed with the limit the game reported, and, for a recording that has a job and the game's own `navigation` values, compares the game's distance and time left with the CabPilot route's; `route-cities`, `route-components` and `route-random` are diagnostics.

The check compares the graph with itself. It says nothing about whether a route is the one the game's GPS would give.
