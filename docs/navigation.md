# Navigation: routes and guidance

CabPilot works out its own route on the PC and sends it to the tablet, which draws it and announces turns. The route is a CabPilot route and can differ from the game's GPS. Everything here is checked against the code unless marked ASSUMPTION; numbers that were measured once say what they were measured on.

Related: wire format in [protocol/lan-api-v1.md](protocol/lan-api-v1.md) (navigation endpoints and `RouteUpdate`), the package the graph sits beside in [map-pipeline.md](map-pipeline.md) and [protocol/map-package.md](protocol/map-package.md), game file layouts in [game-formats.md](game-formats.md), tests in [testing.md](testing.md), tools in [development.md](development.md).

## Summary

| Part | Where | What it does |
|---|---|---|
| Graph builder | `crates/map-build/src/route.rs` | Turns roads, prefab lanes and ferry/train lines into a directed graph; writes `<package>.pmtiles.cabroute` |
| Graph, file format, router | `crates/map-route` (std only) | `RouteGraph`, `.cabroute` reader and writer, snapping, A*, `Guide` (progress along a route) |
| Speed limits | `crates/scs-map/src/speed_limits.rs` | Parses the game's lane speed classes and per-country limits |
| Navigator | `crates/companion-server/src/navigation.rs` | Per snapshot: loads the graph, picks the destination, searches on a thread, follows and reroutes, fills `route` into snapshots |
| Guidance | `apps/android/core/.../core/guidance` | Finds turns on the received line, follows the truck along it, decides what to announce |
| Voice and words | `apps/android/app/.../ui/map/{Voice,SpokenWords}.kt` | Device `TextToSpeech`, phrases from `strings.xml` |
| Quality check | `tools/map-check` (`route-sim`, `route`) | Repeatable measurement of the graph and router |

## What a CabPilot route is

- The telemetry SDK does not expose the in-game waypoint or the route line. `truck.navigation.*` carries only distance, time and speed limit to it. The job's destination is available: the plugin reads the job's source and destination city and company ids (see [telemetry.md](telemetry.md)).
- So the PC computes a route over its own graph of the same roads and junction lanes. The player may follow either route. The app labels the route as CabPilot's.
- The distance and time left of a job are shown as the game counts them, which is not the route's scale ([below](#distance-and-time-on-the-panel)).
- A route is only made while the game status is driving or paused (the truck position is needed) and only on a map that has a graph (below).

## The route graph

File: `<package>.pmtiles.cabroute`, written by `map-build build` beside the package. The service moves, replaces and deletes it together with its package (`companion-service`, `map_build.rs`). A tablet never downloads it.

