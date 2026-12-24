# Comparison with other companion apps

How CabPilot differs from two other open-source companions for ETS2 and ATS: [Truck Dash](https://github.com/Nethercap/truck-companion) and [Truck Nav](https://github.com/Rares-Muntean/TruckNav-Sim).

This page describes these revisions, read on 2026-12-24. The other two projects change on their own, so check their repositories before relying on a detail. The facts come from their source and documentation; none of the three apps was run or measured for this page.

| Project | Revision | State at that revision |
|---|---|---|
| CabPilot | `cfa3d35` | Pre-alpha, no published release |
| Truck Dash | `a03e382` | Released (PC client 1.5.53), web app live at trucksim-dash.com, native Android app in beta |
| Truck Nav | `dc9e8ec` | Released (0.8.0), described by its README as work in progress |

## In short

| If you want | Look at | Because |
|---|---|---|
| Everything on your home network, with a map built from your own game and mods | CabPilot | No server, account or downloaded map is involved |
| Any browser, access from outside the home network, and social features | Truck Dash | A hosted relay, web app, accounts, convoys and a live map |
| A ready-made map for popular map mods and a GPS-style app with little setup | Truck Nav | Prebuilt map packages downloaded inside the app |

## Design

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Driving screen | Native Android app | Web app in any browser, a web wrapper for Android, and a native Android app (beta) | One Nuxt web app: browser, Electron on Windows, Capacitor on Android |
| PC side | Rust, GPUI desktop app | Python tray client | Electron app and a prebuilt telemetry server executable |
| Phone side | Kotlin, Compose, MapLibre Native | JavaScript; the native app is Kotlin, Compose, MapLibre Native and runs the web's navigation code in QuickJS | TypeScript, Vue, MapLibre GL JS |
| Path of the telemetry | PC to tablet over the LAN | PC to a hosted relay to the browser; optional direct LAN mode | PC to device over the LAN |
| Internet needed | No | For the relay mode and the hosted maps; LAN mode and downloaded maps work without it | For downloading maps and updates |
| Where the route is computed | On the PC (Rust) | On the viewing device (JavaScript) | On the viewing device (TypeScript web worker) |
| Telemetry plugin | Own Rust plugin on the SCS SDK | Fork of [RenCloud's plugin](https://github.com/RenCloud/scs-sdk-plugin); also reads the standard one | RenCloud's plugin, with `TruckNavTelemetry.exe`, whose source is not in the repository |

## Maps and routing

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Source of the map | Built on your PC from the base game, DLC and active mods of the profile you pick, in load order | Prebuilt variants hosted by the project; optional **Build my map** on your PC | Prebuilt packages for ETS2, ATS and 15 mod combinations |
| Tools behind the map | Own parsers and tiler | [ts-map](https://github.com/dariowouters/ts-map) for tiles, [TruckSim Maps](https://github.com/truckermudgeon/maps) for the graph and for Build my map | TruckSim Maps data, with the road graph corrected by hand in QGIS and scripts |
| A mod combination nobody published | Build it | Build it (separate download, game closed, several GB of memory) | Not supported until a package is published |
| DLC you do not own | Not in the map | Setting to leave it out of routes | Setting to leave it out of routes |

## Map projection

The game world is a flat plane in meters (`x` east, `z` south), and MapLibre expects longitude and latitude. Each project converts in its own way.

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Method | Synthetic Web Mercator | Lambert conformal conic, onto roughly real geography | Synthetic Web Mercator |
| Sphere radius | 6,378,137 m | 6,370,997 m | 300,000 m |
| Where game `(0, 0)` goes | Depends on the package: the center of its extent is at longitude 0, latitude 0 | Set by each game's constants, in Europe or North America | Longitude 0, latitude 0 |
| Constants | Origin and span, stored in each package's manifest | Per game in the code; Grand Utopia has a variant | One radius for both games and all maps |
| Britain's different scale | No special case in the projection | Coordinates west and north of Calais are rescaled by 0.75 | No special case in the projection |
| Real base map under the game roads | Not possible | Possible | Not possible |
| Heading on the map | The game heading | Corrected, as grid north and true north differ | The game heading plus an offset learned while the truck moves |

**CabPilot** ([specification](protocol/map-package.md#projection-cabpilot-mercator-v1)) moves the origin to the center `(cx, cz)` of the package and counts one game meter as one Mercator meter:

```
mx = x - cx                          my = -(z - cz)
lon = degrees(mx / R)                lat = degrees(2 * atan(exp(my / R)) - pi/2)
```

The map stays within about 1.25 degrees of the equator for a 276 km extent, so MapLibre's own distances are within about 0.02 % of game meters. Rust and Kotlin share [test cases](protocol/fixtures/mercator.json).

**Truck Nav** uses the same formulas with `cx = cz = 0` and `R = 300,000`. The drawing is as exact as CabPilot's and needs no per-map data. The radius is about 21 times smaller than the Earth's, so anything that measures distance from longitude and latitude has to use the same radius; its router does.

**Truck Dash** follows [TruckSim Maps](https://github.com/truckermudgeon/maps): it scales game coordinates to about 19 to 20 projected meters per game meter, then applies the inverse conic projection (standard parallels 37° and 65° centered on 50° N, 15° E for ETS2; 33° and 45° centered on 39° N, 96° W for ATS). ETS2 also subtracts an offset first. This puts a city near its real location, so a real map can be drawn underneath and every player of a variant shares one frame. The price is that the constants belong to particular maps, the inverse near Calais has two candidate answers, and a map that is not modelled on Earth gets a position that means nothing.

CabPilot's choice follows from building the map on your PC: the same code has to work for any mod, including fictional land, without constants chosen by hand. Land and sea therefore come from the game's own map picture or from its roads, not from a real map ([map pipeline](map-pipeline.md#where-the-land-comes-from)). That step, not the projection, is where CabPilot deals with Britain being drawn at a different scale.

In all three, routes are computed on the game's plane or in a form that reproduces it.

## Driving features

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Route to the job and to a chosen place | Yes | Yes | Yes |
| Stops on the way | Up to 3 | Yes | Yes |
| Reroute when off the route | Yes | Yes | Yes |
| Spoken directions | Device text-to-speech, English and Indonesian | Yes, with a choice of voice | Recorded English clips |
| Lane guidance | No | Yes | No |
| Route preference | None | Fastest or shortest | Best, shortest or scenic |
| Follow the in-game GPS | No | Optional, by reading the latest save | No |
| Instruments | Speed and limit, RPM, gear, fuel, rest, damage, job; map layouts or a full dashboard | Dashboard panels in several styles (the native app has the Modern one) | Cards for speed, job, cargo, rest, damage and vehicle |
| Interface languages | English, Indonesian | 8 | 10 |
| Metric and US units | Yes | Yes | Yes |

## Beyond the dashboard

Truck Dash has much that the other two do not: buttons that send commands to the game, an in-game overlay and an OBS overlay, convoys, a public live map, TruckersMP players on the map, virtual companies, and an optional account that keeps trips and statistics on its server. Truck Dash and Truck Nav can show the current job in Discord. CabPilot has none of these.

## Network, privacy and game files

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Joining a device | QR code, then approval on the PC | Pairing code through the relay; no pairing in LAN mode | Enter the PC's IP address |
| Live telemetry | WebSocket | WebSocket, through the relay or direct in LAN mode | WebSocket |
| Transport on the LAN | HTTPS and WebSocket over TLS, with the PC's key pinned | Plain HTTP and WebSocket; the data socket refuses web pages of other origins | Plain HTTP and WebSocket |
| Leaves the home network | Nothing | Telemetry through the relay; account data if you link one; position if you share it | Map and update downloads |
| What it does with game files | Reads archives, profiles and the game log; writes only its plugin | Writes its plugin; reads key bindings, the game log and mods, and the latest save if allowed; can send input to the game | Writes its plugin |

CabPilot's boundaries are described in [security.md](security.md). Neither of the other projects was audited for this page.

## Platforms and licenses

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| PC | Windows; Linux with the game under Proton (not yet tried on a Steam Deck) | Windows; Linux through Proton | Windows; a macOS build workflow; Linux through a community branch |
| Viewing device | Android 8.0 or newer | Any browser; Android 7 or newer for the native app | Any browser; Android 7 or newer; an iOS build workflow |
| License | GPL-3.0-or-later | AGPL-3.0 (map builder GPL-3.0-or-later, plugin MIT; name, logo and map data excluded) | GPL-3.0 |

## Where CabPilot is behind

The other projects do these today and CabPilot does not:

- A published release with a download, and updates from inside the app.
- Lane guidance (Truck Dash).
- A choice between route preferences.
- Following the route set in the game's own GPS (Truck Dash, from the save).
- A screen on anything other than Android.
- More than two interface languages.

The plans for some of these are in the [roadmap](../README.md#roadmap).
