# Companion apps for ETS2 and ATS compared

Four apps that put a map, directions and truck data from Euro Truck Simulator 2 and American Truck Simulator on a second screen: [CabPilot](../README.md), [Truck Dash](https://trucksim-dash.com/), [Truck Nav](https://github.com/Rares-Muntean/TruckNav-Sim) and [TruckSim GPS](https://trucksimgps.com/). They are listed in alphabetical order throughout. The list is not complete: other companions exist, such as Trucky, and being left out says nothing about them.

> [!NOTE]
> This page is kept by the CabPilot project, so it is not an independent review. It compares published facts and gives no scores. Corrections are welcome from anyone, the other projects included.

## Which one fits

| If this matters most | Apps that offer it |
|---|---|
| Installing a released app | Truck Dash, Truck Nav, TruckSim GPS |
| iPhone or iPad | TruckSim GPS (native app); Truck Dash and Truck Nav (browser) |
| Linux gaming PC | CabPilot, Truck Dash; Truck Nav through a community branch |
| Use away from the home network | Truck Dash, TruckSim GPS |
| Driving without internet | CabPilot; Truck Dash in LAN mode; Truck Nav once its map is downloaded |
| Ready-made maps for map mods | TruckSim GPS (the longest list), Truck Nav, Truck Dash |
| A map built from your own mods | CabPilot, Truck Dash |
| Lane guidance | CabPilot, Truck Dash, TruckSim GPS |
| Buttons that control the truck | CabPilot, Truck Dash |
| A full truck dashboard | CabPilot, Truck Dash |
| An encrypted connection on the home network | CabPilot |
| Trip history | Truck Dash |
| Seeing other players | Truck Dash, TruckSim GPS |
| Fully open source | CabPilot, Truck Dash, Truck Nav |

## The apps

### CabPilot

An Android app with a desktop program that builds the map and plans the route on the gaming PC.

- **Strengths:** works entirely on the home network with no account; the map follows the active mods of a profile; lane guidance and a button box.
- **Limits:** pre-alpha with no published release, so you build it yourself; Android only; no use away from home; no multiplayer features or trip history; less tested in American Truck Simulator.

### Truck Dash

A web dashboard that runs in any browser, fed by a small program on the PC through a hosted relay.

- **Strengths:** works on any device with a browser and from any network; button box, convoys, in-game and OBS overlays, and a trip logbook with an optional account; free with no ads.
- **Limits:** use away from home depends on the project's relay; the direct LAN mode has no pairing and is not encrypted; the native Android app is in beta.

### Truck Nav

A GPS-style app that connects to the PC directly and downloads ready-made maps.

- **Strengths:** no account or relay; warnings for fuel, rest and the delivery deadline; map packages for popular mod combinations; a scenic route option; 10 interface languages.
- **Limits:** no lane guidance or button box; you enter the PC's IP address by hand, and the connection is not encrypted; its README calls it work in progress and says that gaps in the map can cause some wrong routes.

### TruckSim GPS

A commercial app for Android, iPhone and iPad, with maps and routes from its own servers.

- **Strengths:** in both app stores; the longest list of map mods, detected from the game profile; voices in 19 languages; TruckersMP and HaulMP players on the map; alerts ahead of speed cameras, railway crossings and tolls.
- **Limits:** needs internet while driving; the free version has ads, a daily route limit and one destination; the app is closed source and collects usage analytics; the home network connection is not encrypted; the gaming PC must run Windows.

| TruckSim GPS plan | Free | Pro |
|---|---|---|
| Routes | Daily limit | Unlimited |
| Stops | One destination | Multiple stops |
| Voices | 1 | 10, with effects |
| Ads | Yes | No |
| Lane guidance, all map mods and DLC | Yes | Yes |

Pro is a subscription bought in the app, which shows the price for your country, or comes with a Patreon membership. The yearly plan starts with 7 free days.

## Side by side

### Price and availability

| | CabPilot | Truck Dash | Truck Nav | TruckSim GPS |
|---|---|---|---|---|
| Price | Free | Free | Free (no price listed) | Free with ads and limits; Pro by subscription |
| Source code | Open, GPL-3.0-or-later | Open, AGPL-3.0 (parts under other licenses) | Open, GPL-3.0 | App closed; PC program open, GPL-3.0 |
| State | Pre-alpha, no published release | Released; native Android app in beta | Released, work in progress | Released |
| Viewing device | Android 8.0 or newer | Any browser; Android 7 or newer | Any browser; Android 7 or newer; an iOS build workflow | Android 7.1 or newer; iOS or iPadOS 15 or newer |
| Gaming PC | Windows; Linux through Proton | Windows; Linux through Proton | Windows; a macOS build workflow; Linux through a community branch | Windows 10 or 11 |

### Connection, maps and data

| | CabPilot | Truck Dash | Truck Nav | TruckSim GPS |
|---|---|---|---|---|
| Joining a device | QR code, then approval on the PC | Short code; in LAN mode the PC's address or its QR code, with no pairing | The PC's IP address | QR code or a short code |
| Encrypted on the home network | Yes, TLS with the PC's key pinned | No, plain HTTP and WebSocket | No, plain WebSocket | No, plain HTTP |
| Away from the home network | No | Yes, through its relay | No | Yes, through its relay, encrypted end to end |
| Internet while driving | Not needed | Needed for the relay; not in LAN mode | Only to download maps and updates | Needed, for routes |
| Source of the map | Built on the PC from the game, DLC and active mods | Prebuilt; optionally built on the PC | Downloaded; ETS2, ATS and 15 mod combinations | Downloaded; 591 map mods and road connections |
| Where the route is computed | On the PC | On the viewing device | On the viewing device | On its servers |
| Account | None | Optional, for trip history | None | Optional; otherwise a guest account is created |
| Leaves the home network | Nothing | Telemetry through the relay; account data and position if shared | Map and update downloads | Route requests, driving distance, game profile data and usage analytics; advertising data on Free |

### Access to the game

Every app installs a telemetry plugin in the game's folder.

| | CabPilot | Truck Dash | Truck Nav | TruckSim GPS |
|---|---|---|---|---|
| Game files it reads | Game archives, mods, profiles, the game log and, when asked for its checkpoints, the latest save | Key bindings, the game log and, for a map built on the PC, archives and mods; the latest save if allowed | None listed | Profiles, saves, mods, settings and logs, as the app asks for them |
| Changes saves or mods | No | No | Not listed | Not listed |
| Sends input to the game | Buttons, through the game's input SDK | Buttons, through the game's input SDK or as key presses | No | Not listed |

### Driving features

| | CabPilot | Truck Dash | Truck Nav | TruckSim GPS |
|---|---|---|---|---|
| Route to the job or a chosen place | Yes | Yes | Yes | Yes |
| Stops on the way | Up to 3 | Yes | Yes | Pro |
| Languages of spoken directions | 4, in the device's voices | 8 | English, recorded clips | 19 |
| Lane guidance | Yes | Yes | No | Yes |
| Route preference | Best, shortest or small roads | Fastest or shortest | Best, shortest or scenic | Not listed |
| Uses the in-game GPS | Its checkpoints, on request, by reading the latest save | Optional, by reading the latest save | No | Takes its waypoint as the destination |
| Dashboard | Full dashboard in two styles, or readings over the map | Full dashboard in several styles, or readings over the map | Cards for speed, fuel, rest, damage and the job | Speed, fuel, gear and compass over the map; a trip card |
| Fuel, rest and deadline warnings | Yes | Yes | Yes | Shown on the trip card; warnings not listed |
| Alerts for the road ahead | No | Distance to the next traffic light and level crossing | No | Speed cameras, speed limit drops, railway crossings, weigh stations, tolls and more |
| Trip history | No | Yes, with an account | No | Summary after each job; history not listed |
| Overlays | No | In the game and for OBS | No | Not listed |
| Buttons for the game | Yes | Yes | No | Not listed |
| Other players on the map | No | TruckersMP, convoys and a public live map | No | TruckersMP, HaulMP and parties of friends |
| Job shown in Discord | No | Yes | Yes | Not listed |
| Interface languages | 4 | 8 | 10 | 18 |

All four plan their own routes, so a route can differ from the one on the game's GPS.

## How this was compared

- None of the apps was run side by side, measured or audited for this page, so it says nothing about route quality, speed or battery use.
- **CabPilot** is described from its own code and documentation, at the revision this page is in. Its maintainers know it better than the others, which is a bias to keep in mind.
- **Truck Dash and Truck Nav** were read from their source and documentation, at revisions `8286d44` (2026-12-25) and `dc9e8ec` (2026-12-11), and the Truck Dash website on 2026-12-26.
- **TruckSim GPS** was read on 2026-12-26 from its website, store page, privacy policy, release notes and the repository of its PC program. Claims about the app itself are the developer's.
- "Not listed" means that those sources do not mention it, not that it is missing.

Apps change, so check with each project before relying on a detail.
