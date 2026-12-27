# Navigation: routes and guidance

CabPilot works out its own route on the PC and sends it to the Android device, which draws it and announces turns. The route is a CabPilot route and can differ from the game's GPS. Everything here is checked against the code unless marked ASSUMPTION; numbers that were measured once say what they were measured on.

Related: wire format in [protocol/lan-api-v1.md](protocol/lan-api-v1.md) (endpoints, `RouteUpdate` and progress), tests in [testing.md](testing.md), tools in [development.md](development.md).

## Summary

| Part | Where | What it does |
|---|---|---|
| Graph builder | `crates/map-build/src/route/` | Turns roads, prefab lanes and ferry/train lines into a directed graph; writes `<package>.pmtiles.cabroute` ([what becomes an edge](../crates/map-build/README.md#what-becomes-an-edge)) |
| Graph, file format, router | `crates/map-route` (std only) | `RouteGraph`, snapping, A*, `Guide` (progress along a route) ([file format](../crates/map-route/README.md#file-format), [routing](../crates/map-route/README.md#routing)) |
| Speed limits | `crates/scs-map/src/speed_limits.rs` | Parses the game's lane speed classes and per-country limits |
| Navigator | `crates/companion-server/src/navigation/` | Per snapshot: loads the graph, picks the destination, searches on a thread, follows and reroutes, fills `route` into snapshots |
| Guidance | `apps/android/core/.../domain/guidance` | Follows the truck along the received line, decides what to show and announce of the turns the PC names |
| Voice and words | `apps/android/app/.../ui/speech/` | Device `TextToSpeech`, phrases from `strings.xml` |
| Quality check | `tools/map-check` ([`route-sim`](../tools/map-check/README.md#route-quality-check-route-sim), `route`) | Repeatable measurement of the graph and router |

The distances and times named below are constants with a comment in those files.

## What a CabPilot route is

- The telemetry SDK does not expose the in-game waypoint or the route line, only the distance, time and speed limit to it. The job's destination is available: the plugin reads the city and company ids (see [telemetry.md](telemetry.md)).
- The checkpoints a player puts on the in-game map are in the game's saves, so CabPilot can lead by them when asked ([Checkpoints of the game](#destination)).
- So the PC computes a route over its own graph of the same roads and junction lanes. The player may follow either route. The app labels the route as CabPilot's.
- A route is only made while the game status is driving or paused (the truck position is needed) and only on a map that has a graph.
- The graph lies beside the package on the PC; the service moves, replaces and deletes the two together. An Android device never downloads it.

## Navigation modes

A route is made in one of three modes, named and described as in the game's own options (Navigation mode). ASSUMPTION: only the description is known, not the game's weights, so a route can differ from the game's in the same mode.

| Mode | Wire | What the route is |
|---|---|---|
| Best (default) | `best` | Quick, but not much longer for it, and with few traffic lights |
| Shortest | `shortest` | The fewest meters. Hidden roads, depots and lanes for small vehicles count as longer than they are, so it does not cut through a yard; that can make it longer than another mode's route |
| Small roads | `small_roads` | Off motorways, and less strictly off expressways, wherever there is another way. A ferry counts as a motorway, so it is not a way to keep off one |

- **One for all.** The mode is chosen in the app's settings and kept by the PC (`navigation.json` in the data folder), because there is one route for all devices. A missing or damaged file means Best. The mode set in the game is not read.
- **A change** goes to every device at once and the route is looked for anew. The nearest stops, the distance to a place and the search use the mode too, so their figures are those of the route that would follow.
- **Times** are real in every mode: the mode chooses the way and does not change how long it takes.

The weights are in [map-route](../crates/map-route/README.md#routing). What they do was measured with `route-sim` on one build with the base game and DLC, over 900 random pairs of companies that were not used to choose the weights (seeds 1001, 2002 and 3003). 839 had a route, the same ones in every mode:

| | Best | Shortest | Small roads |
|---|---|---|---|
| Length of all routes against Best | | 0.6% less | 17% more |
| Time of all routes against Best | | 0.3% more | 26% more |
| Share of the way on highways | 49% | 46% | 22% |
| Traffic lights per route | 6.3 | 8.2 | 18.7 |

Shortest was longer than Best on 76 of the 839, by up to 2.6 km on the map. The longest detour of Small roads was 1.63 times the length of Best, and the slowest took twice its time.

## Snapping and map matching

`Router::snap` finds the edges near a point, nearest first, and with a heading prefers a straighter road to a nearer crossing one. Where a route begins:

- **In the yard it leads to** (the job's company, or a chosen point at its gate) at that gate, however many nearer ones there are (`Router::snap_gate_at`): nothing is left to drive.
- **In a yard** at the nearest gate that leads out (`Router::snap_yard_gate`), however far and whichever way the truck faces: a road beyond the fence can be nearer (in a third of 11,835 points tried in the yards of one build it was). This does not hold within 8 m of a road that itself runs over the yard. Where the road at the gate goes on both ways, the route takes the better one.
- **From 2 m/s** within 40 m by the direction of travel (the heading, flipped in reverse), or within 150 m with no heading when that finds nothing.
- **Slower or standing** on the nearest road within 150 m, and the way the cab faces chooses among the edges within 5 m of that distance, so a truck that has stopped is not routed backwards.
- **Off the network** (a road that leads to fewer than 1,000 vertices) on the nearest road within 150 m that leads out.

A route that begins away from the truck is not treated as left until the truck has reached it, or gets 45 m farther than it was from its start. Until then it is worked out anew when a road to begin on is more than 10 m nearer to the truck than the route is.

The truck is not matched to the graph continuously. Progress is measured against the route line (`Guide`).

## How far a place is

A distance to a place is never the straight line. `Router::reach_near` gives it for many places at once with one search: the length of the route that `route_near` finds to each. The road and the ferry and train lines are counted apart, because a sum says neither how far there is to drive nor how far to sail. In one base-game build (692,000 vertices) 11 cities all over Europe took 160 ms and the 40 nearest rest places 45 ms.

The app shows the parts side by side ("2.5 km road + 2.7 km train") wherever it says how far something is. It says "crossing" where the graph does not say which of the two a line is, or where a way has both and the figures are the game's. On a pier only the part of the line still ahead counts, and past its middle none.

## Destination

The requests are in the [LAN API](protocol/lan-api-v1.md#4-endpoints); how the app offers them is in [Finding a place](../apps/android/README.md#finding-a-place).

- **Cargo or car job.** `find_place(city, company)` returns that company's depot in that city, else the only depot of that company, else the city center; if none, the route stays idle. While `job.cargoLoaded` is false the company and city are the source's, and the route changes to the destination's once it is true (see [telemetry.md](telemetry.md)). A depot's place is the gate of its yard, so the route comes in by the road that leads in. A truck inside the yard has arrived.
- **Coach job.** The route leads to the stop being driven to (`job.coach.next`), one stop at a time: a city's coach station, else the city center, or the stop at a viewpoint. ASSUMPTION: the id of such a tourist stop ends in the name of its viewpoint in the photo album, as in the game's `def/tourist_bus_stop`; only city stops were seen in the running game. Times are worked out with the speed limits for trucks.
- **Chosen point.** A device sends a point. It wins over the job and is forgotten on arrival or when the device clears it.
- **Stops on the way.** At most 3 (`MAX_VIAS`), in the order they were added; the server does not look for a better one. With no destination the last stop is it.
  - The route is one leg to each stop and one to the destination (`Router::route_through`), each beginning on the road where the last one ended, going on the way it came. Progress follows only the leg being driven, because the way on can come back over the same road.
  - A stop is made within 35 m of the end of its leg, whether or not the truck halts. One that was driven past on another road is not made: the route leads back to it until it is reached or removed.
  - A new chosen point drops the stops, and so does clearing the destination. While a stop cannot be reached there is no route at all (`no_route`).
  - A stop may carry its `kind`; the app then leaves out what that stop settles (the offer of fuel or rest, and the warnings of too little fuel or sleep).
- **Checkpoints of the game.** On request (`POST /api/v1/navigation/checkpoints`) the map-build child reads the checkpoints still ahead from the newest save of the running profile ([layout](../crates/scs-vfs/README.md#checkpoints-in-a-saved-game)), and `Navigator::lead_by` leads by way of them in one step, in place of the point and the stops chosen before.
  - The switch **Game checkpoints** in the desktop's Settings (`checkpoints.json`, on by default) allows it. While it is off the answer is 403 `checkpoints_off` and no save is read.
  - A save is the only source, so a checkpoint set after it is not known, and one passed since is still led to. The answer says how old the save is; the app has no way to make the game save but its Quick save button.
  - A checkpoint with no road of the map within 1.5 km is left out. The last of the others is the destination, and the ones before it are stops. Of more than 4 the first 3 and the last are taken.
  - When the last is within 5 m of the job's destination, the job leads there and it stays the job's. ASSUMPTION: the game lists the destination of a job as the last checkpoint; two saves had a company's depot there, but the job was not compared.
  - Not read: the avoid pins, the pins of a Convoy session, and the game's route line, so the way between two checkpoints can differ from the game's.
- **Where a point is.** The city whose center item is nearest, not the one the point lies in, because the map has no city outlines. So the app says "Near", and no distance: it would be a straight line.
- **Nearest stop.** The server takes the 40 of a kind nearest the truck in a straight line, finds the way to each (looking no farther than 300 m from the stop for a road) and offers the 5 that are quickest by those ways. The straight line only narrows them down. Stops within 150 m of one another are one place (a parking area is listed slot by slot). A garage is any the player can buy; the game files do not say which are owned.
- **Search** finds cities, company depots, truck dealers and landmarks whose name and city hold every word of the query, ignoring case and the accents of Latin letters (`crates/map-route/src/search.rs`): cities whose name starts with the query first, then anything else whose name does, then the rest, each by how far the way there is, those no road leads to last. A dealer is named by its brand and a landmark by the game's name for it; one without a name is left out. Their city is the one nearest to them, and a word such as `dealer` or `landmark` (also in Indonesian, German and Portuguese) asks for every one of the kind. A route to one ends on the road nearest to the game's spot for it (ASSUMPTION: for a dealer that is its own way in; not compared by driving). A graph built before they were kept has none until the map is built again. A city leads to its depot nearest the middle of its center items, because a center is often far from any road (886 of 1,168 center items of one build were within 150 m of a road, against 1,869 of 1,899 depots). Names are the game's English or default ones.
- The route goes to the nearest road within 1.5 km of the destination point that can be driven to (`Router::route_near`): the road nearest to a city center is often a piece nothing connects to.

## The trip

A trip is the way to one destination from where it began, over all the routes there (`navigation/trip.rs`). The PC keeps how far of it has been driven and sends that with each route (`trip` in [the route](protocol/lan-api-v1.md#51-the-cabpilot-route)), so the app can show the share done.

- **It begins** when the truck is first seen on the way to a destination: for a job, with the load on board (the way to a load is a trip of its own); for a coach, at each stage; for a chosen point, when it is chosen.
- **A job under way when it is first seen**, because CabPilot was started later or a saved game was loaded, is not at its start. What is behind it is what the game says: `job.plannedDistanceKm` less the game's distance left by road (`route.crossingDistanceM` taken off, as the plan has no ferries), brought to meters on the map by the scale of the road left. It is asked once, as soon as the game gives both figures. Up to a tenth of the plan counts as the start, because the plan and the game's GPS can go different ways. Where the figures are missing (the way to a load, a coach, a chosen point, a map without the lengths of its crossings) the trip begins at 0.
- **It goes on** over new routes, stops on the way and a change of mode. That of a job also waits while a chosen point is led to.
- **What tells one job from the next** is where it leads from and to, and when it is due. When the game's clock goes back, an older save was loaded and the trip begins anew.
- **The share done** counts meters on the map, ferries and trains included, as the line on the map does. It is not the share of the game's own kilometers, and it falls when a new route is longer.

## How the server hands a route to the app

`Navigator::observe` runs for every snapshot and is cheap; the search runs on its own thread. The route line goes out when it changes, with a `revision`, and progress rides in every snapshot ([messages](protocol/lan-api-v1.md#51-the-cabpilot-route)).

- **Simplification** starts at 2 m and doubles while the line has more than 6,000 points and the tolerance is below 500 m. The ends of junction, roundabout, line and U-turn stretches and the places where roundabouts are turned off are preserved and sent as indices into the line.
- **Graph lookup** (`FolderRoutes`): the `.cabroute` in the maps folder whose header `sourceMapId` equals the snapshot's, read on a background thread, one at a time. Until it is loaded, or if there is none of the version the PC reads, the status is `no_route_data`. A rebuilt file replaces the one in use and the route is recomputed.

## Distance and time on the panel

The arrival time is the clock time now plus the time left on CabPilot's route. Beside it:

- **For the destination of a job** the app shows the game's GPS distance and time (the figures on the truck's dashboard; the time is taken to be game time, ASSUMPTION) and says that the time is game time.
- **For a chosen point** the game leads nowhere, so the figures are those of CabPilot's route, in meters on the map, which are many times shorter.
- A ferry or train is given apart from the road ("4.0 km road + 1050 km ferry"). Where the crossings are not known the game's distance stays in one piece.
- Turn distances are always meters on the map.
- **The arrival card** shows the arrival time, the share of the trip done, the destination and the way left. Its details add the arrival and the time left, on the device's clock and, for a job, on the game's: the arrival there is `gameTimeMinutes` plus the game's time left. The days of the game's clock are named from Monday, its first day (ASSUMPTION).
- **Near the end**, below 300 m of CabPilot's route, the panel shows that route's meters, as the turn card does: the game's figure is scaled (3 times the map in a yard), so the two would disagree on one screen.
- **Reached.** The destination of a job is reached within 60 m of its point (the PC's own `arrived` is 35 m, and is what clears a chosen point). The card and the panel then show no figures and no warnings; a turn still ahead stays on the card.
- While `job.cargoLoaded` is false the game's GPS and CabPilot's route both lead to the load, so the figures are those of the way there.

With the game's figures the app also warns, and is silent about whatever the game does not say:

| Warning | When |
|---|---|
| Delivery deadline | `gameTimeMinutes` plus the time left is after `job.deliveryTimeMinutes` |
| Sleep | the time left by road is more than `vehicle.restStopMinutes` |
| Fuel | the distance left by road is more than `vehicle.fuelRangeKm` |

The game's figures count a ferry or train in full: 1,050 km and 58 h of a way with 5 km of road, in one job from Iceland to Norway. It takes no fuel, and the driver rests aboard (ASSUMPTION: that the game sets `rest.stop` back on a long crossing was read, not measured). So sleep and fuel are judged by the way by road: the game's figures less `route.crossingDistanceM` and `crossingTimeS`. They say nothing when a line is ahead that the graph has no crossing for, or when the crossings are more than all that is left, which means the game goes another way.

For an electric truck (`vehicle.electric`) the app says battery and kWh in place of fuel and liters.

## Off route and reroute

- The route is dropped when the truck has been more than 45 m from the line for 2 s, or drives against it for 3 s: forward at 3 m/s or more, heading more than 120 degrees away from every part of the route where it is. Reversing and a paused game do not count. The new search uses the heading, so the new route starts the way the truck is going.
- Searches start at most once per 3 s and only one runs at a time.
- Arrival is declared within 35 m of the end while no more than 40 m off the line.
- A new destination, a new graph or a map change drops the active route and starts again.

## Time estimate

Time left is the route's total estimated time scaled by the share of its length still ahead. The route time is the sum of edge costs: speeds from the game's own limits, 20 m/s on lines, 60 s per U-turn, and the [penalties of the edges](../crates/map-build/README.md#what-becomes-an-edge), so a route over hidden roads or service prefabs reads slower than it drives. It is an estimate of the game's limits, not of real driving speed: bends and junctions are not slowed beyond the junction constant.

## Turn by turn

The PC decides where the route turns, on the whole route line and before it is thinned, so what is told does not depend on how far that had to go. It names the turns (the `stretches` with a bend), the splits and the crossings gone straight over (both sent as `forks`) and the lanes into a junction (`lanes`). The app (`core/domain/guidance`) decides which of them to show and say, and when.

**Splits** (`crates/map-route/src/forks.rs`). At each vertex with another road out, the two are compared 120 m on. A side is named when they are 12 m or more apart, neither is a turning (35 degrees for the other road, 50 for the route) and the route is not the straighter one by more than 3 degrees, so a motorway exit passed says nothing and one taken does. Where the road parts to both sides, the side is named even so. A branch that comes back to the route, a dead end (see below), a roundabout, ways off on both sides at once and a split within 100 m of the last one are not splits. After an exit that is 40 m, as the way off often parts again soon, before the loop of a cloverleaf. For 250 m after an exit a way off to its side is a split even where the route goes straight on past it: a driver just told to exit right would take it, so the route says "keep left". In one ETS2 build (942 routes) the two rules name 0.6 splits per route.

**Steps between carriageways** (`crates/map-route/src/jogs.rs`). Where a road parts into two carriageways, its nodes lie in the middle of the road on one side and on each carriageway on the other, so the edges between them go up to 20 m sideways, there or there and back. Trucks drive straight on. The line of a route leads over such a step at 10 degrees or less where there is room, and what is told is judged by the road before it and after it. A step is known by a corner of 35 degrees or more right where two edges meet, which no lane has, with the same direction (25 degrees) before and after it and no more than 50 m between the two. Where another way goes straight on from there the corner belongs to the route, as at the beginning of a ramp, and stays. In one ATS build (1,020 routes) the steps were told as 0.8 turns and 2 splits per route; in one ETS2 build (942 routes) they made up 0.2 in all.

**Exits.** A split is an exit (`exit` of the fork) where the route leaves a large road that goes on: a motorway, an expressway or a divided road, or any road with two lanes or more that way. The road goes on where more lanes come out than on the route; with one lane each, or unknown lanes, the route has to bend 15 degrees more than the other branch. Two and two lanes are a road that parts. The class of the ramp is not used, as most ramps have that of the road they leave. An exit may bend up to 150 degrees 120 m on, as a loop does, but where a way leaves at a corner (35 degrees or more over the first 60 m) it is a crossing. Over 150 routes on one European map 427 of 852 splits were exits, and over 150 around Reykjavik 7 of 13. The voice of the game was not compared.

**Crossings gone straight over** (`crates/map-route/src/straight.rs`). One is named when the route bends less than 30 degrees over it, or goes straight through it in a bend of the road (see below), and there is

- a traffic light at it and any way off to a side, however short that way is;
- or no light, and a road off to the left and another to the right, each of which goes on for 300 m or more over roads the game's map shows, with no more than 300 m of hidden road on the way.

So a side road passed on an open road says nothing. In one ETS2 build (177 routes) 0.3 were named per 10 km, and in Grand Utopia (199 routes) 0.5.

**Lanes** (`crates/map-route/src/lanes.rs`). The graph holds the lanes at the start of each way through a junction ([how they are read](../crates/map-build/README.md#what-becomes-an-edge)). A junction is named when a truck can go on from some of its lanes and not from others.

- Junctions 300 m or less apart are taken together: of the lanes that are right for the first, those are used that come out in a lane that is right for the next. This holds only where as many lanes come out of the first as go into the next; where none is right for both, the first counts alone.
- Where a road only widens, nothing is shown, but the lanes wanted after it still count for the junction before it.
- A roundabout has its lanes where it is entered, for the exit the route takes. A lane that comes to an exit only by going round again does not lead there: on the way round it would drive more than 1.75 times as far as the nearest lane (`AGAIN`; in one build the lanes that lead there drove at most 1.2 times as far, those that go round again 2.3 times or more). What comes after a roundabout does not narrow its lanes, as there is time to change on the way round.
- Through a roundabout of several items each lane is followed from piece to piece to every way off (`round_lanes.rs`). Where the lanes of two pieces do not fit, none are named.
- A junction with nothing but dead ends beside the route has none, unless a turn or a split follows within 100 m or began within 60 m before it: its lanes would only tell the driver to go on. In two builds this leaves out 5.1 junctions per route (139 routes in ETS2) and 0.5 (199 routes in Grand Utopia).
- Which lane the truck is in is not known, so the app names the lanes to use and never says to move over.

In two builds, over 300 routes each, 40 to 65 junctions per route had lanes to choose from; most are motorway exits and side lanes the route goes straight past.

**Turns** (`crates/map-route/src/turns.rs`, `straight.rs`):

- The PC leaves out a junction in name only, a bend or a widening that the game builds as one: no other way leaves or joins along it but to turn back, and it bends less than 60 degrees. Left in, they were told as "bear left" or "bear right" about twice per route.
- It also leaves out a junction where the road bends less than 60 degrees in all and
  - no other way leaves, as where a ramp joins a road, or every one is a dead end; or
  - the route goes straight through the junction itself (less than 15 degrees inside it), past side roads only. A side road leaves the way through at 45 degrees or more, and the road that leads there by at least 30 degrees more than the route bends, both at its junction and over the 30 m after it. Where the two are closer the road parts, and the turn is told.
- A way is a dead end unless, without turning round, it gets 300 m on over roads the game's map shows, or to a yard, a station, a parking or a ferry, with no more than 300 m of hidden road on the way (`Router::leads_somewhere`). A short road to a depot is therefore none, and a road that only hidden ones go on from is.
- In one ETS2 build (235 routes) these two rules leave out about 2.8 turns per route, in Grand Utopia (397 routes) 0.8, and the dead ends 2.1 and 0.2 splits. In one ETS2 build (942 routes) the junctions with no other way are 0.4 turns per route.
- A junction is a turn when the road's direction 30 m before it and 30 m after it differs by 30 degrees or more: under 60 slight, 60 to 110 turn, 110 to 160 sharp, 160 or more U-turn. Junctions no more than 30 m apart are one, as long as it reaches no more than 60 m and they do not turn opposite ways (a left and then a right would cancel out).
- The game builds whole interchanges as one junction of some hundred meters. In a junction of more than 60 m the turn is where the route begins to turn (`turns_at`): the start of its longest turn to one side, without a swerve or a slight curve before it. Where the ramp leaves the other ways before that and runs on straight for a while, it is where it leaves them (`Router::last_choice`). In one ETS2 build 81 of 2,332 turns (400 routes) are more than 60 m into their junction, up to 381 m. A loop that leaves to the left to come out going right, or the other way round, is told by the side it leaves to (13 of them).
- The lanes of such a turn are those at the start of the junction, as the game says nothing of them further in, but without the ways that have left it before the turn and without the lanes that led only there (`Router::lanes_at_turn`): past a ramp to the right, no arrow points to it any more.
- A roundabout is one maneuver with its exit number, a U-turn is one, and so is boarding a ferry or a train.
- The turn out of a yard and the turn into one are the very ends of a route and are told like any other.
- A bend in open road is never a turn.
- A split is "keep left" or "keep right", and an exit "exit left" or "exit right", unless a turn or a roundabout is within 60 m of it. An exit takes the place of a slight turn to its side there. A crossing is "go straight": it stands in for the next maneuver on the card from 300 m before it until it is passed, and is left out right before or after a maneuver.

**Following.** The truck is placed along the line by nearest point, searched near the last place first, so a route that returns along the same road does not make it jump to the other pass. More than 60 m from the line it is off it, and the session says nothing until a new revision comes. A truck that has not been within 10 m of the line since the route came is on its way to where it begins, as in a yard: the card and the voice then count the straight line to the start and the way from there. A ferry or train counts as passed only past the middle of its line, because the pier is part of it: until then the card says to board, with no distance. A turn, a split and a crossing count as passed where the junction ends, but no more than 60 m after it begins, as an interchange can be one junction of some hundred meters. A roundabout counts as passed where the truck is off it: on the way round the card keeps its exit and shows the distance to that, and nothing is said.

**Traffic lights.** The graph holds where each way through a junction waits at a light ([Traffic lights](../crates/scs-map/README.md#traffic-lights)). From 500 m before the next one the turn card shows the distance to it at its side, or under the words where the card is too narrow; on a small phone with large text a card under the turn does. It says nothing of the color or the time left, which the telemetry does not have, and it is not spoken.

**Lanes on the card.** The lanes share the whole foot of the card. Each is an arrow, forked when it leads more than one way. Those to use are bold on a tint, the others thin and faint, so it does not rest on color. A maneuver shows its lanes from 500 m before it: those of the first of its junctions whose arrows show the way it goes. At a roundabout, where one lane often leads to several exits, the arrow nearest to how far the road turns over it stands out. Lanes that belong to no maneuver, as beside a motorway exit the route goes past, take the place of the next maneuver on the card from 300 m before, as a crossing does, and are not spoken.

**Announcements.** Cues come at 300 m and right before a maneuver, each once, only at distances that fit the stretch since the previous one. The last comes 6 s before it at the speed of the truck, but at 80 m at least and 160 m at most (from 96 km/h), and names no distance. A cue that comes late, as when the app joins on the way, names the true distance to the nearest 50 m, and is left out within 100 m of the next one. A crossing to go straight over has the same cues, and none when it is within 200 m of the last one, as in the blocks of a city. Where a crossing and a turn are due together the crossing is said first, and the voice finishes one announcement before the next. The lanes are named once for each maneuver, with its first cue, and only when those to use lie side by side at the left, at the right or in the very middle. They come after the turn, so the distance is that of the turn ("In 300 meters, turn right. Use the 2 right lanes."). What is announced is data (`Spoken`: turn, exit, distance, lanes, what follows, whether to leave now); the words are in `strings.xml`.

**Leaving a roundabout.** On a roundabout the voice says "Exit now" once, 2 s before the route turns off it at the speed of the truck, but at 12 m at least and 25 m at most, so that the exit before is normally passed. It cuts off what is being said, as it is worth nothing late. It is left out where the route turns off within 30 m of the way in. The PC says where that is (`Stretch.off_m`): the end of the ring for a roundabout of several items, and for one of a single item the end of the longest turn to one side (`turns_off` in `turns.rs`). A single item has no such place for its first exit, nor for a way through that bends less than 30 degrees.

**One right after another.** A maneuver that begins within 100 m of the end of the one before is told with it: on the card as "Then" and its arrow, from 500 m before the first, and in the cues from 300 m on ("In 300 meters, turn right, then bear left"). It still has its own cue once the first is done. The arrival is not told so, nor what comes after a ferry or a train. In two builds 280 of 2,278 maneuvers (70 routes in ETS2) and 594 of 3,462 (199 routes in Grand Utopia) follow that closely.

**Language and voice.** Voice is off by default; the button on the map and the switch in Settings are the same choice, which is kept. The speech engine, its voice and the speed are chosen in [Settings](../apps/android/README.md#7-settings). It speaks the language of the app, which is the device's unless another is chosen in Settings. If the app has no translation to that language, or Android's `TextToSpeech` engine no voice for it, both the words and the voice are English. See the [Android string resources](../apps/android/README.md#9-strings-and-languages).

## Known limitations

- **Destination is a gate of the company's yard, not the place the load is left**, which the SDK does not give. ASSUMPTION: of several gates the one nearest to the company's site is the right one, but one on a hidden road only where no other is, as those roads are often closed; one yard with one gate was compared with the game's own route (2,496 m against the game's 2,528 m). A company without a known gate (none of 1,899 in one ETS2 build, 1 of 2,186 in one ATS build) is led to by the nearest road within 1.5 km that can be driven to, which can be another than the one that leads in. A truck at a loading point that is on no known ground of the yard is taken to be on the nearest road, and can be told to drive round to the gate: so it was at 9 of 1,899 companies in ETS2 and 39 of 2,186 in ATS. To judge a change, record a drive with `telemetry-replay record` while the game shows a route to a job and run `map-check route <graph> <recording>`.
- **Places off the main network** (graph pieces a truck cannot enter or leave; cause not confirmed). A route to one ends on the nearest road that can be driven to, and there is none when no such road is within 1.5 km.
- **Speed limits:** the limit the app shows is the one the game reports; the graph's own limits only set the route's times. Urban limits are not used.
- **Restrictions** exist only as the lanes a prefab offers and the directions of a road look.
- **Turns:** a crossing without a light whose side roads are short is not announced; the junction the truck stands in when the route is found is not told, unless it is in the first 5 m of it; a split the PC does not name can read "bear right" where a ramp's prefab bends slightly; no street names (the game's roads have none). Where the game gives a job's destination no name, its id is made readable (`ger_cargo` is shown as "Ger Cargo").
- **Lanes** come from the paths traffic takes through a prefab, not from the markings painted on the road (the two agreed in play; not measured). A junction whose lanes do not lie side by side in the game's files has none.
- **The game's figures leave out the detour to a stop**, so with stops on the way the distance and game time beside it are too short; the arrival time, which is CabPilot's, counts them. A stop is made on the road beside it, not at its pump or bay.
- **The share done of a job first seen under way** is an estimate: a detour already driven, or a ferry already taken, is not in it, and nor is the start of a job that is less than a tenth done.
- **Search does not find garages or viewpoints** (the nearest garages have a button of their own).
- **Navigation modes** follow the game's description of them, with weights of CabPilot's own ([Navigation modes](#navigation-modes)).
- **Ferries** cost only their sailing time at 20 m/s, so the choice between a ferry and a long road may differ from the game's. When the game goes by road and CabPilot by ferry, and the way by road is the longer, the sleep and fuel warnings come too late. The time by road is judged as one drive, so with a long crossing in the middle the sleep warning can come though the driver rests aboard.
- **Left-hand traffic** is checked only in the graph. Roundabouts: in one base-game build every ring in five British cities circulates clockwise and every ring in Paris, Lyon and Berlin the other way. Lanes: where only an outer lane leaves and the rest go straight on, it is the left one at all 41 such ways in the United Kingdom and the right one at all 545 in France. Over 300 routes, the lanes named for an exit to the right of a roundabout were the right ones at all 48 outside the United Kingdom. Guidance on British roads was not driven.
