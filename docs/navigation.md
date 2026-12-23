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
| Quality check | `tools/map-check` ([`route-sim`](../tools/map-check/README.md#route-quality-check-route-sim), `route`) | Repeatable measurement of the graph and router |

## What a CabPilot route is

- The telemetry SDK does not expose the in-game waypoint or the route line. `truck.navigation.*` carries only distance, time and speed limit to it. The job's destination is available: the plugin reads the job's source and destination city and company ids (see [telemetry.md](telemetry.md)).
- So the PC computes a route over its own graph of the same roads and junction lanes. The player may follow either route. The app labels the route as CabPilot's.
- The distance and time left of a job are shown as the game counts them, which is not the route's scale ([below](#distance-and-time-on-the-panel)).
- A route is only made while the game status is driving or paused (the truck position is needed) and only on a map that has a graph (below).

## The route graph

File: `<package>.pmtiles.cabroute`, written by `map-build build` beside the package. The service moves, replaces and deletes it together with its package (`companion-service`, `map_build.rs`). A tablet never downloads it.

The file format is in [map-route](../crates/map-route/README.md#file-format), and how roads, junctions and lines become edges is in [map-build](../crates/map-build/README.md#what-becomes-an-edge).

## Snapping and map matching

`Router` indexes every shape segment in 128 m grid cells.

- `snap(position, options)`: all edge segments within `radius_m`, nearest first (ties broken by edge id so the same question always gives the same answer). With a heading `[east, south]`, an edge whose direction has a dot product of 0.2 or less with it is rejected, and the rest score `distance + 30 * (1 - dot)`, so a straighter road beats a nearer crossing one.
- `snap_all(position, radius, slack)`: every edge within `slack` of the nearest, which gives both directions of a two-way road and parallel lanes.
- In a yard the truck starts at the nearest gate that leads out (`Router::snap_yard_gate`), however far, whichever way it faces: a road beyond the fence can be nearer, and in a third of 11,835 points tried in the yards of one build the nearest road was not at the gate. This does not hold within 8 m of a road that itself runs over the yard. Everywhere else the next rules hold.
- From 2 m/s the server snaps the truck within 40 m using the direction of travel (the heading, flipped in reverse), or within 150 m with no heading when that finds nothing. Slower or standing, it takes the nearest road within 150 m and lets the way the cab faces choose among the edges within 5 m of that distance, so a truck that has stopped is not routed backwards; parked across the road, the nearest stands.
- A road the truck cannot get anywhere from (it leads to fewer than 1,000 vertices: a yard nothing connects to) gives way to the nearest road within 150 m that leads out. A route that begins away from the truck is not treated as left until the truck has reached it, or gets 45 m farther than it was from its start. Until then the road it should begin on is looked for again every 3 s, and the route is worked out anew when that road is more than 10 m nearer to the truck than the route is.
- The truck is not matched to the graph continuously. Progress along an existing route is measured against the route line (`Guide`), not the graph.

How `Router::route` searches is in [map-route](../crates/map-route/README.md#routing).

## How far a place is

A distance to a place is never the straight line. `Router::reach_near` gives it for many places at once with one search (Dijkstra, ended when the last of them is reached): the length, over the same edges, of the route that `route_near` finds to each. The road and the ferry and train lines are counted apart (`road_m`, `ferry_m`, and of that `train_m`), because a sum of the two says neither how far there is to drive nor how far to sail: Calais to Dover is 3.3 km of road and 2.7 km of line, 4.0 km in a straight line. A line the truck stands on at the terminal is ahead, one it has come off is road, as for `stretches`. In one base-game build (692,000 vertices) 11 cities all over Europe took 160 ms and the 40 nearest rest places 45 ms.

The app shows the parts side by side, the ferries and the trains by name ("2.5 km road + 2.7 km train"), wherever it says how far something is: a pressed point (`POST /api/v1/navigation/distance`), a search result, a nearest stop, the arrival card, and the stops on the way. A graph without the line kinds does not say which of the two a line is; the app then says "crossing", and so it does where a way has both and the figures are the game's, which do not tell how much is on which. On a pier only the part of the line still ahead counts, and past its middle none.

## Destination

The requests are in the [LAN API](protocol/lan-api-v1.md#4-endpoints); how the app offers them is in [Finding a place](../apps/android/README.md#finding-a-place).

- **Cargo or car job.** The destination company and city come from the snapshot's `job` as game tokens. `find_place(city, company)` returns that company's depot in that city, else the only depot of that company, else the city center; if none, there is no destination and the route stays idle. A depot's place is the gate of its yard (see [map-build](../crates/map-build/README.md)), so the route comes in by the road that leads in, not by a nearer one beyond the fence. A truck inside the yard has arrived.
- **Coach job.** The route leads to the stop being driven to (`job.coach.next`), one stop at a time. `find_coach_stop` returns a city's coach station, else the city center, or the stop at a viewpoint for a stop that is not a city's. ASSUMPTION: the id of such a tourist stop ends in the name of its viewpoint in the photo album, as in the game's `def/tourist_bus_stop`; only city stops were seen in the running game. Times are worked out with the speed limits for trucks.
- **Chosen point.** A device sends a point. It wins over the job and is forgotten on arrival or when the device clears it.
- **Stops on the way.** A device can add a stop before the destination, the job's or a chosen point, after the stops already there; at most 3 (`MAX_VIAS`). With no destination the last stop is it.
  - *Legs.* The route is one leg to each stop and one to the destination (`Router::route_through`). A leg begins on the road where the last one ended, going on the way it came, or on the nearest road within 150 m that leads out where that one leads nowhere. Progress follows only the leg being driven, because the way on can come back over the same road.
  - *Made.* A stop is made within 35 m of the end of its leg, whether or not the truck halts, and the legs after it become the route. A stop that was driven past on another road is not made: the route leads back to it until it is reached or removed.
  - *Dropped.* A new chosen point drops the stops; so does clearing the destination. While a stop cannot be reached there is no route at all (`no_route`), and the app offers to remove the stop added last.
  - *Order.* The order is the order of adding: the server does not look for a better one.
  - *Kind.* A stop may carry its `kind`; the app then leaves out what that stop settles (the offer of fuel or rest, and the warnings of too little fuel or sleep before the destination).
- **Where a point is.** The answer is the city whose center item is nearest to the point, and that city's country, named as the map labels it. It is the nearest city, not the one the point lies in, because the map has no city outlines; so the app says "Near", however far off the city is, and no distance: it would be a straight line.
- **Nearest stop.** The server takes the 40 gas stations, rest places, repair services or garages nearest the truck in a straight line and finds the way to each, as to a destination but looking no farther than 300 m from the stop for a road. The straight line only narrows them down; it is not shown and does not rank them. Stops within 150 m of one another are one place (a parking area is listed slot by slot).
  - The 5 quickest are offered, best first, and the driver picks one: nothing is chosen for them.
  - A garage is any the player can buy; the game files do not say which are owned, so neither does the app.
- **Search** finds cities and company depots whose name and city hold every word of the query, ignoring case and the accents of Latin letters (`crates/map-route/src/search.rs`): cities whose name starts with the query first, then such depots, then the rest, each by how far the way there is (the road and the lines together), those no road leads to last. Of more than 30 matches the 30 are picked by the straight line. The several center items of one city are one result. A city leads to its depot nearest the middle of those items, because a center is often far from any road (886 of 1,168 center items of one build were within 150 m of a road, against 1,869 of 1,899 depots). Names are the game's English or default ones.
- The route goes to the nearest road within 1.5 km of the destination point that can be driven to, both ways of it (`Router::route_near`): the road nearest to a city center is often a piece nothing connects to.

## How the server hands a route to the app

`Navigator::observe` runs for every snapshot and is cheap; the search runs on its own thread. See [protocol/lan-api-v1.md](protocol/lan-api-v1.md) for the message fields.

- The route line goes out as a `RouteUpdate` (stream message `navigation.route`, and `GET /api/v1/navigation/route`) when it changes, with a `revision`. Status values: `idle`, `ready`, `no_route`, `no_route_data`.
- Progress (`revision`, remaining distance and time, distance off the line, arrived) rides in every snapshot while a route is active. A client uses it only when the revision matches.
- The server starts with a 2 m simplification tolerance and doubles it while the line has more than 6,000 points and the tolerance is below 500 m. The ends of junction, roundabout, line and U-turn stretches are preserved and sent as indices into the simplified line. The point count can exceed the target, and `stretches` is optional on the wire.
- Graph lookup (`FolderRoutes`): in the maps folder, the file ending `.cabroute` whose header `sourceMapId` equals the snapshot's. It is read on a background thread, one graph at a time (the map asked for last). Until it is loaded, or if there is none of the version the PC reads, the status is `no_route_data`. The source is asked again every 2 s while there is no graph and every 5 s otherwise; a rebuilt file replaces the one in use and the route is recomputed.

## Distance and time on the panel

The arrival time is the clock time now plus the time left on CabPilot's route. Beside it, for the destination of a job, the app shows the game's GPS distance and time (`navigation.remainingDistanceM` and `remainingTimeS`, the figures on the truck's dashboard; the time is taken to be game time, ASSUMPTION) and says that the time is game time. For a chosen point the game leads nowhere there, so the figures are those of CabPilot's route, in meters on the map, which are many times shorter. Either way a ferry or train is given apart from the road ("4.0 km road + 1050 km ferry"): in the game's figures by the crossings below, in CabPilot's by the length of the line on the map (`ferryDistanceM`). Where the crossings are not known the game's distance stays in one piece. Turn distances are always meters on the map. The game's route may differ from CabPilot's.

Near the end the app counts in one unit. Below 300 m of CabPilot's route the panel shows that route's meters, as the turn card does: the game's figure is scaled (3 times the map in a yard), so the two would disagree on one screen. The destination of a job is reached within 60 m of its point (the PC's own `arrived` is 35 m, and is what clears a chosen point): the point is the gate of the company's yard, and where the load is left is not given by the SDK. Reached, the card and the panel say so with no figures and no warnings; a turn still ahead stays on the card.

While `job.cargoLoaded` is false the game's GPS leads to the load, so its figures are not shown beside the destination (ASSUMPTION).

With the game's figures the app also warns, and is silent about whatever the game does not say:

| Warning | When |
|---|---|
| Delivery deadline | `gameTimeMinutes` plus the time left is after `job.deliveryTimeMinutes` |
| Sleep | the time left by road is more than `vehicle.restStopMinutes` |
| Fuel | the distance left by road is more than `vehicle.fuelRangeKm` |

The game's figures count a ferry or train in full: 1,050 km and 58 h of a way with 5 km of road, in one job from Iceland to Norway. It takes no fuel, and the driver rests aboard (ASSUMPTION: that the game sets `rest.stop` back on a long crossing was read, not measured), so sleep and fuel are judged by the way by road: the game's figures less `route.crossingDistanceM` and `crossingTimeS`, which the PC adds up from the crossings still ahead on CabPilot's route. The deadline is judged by the whole. The details of the fuel and of the times left compare in the same way. The way by road is not known, and sleep and fuel then say nothing, when a line is ahead that the graph has no crossing for or when the crossings are more than all that is left, which means the game goes another way.

For an electric truck (`vehicle.electric`) the app says battery and kWh in place of fuel and liters.

## Off route and reroute

- A snapshot is matched to the route line (a window of 150 segments from the last position, then the whole line if the best is more than 40 m away). Progress is the distance along the line.
- The route is dropped when the truck has been more than 45 m from the line for 2 s; a new search then starts. Searches start at most once per 3 s and only one runs at a time, so a truck that cannot be placed on a road does not start a search on every snapshot.
- The route is also dropped when the truck drives against it: forward at 3 m/s or more, heading more than 120 degrees away from every part of the route where it is (10 m of slack), for 3 s. Reversing and a paused game do not count. The new search uses the heading, so the new route starts the way the truck is going.
- Arrival is declared within 35 m of the end while no more than 40 m off the line.
- A new destination, a new graph or a map change drops the active route and starts again.

## Time estimate

Time left is the route's total estimated time scaled by the share of its length still ahead (`remaining = time * remaining_m / length_m`). The route time is the sum of edge costs: limit-based speeds from the game's own tables, 20 m/s on lines, 60 s per U-turn, and the [penalties of the edges](../crates/map-build/README.md#what-becomes-an-edge) (so a route over hidden roads or service prefabs reads slower than it drives). It is an estimate of the game's limits, not of real driving speed: bends and junctions are not slowed beyond the junction constant.

## Turn by turn

Turns are found in the app (`core/guidance`), from the line and the stretches the PC sent. The PC does not send turn instructions.

**Splits** are found on the PC, which has the roads the route does not take (`crates/map-route/src/forks.rs`). At each vertex of the route with another road out, that road is followed the straightest way for 240 m and the two are compared 120 m on. A side is named when all of these hold:

- the other road bends at most 35 degrees from the direction of travel and the route at most 50 (a ramp that keeps curving is no turn at its junction);
- they are 12 m or more apart sideways;
- the other road is not the straighter one (by more than 3 degrees), so a motorway exit passed says nothing and one taken does. Where the two bend to opposite sides and the route bends 8 degrees or more, the side is named even so: the road parts, and neither way is straight on.

Not splits: a branch that comes back to the route within the distance followed, a roundabout on either way, ways off on both sides at once, and a split within 100 m of the last one.

**Crossings gone straight over** are found on the PC too (`crates/map-route/src/straight.rs`) and sent among the `forks` with the side `straight`. Junctions less than 30 m apart are one crossing, as long as it reaches no farther than 60 m, and the route goes straight over it when it bends less than 30 degrees from 30 m before it to 30 m after it. One is named when there is

- a traffic light at it and any way off to a side (45 degrees or more), however short that way is;
- or no light, and a road off to the left and another to the right, each of which goes on for 300 m or more.

So a side road passed on an open road says nothing. The place is the light, where there is one, because a junction can begin 30 m before it. A crossing within 100 m of a split or of the last one named is left out. In two builds, over 250 routes each, 0.9 (ETS2) and 1.6 (ATS) were named per 10 km, and of the lights on the way about 5% (73 of 1,526 and 104 of 2,190) had no split, crossing or turn beside them.

**From the graph's stretches** (normal case):

- The PC leaves out a crossing that is a junction in name only, a bend or a widening of the road that the game builds as one: no other way leaves or joins along it but to turn back, and it bends less than 60 degrees. Left in, they were told as "bear left" or "bear right" about twice per route. A corner is told even where it is the only way.
- A junction stretch is a turn when the road's direction 30 m before it and 30 m after it differs by 30 degrees or more. Junction stretches less than 30 m apart merge into one, as long as that one reaches no more than 60 m, and unless each turns 30 degrees or more inside itself and they turn opposite ways (a left and then a right would cancel out); those two are then compared over the road between them, or over their own ends where there is under 5 m of it.
- A roundabout stretch is one maneuver with its exit number. A U-turn stretch is one maneuver. Boarding a ferry or a train is a maneuver of its own, named for which it is (a "crossing" when the graph does not say), and lines less than 30 m apart are one, named for the first.
- The turn out of a yard and the turn into one are the very ends of a route, and are told like any other: where there is no road before or after the junction to look at, its own first or last 3 m give the direction. Only a place to turn round, a split and a crossing to go straight over are left out within 20 m of the start, and the first two within 20 m of the end.
- The size of the change picks the kind: under 60 degrees slight, 60 to 110 turn, 110 to 160 sharp, 160 or more U-turn; the sign gives left or right.
- A bend in open road is never a turn.
- A split the PC named (`forks`) is "keep left" or "keep right", unless another maneuver is within 60 m of it.
- A crossing the PC named is "go straight". It is no maneuver of its own but stands in for the next one on the card, from 300 m before it until it is passed, and is left out less than 100 m before a maneuver or 60 m after one.

**Following.** The truck's position is placed along the line by nearest point, searched from 50 m behind to 400 m ahead of the last place first (so a route that returns along the same road does not make the truck jump to the other pass); a truck more than 60 m from the line is off it. While off the route the session says nothing; the PC reroutes and a new revision restarts the session. A truck that has not been within 10 m of the line since the route came is on its way to where it begins, as in a yard, and not off it: the card and the voice then count the straight line to the start and the way from there. The nearest part of the line would not do, as from a yard it can be the road beyond the fence. This holds from up to 500 m, until the truck is 45 m farther from the start than it was; the same route sent again meanwhile is not announced again. A maneuver counts as passed 5 m beyond it, but a ferry or train only past the middle of its line, because the line begins at the road and the pier is part of it: until the game has put the truck ashore the card says to board, with no distance.

**Traffic lights.** The graph holds where each way through a junction waits at a light ([Traffic lights](../crates/scs-map/README.md#traffic-lights)). A route tells them in meters along it, those within 30 m of the last left out, and `navigation.route` carries them as `lights`. From 500 m before the next one a card under the turn card shows the distance to it. It says nothing of the color or the time left, which the telemetry does not have, and it is not spoken.

**Announcements.** Cues at 800, 300 and 80 m before a maneuver, each once, only at distances that fit the stretch since the previous maneuver (since the landing, after a ferry) (a short stretch gets one cue at its end). A crossing to go straight over has cues at 300 and 80 m, and none when it is within 200 m of the last one, as in the blocks of a city: that is the same way on. The turns are announced as if the crossings were not there; where a crossing and a turn are due together the crossing is said first, and the voice finishes one announcement before the next. The spoken distance is left out for the last cue and for stretches too short to name one. What is announced is data (`Spoken`: turn, exit, distance); the words are in `strings.xml`, one phrase per turn, one whole phrase for each of the first five roundabout exits, a numbered phrase for later ones, and a plural for the distance.

**Language and voice.** Voice is off by default and its toggle is session-only. The app asks Android's `TextToSpeech` engine to use the device language; if that voice is unavailable, it uses both English words and the English voice. See the [Android string resources](../apps/android/README.md#9-strings-and-languages).

The route card shows an arrow, the maneuver and the distance to it, and the destination, distance and time left; a clear button removes a chosen point. Where the route is drawn on the map is described in [apps/android/README.md](../apps/android/README.md).

## Known limitations

- **Destination is a gate of the company's yard, not the place the load is left.** The SDK does not give that place. ASSUMPTION: of several gates the one nearest to the company's site is the right one; one yard with one gate was compared with the game's own route (2,496 m against the game's 2,528 m). A company without a known gate (289 of 1,899 in one ETS2 build, 234 of 2,186 in one ATS build: yards with lanes of their own, or with no road at their nodes) is led to by the nearest road within 1.5 km of its site that can be driven to, which can be another than the one that leads in. To judge a change, record a drive with `telemetry-replay record` while the game shows a route to a job and run `map-check route <graph> <recording>`.
- **Places off the main network** (graph pieces a truck cannot enter or leave: likely yards with only one-way lanes in or out, or prefabs with no lanes; cause not confirmed). A route to one ends on the nearest road that can be driven to, up to 1.5 km away, and there is none when no such road is that near. A truck on such a piece is led from the nearest road within 150 m that leads out, and gets no route when there is none.
- **Speed limits:** the limit the app shows is the one the game reports; the graph's own limits only set the route's times. Urban limits are not used, and real driving speed is not modeled. There is no one-way or restriction data beyond the road look and prefab lanes.
- **Turn restrictions** exist only as the lanes a prefab offers.
- **Turns:** a junction the route goes straight through is announced only as [above](#turn-by-turn), so a crossing without a light whose side roads are short is not; the junction the truck stands in when the route is found is not told, unless it is in the first 5 m of it; a split the PC does not name (see Splits) can read "bear right" where a ramp's prefab bends slightly; no lanes; no street names (the game's roads have none); the destination label uses the names the game gives the cargo job (in the game's language); where it gives none the game id is made readable (`ger_cargo` is shown as "Ger Cargo").
- **The game's figures leave out the detour to a stop.** They are to the job's destination by the game's own way, so with stops on the way the distance and game time beside it are too short; the arrival time, which is CabPilot's, counts them. A stop is made on the road beside it, not at its pump or bay.
- **Search finds cities and companies only**, not landmarks, dealers or garages (the nearest garages have a button of their own).
- **Ferries** cost only their sailing time at 20 m/s; the choice between a ferry and a long road may differ from the game's. When the game goes by road and CabPilot by ferry, and the way by road is the longer, the sleep and fuel warnings come too late. The time by road is judged as one drive, so with a long crossing in the middle the sleep warning can come though the driver rests aboard.
- **Left-hand traffic** is checked only at roundabouts: in one base-game build every ring in five British cities circulates clockwise and every ring in Paris, Lyon and Berlin the other way. Guidance on British roads was not driven.