Format (version 10, all little-endian, defined in `crates/map-route/src/format.rs`): magic `CABROUTE`, version, the `sourceMapId` the graph was built for (at most 512 bytes), vertex/edge/shape-point counts, vertices (x, z as f32), edges sorted by origin (`from`, `to`, cost in seconds, length in meters, kind byte, exit byte), shape starts, shape points, then places (city token, company token or 0 for a city, x, z), then stops (kind 0 fuel, 1 rest, 2 repair or 3 garage, x, z): the gas stations, places to park and sleep, repair services and garages that the map also marks, then the names (0 city, 1 company or 2 the country of a city, token, at most 128 bytes of UTF-8), then the crossings (the edge of a ferry or train line, its distance in meters and its time in seconds, both as the game counts them), then the traffic lights (an edge and the point of its shape where traffic waits), then the yards (the corners of the ground, at most 255, and the vertices its gates lead to), then the line kinds (the edge of a line, 0 ferry or 1 train, by the `train` flag of the game's terminal). Coordinates are game meters, x east and z south. The reader checks every count against the bytes left and every index against its table; versions 2 (no stops, no names), 3 (no names, no repair stops), 4 (no countries of cities), 5 (no crossings), 6 (no traffic lights), 7 (no garages), 8 (no yards) and 9 (no line kinds) are still read, so an older graph keeps routing but lacks them until the map is built again. Any other version is refused and the server then answers `no_route_data`, as for a map with no graph.

### What becomes an edge

| `EdgeKind` | Source | Notes |
|---|---|---|
| Road | A road item between its two nodes, and zero-length joints between items | Both ways, one way when the road's look has lanes on one side only |
| Junction | Lane path through a prefab that is not a roundabout | From the prefab's navigation curves (below) |
| Roundabout | Lane path through a roundabout prefab | Carries `exit`: the exit number it takes (1 is the first after the entry, 0 unknown) |
| Ring | A piece of a roundabout built out of several junctions and road pieces (below) | Found by shape; a route names the exit |
| Line | A ferry or train line | Both directions |
| UTurn | The turn round where a road ends in nothing | 25 s |

Rules the builder applies:

- **Direction.** Where two items meet at a node there is one vertex per direction, so a route cannot turn round on the spot. Where three or more meet, each pair is joined by a zero-length edge, never an item with itself. Only a dead end has a U-turn edge (a yard with one gate would otherwise be a trap).
- **Prefabs.** A prefab is reduced to turn edges: from each node traffic can enter, the cheapest path over the prefab's navigation curves (Dijkstra) to every node it can leave through becomes one edge. Turns the game forbids are therefore absent. This is the only source of turn restrictions.
- **Excluded.** Secret roads and secret prefabs. Roads whose lanes are all railway or tramway lanes (a lane with no known speed class counts as road unless its name contains `.rail.`).
- **Cost** is length divided by speed, times a penalty (at least 1, so a cost is never below free-flow time; the A* heuristic depends on it): hidden roads and hidden prefabs 2.5; prefabs with spawn points (depots, stations, parkings: a destination, not a way through) 4; a way through a prefab whose lanes are for small vehicles only 10. Such a lane is used only when no lane for trucks leads there, and the way is kept: the flag governs the game's traffic, not where the player can drive.
- **Speed of a road** is the game's truck limit: the fastest speed class among the lanes of the road's look, then that country's truck limit for the class (`limit`, else `max_limit`), clamped to 2 m/s to 33.4 m/s. The country comes from bits 8 to 15 of the flags of the road's nodes; a road whose nodes carry none takes the country of the nearest 1 km square that has one (up to four squares away). `slow_road` is treated as `local_road`. If the tables give nothing, class constants apply: motorway 25 m/s, expressway 19, local 13. Junction lanes use 15 m/s. The built-in-area limit (`urban_limit`) is not used because nothing in the map says where built-up areas are.
- **Ferry and train lines.** Each line of `def/ferry/connection` is an edge from where traffic arrives at one terminal to where it leaves the other, both directions, along the same curve the map draws (`route::ferry_curve`), at 20 m/s. A terminal reaches the road by the end of the pier it stands on when its berth is within 30 m of a pier prefab's line (`pier_end`); otherwise it joins every road node nearest to it (to within 1 cm: items often end in nodes of their own at one spot) within 250 m. The same map always gives the same graph file. Waiting time and fare are not in the cost. Beside the edge the graph keeps the `distance` (km) and `time` (game minutes) of the line's definition as its crossing, those of the way back where a line is listed one way only; a line without both has none. They do not affect the search.
- **Places.** Each company depot and each city center is a named place (city token, company token) used to find a job's destination.
- **Yards.** Most depots, and all garages, dealers and repair shops, are prefabs with no navigation curves, so they have no edges and the road ends at their gate. One with spawn points is kept as a yard: its ground, the largest of its map areas (the others are the buildings and lawns on it), and its gates, the vertices from which the roads that meet at its nodes lead away. In one base-game build 2,367 yards were kept.
- **Roundabouts** (`PrefabDescriptor::is_roundabout`): decided from the lanes, the file name being a hint. A prefab whose file name says `round`, `rbt` or `roundabout...` is one when a lane loop in it is 30 to 400 m round with `4π·area/length²` of 0.8 or more, or, with no closed lane (turbo, tram), when at least three ways in and three ways out are joined with at most one way out missing per way in. Any other prefab is one when such a loop has 0.85 or more and no point nearer its middle than 0.6 of the farthest, it joins at least three arms and it has no spawn points. So a fork named `round` is a junction, and a roundabout named only by its folder is still one.
- **Roundabout exits** (`number_exits`): the nodes of a roundabout are ordered by angle around their middle; the direction round is the direction its turns sweep, so left-hand traffic needs no special case (left-hand traffic itself is unverified). The first exit is the first node after the entry reached going round; a node nobody leaves by is not an exit; a turn that leaves where it entered (turning round) passes every other exit and takes the one after.
- **Roundabouts of several items** (`GraphBuilder::mark_rings`): much of the map builds a roundabout from ordinary junctions and road pieces. A loop of one-way pieces through junctions (a road that is also driven the other way never counts) is one when it is 30 to 800 m round, turns the same way all along (a step may swerve 30 degrees back), has `4π·area/length²` of 0.85 or more (a square block is 0.79), no point nearer its middle than 0.6 of the farthest, and at least three arms.
- **Edge shapes** are simplified to within 0.3 m (`SHAPE_TOLERANCE_M`).

The build prints what it read and left out: counts of roads, one-way roads, prefabs with turns and without lanes, roads with a limit versus class speed, rail roads left out, roundabouts, ferry terminals and how they were joined, and an agreement count between inferred one-way roads and the prefab lanes at their ends.

To inspect a graph build, run `map-check route-components <graph.cabroute>`. The strongly connected components help explain destinations outside the main road network.

## Snapping and map matching

`Router` indexes every shape segment in 128 m grid cells.

- `snap(position, options)`: all edge segments within `radius_m`, nearest first (ties broken by edge id so the same question always gives the same answer). With a heading `[east, south]`, an edge whose direction has a dot product of 0.2 or less with it is rejected, and the rest score `distance + 30 * (1 - dot)`, so a straighter road beats a nearer crossing one.
- `snap_all(position, radius, slack)`: every edge within `slack` of the nearest, which gives both directions of a two-way road and parallel lanes.
- In a yard the truck starts at the nearest gate that leads out (`Router::snap_yard_gate`), however far, whichever way it faces: a road beyond the fence can be nearer, and in a third of 11,835 points tried in the yards of one build the nearest road was not at the gate. This does not hold within 8 m of a road that itself runs over the yard. Everywhere else, and with a graph from before yards were kept, the next rules hold.
- From 2 m/s the server snaps the truck within 40 m using the direction of travel (the heading, flipped in reverse), or within 150 m with no heading when that finds nothing. Slower or standing, it takes the nearest road within 150 m and lets the way the cab faces choose among the edges within 5 m of that distance, so a truck that has stopped is not routed backwards; parked across the road, the nearest stands.
- A road the truck cannot get anywhere from (it leads to fewer than 1,000 vertices: a yard nothing connects to) gives way to the nearest road within 150 m that leads out. A route that begins away from the truck is not treated as left until the truck has reached it, or gets 45 m farther than it was from its start. Until then the road it should begin on is looked for again every 3 s, and the route is worked out anew when that road is more than 10 m nearer to the truck than the route is.
- The truck is not matched to the graph continuously. Progress along an existing route is measured against the route line (`Guide`), not the graph.

## Routing

`Router::route(from, to[])` is A* over vertices with the straight-line distance divided by 33.4 m/s (`FASTEST_MPS`) as the heuristic. It is admissible because no edge costs less per meter. The start edge counts only the part ahead of the truck; each target edge counts only the part before the destination point; a target ahead on the truck's own edge needs no search. On a pier all the ferry and train lines of the terminal lie on one another, so a truck on one of them starts on every line within 10 m, and the search takes the one that leads there, or the end of an incoming one to drive off the pier. At the mouth of a junction (the first 5 m), such as the gate of a company, the search starts on every way through it: the truck has taken none yet, so the way it stands does not choose between left and right. The result is the polyline, its length, its time (the sum of edge costs, penalties included) and `stretches`: where the route runs through anything that is not plain road, in meters along it, with kind and roundabout exit. A pass over a ring of several items is one roundabout stretch from the turn onto it to the turn off it; its exit is the number of places with a way off that the route passes, the one it takes included (0 when it ends on the ring). The edge the truck starts on is not a stretch, unless it is a ferry or train line and the truck is on its first half, at the terminal.

## How far a place is

A distance to a place is never the straight line. `Router::reach_near` gives it for many places at once with one search (Dijkstra, ended when the last of them is reached): the length, over the same edges, of the route that `route_near` finds to each. The road and the ferry and train lines are counted apart (`road_m`, `ferry_m`, and of that `train_m`), because a sum of the two says neither how far there is to drive nor how far to sail: Calais to Dover is 3.3 km of road and 2.7 km of line, 4.0 km in a straight line. A line the truck stands on at the terminal is ahead, one it has come off is road, as for `stretches`. In one base-game build (692,000 vertices) 11 cities all over Europe took 160 ms and the 40 nearest rest places 45 ms.

The app shows the parts side by side, the ferries and the trains by name ("2.5 km road + 2.7 km train"), wherever it says how far something is: a pressed point (`POST /api/v1/navigation/distance`), a search result, a nearest stop, the arrival card, and the stops on the way. A graph without the line kinds does not say which of the two a line is; the app then says "crossing", and so it does where a way has both and the figures are the game's, which do not tell how much is on which. On a pier only the part of the line still ahead counts, and past its middle none.

## Destination

- **Job.** The destination company and city come from the snapshot's `job` as game tokens. `find_place(city, company)` returns that company's depot in that city, else the only depot of that company, else the city center; if none, there is no destination and the route stays idle.
- **Chosen point.** A device sends a point (`PUT /api/v1/navigation/destination`, world meters). It wins over the job and is forgotten on arrival or on `DELETE`. On Android a press and hold on the map shows a pin with a popup, and its **Navigate here** button sends the point, only on the map the game runs and while connected.
- **Stops on the way.** `POST /api/v1/navigation/via` adds a stop before the destination, the job's or a chosen point, after the stops already there; at most 3 (`MAX_VIAS`). The route is one leg to each stop and one to the destination (`Router::route_through`): a leg begins on the road where the last one ended, going on the way it came, or on the nearest road within 150 m that leads out where that one leads nowhere. Progress follows only the leg being driven, because the way on can come back over the same road. A stop is made within 35 m of the end of its leg, whether or not the truck halts, and the legs after it become the route. A stop that was driven past on another road is not made: the route leads back to it until it is reached or removed. With no destination the last stop is it. A new chosen point drops the stops; so does `DELETE` on the destination. While a stop cannot be reached there is no route at all (`no_route`), and the app offers to remove the stop added last. The order is the order of adding: the server does not look for a better one. A stop may carry its `kind`; the app then leaves out what that stop settles (the offer of fuel or rest, and the warnings of too little fuel or sleep before the destination).
- **Where a point is.** `POST /api/v1/navigation/locate` answers with the city whose center item is nearest to a point and the country that city is in (the `country` key of its definition, named as the map labels the country). It is the nearest city, not the one the point lies in: the map has no city outlines, so the app says "Near", however far off the city is, and no distance: it would be a straight line. A country is absent when the graph was built before they were kept. The app asks for a pressed point and for each of the nearest stops, and shows the answer in the popup.
- **Nearest stop.** The server takes the 40 gas stations, rest places, repair services or garages nearest the truck in a straight line and finds the way to each, as to a destination but looking no farther than 300 m from the stop for a road. The straight line only narrows them down; it is not shown and does not rank them. Stops within 150 m of one another are one place (a parking area is listed slot by slot). `POST /api/v1/navigation/stops` answers with the 5 quickest, best first, and chooses nothing; the app shows them one at a time on the map and the driver picks one. `PUT /api/v1/navigation/destination/nearest` keeps the quickest as a chosen point at once (kept for older tablets; the app no longer uses it). A garage is any the player can buy; the game files do not say which are owned, so neither does the app. The app has a button for each kind in its Navigate panel, and offers fuel on the map while the game's low fuel warning is lit, a rest within the last hour before sleep or a mandatory break.
- **Search.** `POST /api/v1/navigation/search` finds cities and company depots whose name and city hold every word of the query, ignoring case and the accents of Latin letters (`crates/map-route/src/search.rs`): cities whose name starts with the query first, then such depots, then the rest, each by how far the way there is (the road and the lines together), those no road leads to last. Of more than 30 matches the 30 are picked by the straight line. The several center items of one city are one result. A city leads to its depot nearest the middle of those items, because a center is often far from any road (886 of 1,168 center items of one build were within 150 m of a road, against 1,869 of 1,899 depots). The app shows a picked result on the map with a popup first, and sends the point with its name as the `label` when the driver presses **Navigate here**. Names are the game's English or default ones.
- The route goes to the nearest road within 1.5 km of the destination point that can be driven to, both ways of it (`Router::route_near`): the road nearest to a city center is often a piece nothing connects to.

## How the server hands a route to the app

`Navigator::observe` runs for every snapshot and is cheap; the search runs on its own thread. See [protocol/lan-api-v1.md](protocol/lan-api-v1.md) for the message fields.

- The route line goes out as a `RouteUpdate` (stream message `navigation.route`, and `GET /api/v1/navigation/route`) when it changes, with a `revision`. Status values: `idle`, `ready`, `no_route`, `no_route_data`.
- Progress (`revision`, remaining distance and time, distance off the line, arrived) rides in every snapshot while a route is active. A client uses it only when the revision matches.
- The server starts with a 2 m simplification tolerance and doubles it while the line has more than 6,000 points and the tolerance is below 500 m. The ends of junction, roundabout, line and U-turn stretches are preserved and sent as indices into the simplified line. The point count can exceed the target, and `stretches` is optional on the wire.
- Graph lookup (`FolderRoutes`): in the maps folder, the file ending `.cabroute` whose header `sourceMapId` equals the snapshot's. It is read on a background thread, one graph at a time (the map asked for last). Until it is loaded, or if there is none, the status is `no_route_data`. The source is asked again every 2 s while there is no graph and every 5 s otherwise; a rebuilt file replaces the one in use and the route is recomputed.

## Distance and time on the panel

The arrival time is the clock time now plus the time left on CabPilot's route. Beside it, for the destination of a job, the app shows the game's GPS distance and time (`navigation.remainingDistanceM` and `remainingTimeS`, the figures on the truck's dashboard; the time is taken to be game time, ASSUMPTION) and says that the time is game time. For a chosen point the game leads nowhere there, so the figures are those of CabPilot's route, in meters on the map, which are many times shorter. Either way a ferry or train is given apart from the road ("4.0 km road + 1050 km ferry"): in the game's figures by the crossings below, in CabPilot's by the length of the line on the map (`ferryDistanceM`). Where the crossings are not known the game's distance stays in one piece. Turn distances are always meters on the map. The game's route may differ from CabPilot's.

Near the end the app counts in one unit. Below 300 m of CabPilot's route the panel shows that route's meters, as the turn card does: the game's figure is scaled (3 times the map in a yard), so the two would disagree on one screen. The destination of a job is reached within 60 m of its point (the PC's own `arrived` is 35 m, and is what clears a chosen point): the point is the company's on the map, and where the load is left is not given by the SDK. Reached, the card and the panel say so with no figures and no warnings; a turn still ahead stays on the card.

While `job.cargoLoaded` is false the game's GPS leads to the load, so its figures are not shown beside the destination (ASSUMPTION).

With the game's figures the app also warns, and is silent about whatever the game does not say:

| Warning | When |
|---|---|
| Delivery deadline | `gameTimeMinutes` plus the time left is after `job.deliveryTimeMinutes` |
| Sleep | the time left by road is more than `vehicle.restStopMinutes` |
| Fuel | the distance left by road is more than `vehicle.fuelRangeKm` |

The game's figures count a ferry or train in full: 1,050 km and 58 h of a way with 5 km of road, in one job from Iceland to Norway. It takes no fuel, and the driver rests aboard (ASSUMPTION: that the game sets `rest.stop` back on a long crossing was read, not measured), so sleep and fuel are judged by the way by road: the game's figures less `route.crossingDistanceM` and `crossingTimeS`, which the PC adds up from the crossings still ahead on CabPilot's route. The deadline is judged by the whole. The details of the fuel and of the times left compare in the same way. The way by road is not known, and sleep and fuel then say nothing, when a line is ahead that the graph has no crossing for (a map built before they were kept) or when the crossings are more than all that is left, which means the game goes another way.

For an electric truck (`vehicle.electric`) the app says battery and kWh in place of fuel and liters.

## Off route and reroute

- A snapshot is matched to the route line (a window of 150 segments from the last position, then the whole line if the best is more than 40 m away). Progress is the distance along the line.
- The route is dropped when the truck has been more than 45 m from the line for 2 s; a new search then starts. Searches start at most once per 3 s and only one runs at a time, so a truck that cannot be placed on a road does not start a search on every snapshot.
- The route is also dropped when the truck drives against it: forward at 3 m/s or more, heading more than 120 degrees away from every part of the route where it is (10 m of slack), for 3 s. Reversing and a paused game do not count. The new search uses the heading, so the new route starts the way the truck is going.
- Arrival is declared within 35 m of the end while no more than 40 m off the line.
- A new destination, a new graph or a map change drops the active route and starts again.

## Time estimate

Time left is the route's total estimated time scaled by the share of its length still ahead (`remaining = time * remaining_m / length_m`). The route time is the sum of edge costs: limit-based speeds from the game's own tables, 20 m/s on lines, 25 s per U-turn, and the penalties above (so a route over hidden roads or service prefabs reads slower than it drives). It is an estimate of the game's limits, not of real driving speed: bends and junctions are not slowed beyond the junction constant.

## Turn by turn

Turns are found in the app (`core/guidance`), from the line and the stretches the PC sent. The PC does not send turn instructions.

**Splits** are found on the PC, which has the roads the route does not take (`crates/map-route/src/forks.rs`). At each vertex of the route with another road out, that road is followed the straightest way for 240 m and the two are compared 120 m on. A side is named when the other road bends at most 35 degrees from the direction of travel and the route at most 50 (a ramp that keeps curving is no turn at its junction), they are 12 m or more apart sideways, and the other road is not the straighter one (by more than 3 degrees), so a motorway exit passed says nothing and one taken does. Where the two bend to opposite sides and the route bends 8 degrees or more, the side is named even so: the road parts, and neither way is straight on. Not splits: a branch that comes back to the route within the distance followed, a roundabout on either way, ways off on both sides at once, and a split within 100 m of the last one.

**From the graph's stretches** (normal case):

- A junction stretch is a turn when the road's direction 30 m before it and 30 m after it differs by 30 degrees or more. Junction stretches less than 30 m apart merge into one, as long as that one reaches no more than 60 m, and unless each turns 30 degrees or more inside itself and they turn opposite ways (a left and then a right would cancel out); those two are then compared over the road between them, or over their own ends where there is under 5 m of it.
- A roundabout stretch is one maneuver with its exit number. A U-turn stretch is one maneuver. Boarding a ferry or a train is a maneuver of its own, named for which it is (a "crossing" when the graph does not say), and lines less than 30 m apart are one, named for the first.
- No maneuver within 20 m of the start or the end, except a ferry or train at the start: a route worked out at the terminal begins with it.
- The size of the change picks the kind: under 60 degrees slight, 60 to 110 turn, 110 to 160 sharp, 160 or more U-turn; the sign gives left or right.
- A bend in open road is never a turn.
- A split the PC named (`forks`) is "keep left" or "keep right", unless another maneuver is within 60 m of it.

**Fallback** when the PC sends no stretches (an older PC): bends of the line. The line is sampled every 5 m; direction is compared over 30 m before and after a 10 m gap; 35 degrees or more is a turn; none within 50 m of the ends; turns at least 60 m apart (the sharper of two closer bends wins).

**Following.** The truck's position is placed along the line by nearest point, searched from 50 m behind to 400 m ahead of the last place first (so a route that returns along the same road does not make the truck jump to the other pass); a truck more than 60 m from the line is off it. While off the route the session says nothing; the PC reroutes and a new revision restarts the session. A maneuver counts as passed 5 m beyond it, but a ferry or train only past the middle of its line, because the line begins at the road and the pier is part of it: until the game has put the truck ashore the card says to board, with no distance.

**Traffic lights.** The graph holds where each way through a junction waits at a light ([game-formats.md](game-formats.md#117-traffic-lights)). A route tells them in meters along it, those within 30 m of the last left out, and `navigation.route` carries them as `lights`. From 500 m before the next one a card under the turn card shows the distance to it. It says nothing of the color or the time left, which the telemetry does not have, and it is not spoken.

**Announcements.** Cues at 800, 300 and 80 m before a maneuver, each once, only at distances that fit the stretch since the previous maneuver (since the landing, after a ferry) (a short stretch gets one cue at its end). The spoken distance is left out for the last cue and for stretches too short to name one. What is announced is data (`Spoken`: turn, exit, distance); the words are in `strings.xml`, one phrase per turn, one whole phrase for each of the first five roundabout exits, a numbered phrase for later ones, and a plural for the distance.

**Language and voice.** Voice is off by default and its toggle is session-only. The app asks Android's `TextToSpeech` engine to use the device language; if that voice is unavailable, it uses both English words and the English voice. See the [Android string resources](../apps/android/README.md#8-strings-and-languages).

The route card shows an arrow, the maneuver and the distance to it, and the destination, distance and time left; a clear button removes a chosen point. Where the route is drawn on the map is described in [apps/android/README.md](../apps/android/README.md).

## Route quality check: `map-check route-sim`

```text
map-check route-sim <graph.cabroute> [--count N] [--seed S] [--save FILE] [--compare FILE]
```

Defaults: 300 pairs, seed 7. Pairs are random companies (any two places if the graph has fewer than two companies), at least 1 km apart, from a small built-in generator, so the pairs depend only on the seed and the graph's places. Start and end are snapped within 150 m with 3 m slack (the server uses 40 m with a heading for the truck; the check has no heading, so it tries up to four start edges). Output:

- routes found, and for each failure its reason: no road within 150 m of the start or the end, start or end outside the main network (by strongly connected component), both, or unexplained;
- length, length over the straight line, ferry and train routes, mean speed, meters a route drives back over road it already drove (retrace), search time;
- the maneuvers the app's rule would announce per 10 km and roundabouts per route (computed with a copy of the app's rule; a check of the rule on real roads, not of the app);
- a census of every company and city: how many have a road within 150 m and how many are in the main network.

`--save` writes one text line per pair (not committed: it depends on the player's game version and mods). `--compare` reads such a file and lists lost and gained routes and routes more than 5 % longer or slower; it exits with 1 when a route that was found is lost. Run it with `--compare` against a saved baseline before accepting a change to the graph builder or the router.

Related subcommands: `route <graph> <recording>` snaps a recorded drive to the graph, compares the road speed with the limit the game reported, and, for a recording that has a job and the game's own `navigation` values, compares the game's distance and time left with the CabPilot route's; `route-cities`, `route-components` and `route-random` are diagnostics (see [development.md](development.md)).

### Measured values (recorded 2026-12-20, base game with DLC maps; not re-run for this document)

| Measure | Value |
|---|---|
| Pairs / seed | 300 / 7 |
| Routes found (baseline) | 217 of 300. A later comparison after excluding railway lanes reported 25 gains and no losses; the table is not a measurement of the current build. |
| Why not found (first measurement) | no road at start 9, at end 9; start outside main network 33, end outside 30, both 1, other 1 |
| Length | median 108 km, 90 % 207 km, longest 315 km |
| Length over straight line (no ferry) | median 1.45, 90 % 1.69, worst 2.54 |
| Mean speed (after limit-based speeds) | median 73 km/h, 10 % 68, 90 % 76 |
| Routes that drive back over their own road more than 20 m | 19 of 217 (8.8 %), worst 1.6 km of 132 km (includes legitimate turn rounds at dead ends) |
| Search time | median about 55 ms (up to 4 starts tried), 90 % 168 ms, slowest 297 ms at first measurement |
| Maneuvers announced | median 1.9 per 10 km, 90 % 4.6, most 7.9 |
| Companies | 1,899; 92.6 % in the main network, 1.4 % with no road within 150 m; the rest sit on a road outside it, almost all on pieces of fewer than 50 vertices |
| Cities | 1,168; 64.5 % in the main network, 23.1 % with no road within 150 m of the center point (first census) |
| Road speed vs the game | on one recorded drive 34 % of 1,567 positions within 5 km/h of the game's reported limit; where the game says 80 the graph says 80; where it says 50 the graph says 60 or 80 (urban limit unavailable) |
| Graph vs recorded drives | 100 % of driven positions within 40 m of a snapped road; routes between points of the drive are 0.99 times the driven length; one-way direction inferred from looks agrees with prefab lanes in 68,507 of 68,629 checks |

The check compares the graph with itself. It says nothing about whether a route is the one the game's GPS would give.

## Known limitations

- **Destination is the company's position, not its entrance.** The position is snapped to the nearest road within 150 m: median 29 m away, 90 % 94 m, 99 % 138 m, 33 % more than 50 m (of 1,759 companies on the main network). The nodes a company item lists are not the entrance (none is a prefab node; medians 43 to 122 m from the position); the yard prefab was not identified. A route can therefore end on a road other than the one that leads in. To judge a change, record a drive with `telemetry-replay record` while the game shows a route to a job and run `map-check route <graph> <recording>`.
- **Places off the main network** (graph pieces a truck cannot enter or leave: likely yards with only one-way lanes in or out, or prefabs with no lanes; cause not confirmed). A route to one ends on the nearest road that can be driven to, up to 1.5 km away, and there is none when no such road is that near. A truck on such a piece is led from the nearest road within 150 m that leads out, and gets no route when there is none.
- **No speed-limit display** and no one-way or restriction data beyond the road look and prefab lanes. Urban limits are not used. Real driving speed is not modeled.
- **Turn restrictions** exist only as the lanes a prefab offers.
- **Turns:** a junction the route goes straight through is not announced; a split the PC does not name (see Splits) can read "bear right" where a ramp's prefab bends slightly; no lanes; no street names (the game's roads have none); a ferry and a train are announced with the same words; the destination label uses the names the game gives the cargo job (in the game's language); where it gives none the game id is made readable (`ger_cargo` is shown as "Ger Cargo").
- **The game's figures leave out the detour to a stop.** They are to the job's destination by the game's own way, so with stops on the way the distance and game time beside it are too short; the arrival time, which is CabPilot's, counts them. A stop is made on the road beside it, not at its pump or bay.
- **Search finds cities and companies only**, not landmarks, dealers or garages (the nearest garages have a button of their own).
- **Ferries** cost only their sailing time at 20 m/s; the choice between a ferry and a long road may differ from the game's. When the game goes by road and CabPilot by ferry, and the way by road is the longer, the sleep and fuel warnings come too late. The time by road is judged as one drive, so with a long crossing in the middle the sleep warning can come though the driver rests aboard.
- **Left-hand traffic** is checked only at roundabouts: in one base-game build every ring in five British cities circulates clockwise and every ring in Paris, Lyon and Berlin the other way. Guidance on British roads was not driven.
