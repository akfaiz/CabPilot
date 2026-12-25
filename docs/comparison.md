# Comparison with other companion apps

How CabPilot differs from two other open-source companions for ETS2 and ATS: [Truck Dash](https://github.com/Nethercap/truck-companion) and [Truck Nav](https://github.com/Rares-Muntean/TruckNav-Sim).

The facts about the other two come from the source and documentation of these revisions, read on 2026-12-24; those about CabPilot are of the revision this page is in. None of the three apps was run, measured or audited for this page, and the other two change on their own: check their repositories before relying on a detail.

| Project | Revision | State at that revision |
|---|---|---|
| CabPilot | This one | Pre-alpha, no published release |
| Truck Dash | `a03e382` | Released (PC client 1.5.53), web app live at trucksim-dash.com, native Android app in beta |
| Truck Nav | `dc9e8ec` | Released (0.8.0), described by its README as work in progress |

## In short

| If you want | Look at | Because |
|---|---|---|
| Everything on your home network, with a map built from your own game and mods | CabPilot | No server, account or downloaded map is involved |
| Any browser, access from outside the home network, and social features | Truck Dash | A hosted relay, web app, accounts, convoys and a live map |
| A ready-made map for popular map mods and a GPS-style app with little setup | Truck Nav | Prebuilt map packages downloaded inside the app |

## How they work

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Viewing device | Android 8.0 or newer, native app | Any browser; Android 7 or newer | Any browser; Android 7 or newer; an iOS build workflow |
| PC | Windows; Linux with the game under Proton, such as a Steam Deck | Windows; Linux through Proton | Windows; a macOS build workflow; Linux through a community branch |
| Path of the telemetry | PC to Android device over the LAN | PC to a hosted relay to the browser; optional direct LAN mode | PC to device over the LAN |
| Joining a device | QR code, then approval on the PC | Pairing code through the relay; none in LAN mode | Enter the PC's IP address |
| Transport on the LAN | HTTPS and WebSocket over TLS, with the PC's key pinned | Plain HTTP and WebSocket | Plain HTTP and WebSocket |
| Leaves the home network | Nothing | Telemetry through the relay; account data and position if you share them | Map and update downloads |
| Source of the map | Built on your PC from the base game, DLC and active mods of a profile | Prebuilt variants; optional **Build my map** on your PC | Prebuilt packages for ETS2, ATS and 15 mod combinations |
| Where the route is computed | On the PC | On the viewing device | On the viewing device |
| Telemetry plugin | Its own, on the SCS SDK | Fork of [RenCloud's plugin](https://github.com/RenCloud/scs-sdk-plugin) | RenCloud's plugin |
| What it does with game files | Reads archives, profiles and the game log; writes only its plugin; can press a fixed list of the game's buttons | Writes its plugin; reads key bindings, log, mods and, if allowed, the latest save; can send input to the game | Writes its plugin |
| License | GPL-3.0-or-later | AGPL-3.0 (parts under other licenses) | GPL-3.0 |

CabPilot's boundaries are described in [security.md](security.md).

## Driving features

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Route to the job and to a chosen place, with reroute | Yes | Yes | Yes |
| Stops on the way | Up to 3 | Yes | Yes |
| Spoken directions | Device text-to-speech with a choice of voice, English, Indonesian, German and Brazilian Portuguese | Yes, with a choice of voice | Recorded English clips |
| Lane guidance | Yes | Yes | No |
| Route preference | [Best, shortest or small roads](navigation.md#navigation-modes), as in the game | Fastest or shortest | Best, shortest or scenic |
| Follow the in-game GPS | No | Optional, by reading the latest save | No |
| Buttons for the game | [78 to choose from](security.md#the-button-box), with a light where the game tells the state | Yes | No |
| Interface languages | English, Indonesian, German, Brazilian Portuguese | 8 | 10 |
| Metric and US units | Yes | Yes | Yes |

Truck Dash also has in-game and OBS overlays, convoys, a public live map, TruckersMP players on the map, virtual companies, and an optional account that keeps trips. Truck Dash and Truck Nav can show the current job in Discord. CabPilot has none of these, no published release yet, and no screen on anything other than Android. Plans are in the [roadmap](../README.md#roadmap).

## Map projection

The game world is a flat plane in meters, and MapLibre expects longitude and latitude. Each project converts in its own way.

| | CabPilot | Truck Dash | Truck Nav |
|---|---|---|---|
| Method | Synthetic Web Mercator ([specification](protocol/map-package.md#projection-cabpilot-mercator-v1)) | Lambert conformal conic, onto roughly real geography | Synthetic Web Mercator |
| Sphere radius | 6,378,137 m | 6,370,997 m | 300,000 m |
| Longitude 0, latitude 0 | The center of each package | Real geography | Game `(0, 0)` |
| Constants | Origin and span, in each package's manifest | Per game in the code; Grand Utopia has a variant | One radius for all maps |
| Real base map under the game roads | No | Possible | No |

Truck Dash follows [TruckSim Maps](https://github.com/truckermudgeon/maps): a city lands near its real place, so a real map fits underneath, but the constants belong to particular maps and Britain, drawn at another scale, needs a special case.

CabPilot builds whatever map your mods make, fictional ones included, so its projection has no constants chosen by hand. Land comes from the game's own map picture or from its roads. Only past the edge of that picture, and only where it shows the real world, does [real-world land](map-pipeline.md#the-rest-of-the-world) go on. Britain's scale is dealt with [when the land is fitted](map-pipeline.md#where-the-land-comes-from), not in the projection.
