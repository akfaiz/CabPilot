# CabPilot for Android

The Kotlin and Jetpack Compose client shows live telemetry, offline maps and turn-by-turn guidance. `app` holds the Android UI and `core` is the Kotlin/JVM client library.

- [Build, test and check dependencies](../../docs/development.md#build)
- [Run on an emulator without the game](../../docs/development.md#working-without-the-game)
- [Desktop–Android protocol](../../docs/protocol/lan-api-v1.md)

The tablet app pairs with the PC, shows live truck data, and draws the truck on an offline map package that the PC built. Related: [security.md](../../docs/security.md) (pairing, pinning, input limits), [navigation.md](../../docs/navigation.md) (routing and guidance logic), [map-pipeline.md](../../docs/map-pipeline.md) (how the package is built), [telemetry.md](../../docs/telemetry.md), [development.md](../../docs/development.md), [testing.md](../../docs/testing.md), [protocol/lan-api-v1.md](../../docs/protocol/lan-api-v1.md).

The app is designed for a landscape tablet mounted in the truck and also supports portrait.

## 1. Modules and toolchain

| Module | Role |
|---|---|
| `:core` | Pure Kotlin/JVM, no Android classes. Three packages that depend inward only (`LayeringTest` checks it): `domain` (protocol models, pairing link, `PairedServer`/`PairedSession`, `ConnectionManager`, discovery rules, telemetry tracker, map manifest and projection, guidance, and the ports `CredentialRepository`, `LanApi`, `ServerFinder`), `data` (the OkHttp `LanClient`, pinned trust, map library and files, PMTiles), `presentation` (display text, map notices, route on map, vector style). JVM unit tests plus a cross-language test against the real Rust `serve` example. Shared fixtures come from `docs/protocol/fixtures`. |
| `:app` | Compose UI, Android integration (Keystore, NSD, camera, TTS, MapLibre), ViewModels, resources. Packages by feature: `connection`, `maps`, `settings`, `data` (`CredentialStore`), `ui`. `CabPilotApp` owns an `AppContainer` that builds the dependencies once; `AppViewModelFactory` gives the ViewModels their interfaces through the constructor, so they run on the JVM with fakes. Screens receive `PairedInfo` (no key pin, no token); `UiLayerTest` keeps credentials and network types out of `ui`. The debug source set also holds a developer activity that loads a side-loaded package; it is not in release builds. |

Application id: `com.akfaiz.cabpilot`. SDK requirements and app version are defined in [the app build file](app/build.gradle.kts); dependency versions are in [the Gradle catalog](gradle/libs.versions.toml).

Strictness: lint treats warnings as errors; `:core` compiles with all warnings as errors. Release builds use R8 (keeping `androidx`, `kotlin`, `kotlinx` package scopes). App bundle language splits are disabled (`bundle.language.enableSplit=false`) because voice guidance may need both string sets.

## 2. Manifest and permissions

| Permission | Why |
|---|---|
| `INTERNET` | Talk to the PC (private network only; cleartext is disabled). |
| `ACCESS_LOCAL_NETWORK` | Required on Android 17 (SDK 37) for any LAN traffic, including NSD. The app checks it before every network action. |
| `CAMERA` (feature not required) | Scan the pairing QR. Devices without a camera can paste the link instead. |

`MainActivity` is exported, `singleTask`, and handles `cabpilot://pair` VIEW intents. Backup and device transfer are excluded (see [security.md](../../docs/security.md)).

## 3. Screens and navigation

State order in `AppRoot` decides what the user sees; there is no navigation graph library.

| Order | Screen | When |
|---|---|---|
| 1 | Opening | startup, while the map last opened is checked: blank, and "Opening…" after 0.4 s |
| 2 | Confirm pairing | a scanned or opened link is waiting; shows the PC name and address and a Pair button |
| 3 | Scan | camera preview; reports the first QR text once; never logs it |
| 4 | Settings | opened from onboarding, the permission screen, the map, or the map library while it is Home |
| 5 | Onboarding | first run (not paired): title, three numbered steps (open Devices on the PC, Add device, scan), "same Wi-Fi" note, Scan button, a "No camera?" section with link and optional PC address fields, and a Settings button so the language can be changed before pairing |
| 6 | Permission | local-network permission not granted (SDK 37 and later); checked again when the app returns to the foreground |
| 7 | Pair again | terminal link states: removed on the PC, or the PC's identity changed. No retries |
| 8 | Maps library | opened from Settings, or with **Choose map** on the notice that the map does not match the game; also Home while paired and no map is open, with the PC name, link state and a Settings button. As Home with no map saved it is the last step of setting up: "Get your map" |
| 9 | Map | Home while a map is open |

The app starts on the map last opened (section 6), so the library is seen first only until a map is downloaded; the map itself has no button for it. Back from Settings returns to Home, and back from Maps to where it was opened. Back on the camera or the confirm screen cancels it. The screen stays on while paired and no pairing prompt is open, if the setting is on.

Status wording (words first, colour second): "Live", "Game paused", "No new data, showing the last values", "Waiting for the game to start", "Connecting...", "PC not reachable. Retrying...", "This device was removed on the PC. Pair again.", "This PC's identity changed. Pair again to trust it."

## 4. Connection architecture

`ConnectionManager` (`:core`) runs the connection and exposes `StateFlow<LiveConnection>`; `ConnectionViewModel` adds pairing and turns errors into `UiText`, and exposes one `StateFlow<AppUiState>`. UI is a pure function of that state.

`LinkState`: `CONNECTING`, `CONNECTED`, `WAITING_TO_RETRY`, `NEEDS_REPAIR`, `IDENTITY_CHANGED`.

Reconnect loop:

- Backoff starts at 1 s and doubles up to a 15 s cap.
- Each round tries the discovered addresses first, then the stored ones, with the pinned key. If all fail, it listens once for the PC with NSD for 3 s (`DISCOVERY_MS`) before the next round.
- `401` goes to `NEEDS_REPAIR` and stops. A pin mismatch at one address tries the others; a mismatch on every answering address goes to `IDENTITY_CHANGED` and stops.
- A new address is saved only after a pinned connection works.
- The device name sent at pairing is manufacturer plus model, at most 48 characters.

Stream and freshness:

- The WebSocket delivers Hello, Snapshot, Status, Route, Bye and unknown events (unknown ones are ignored). The buffer holds 256 events; a client that falls behind closes and reconnects.
- `TelemetryTracker` marks data stale after 1000 ms on the tablet's own monotonic clock, resets its sequence baseline on each new connection, drops lower sequence numbers within a session, and never extrapolates a position. `Freshness` is `LIVE`, `STALE` or `OFFLINE`. A 250 ms ticker republishes freshness.
- Timeouts: connect 10 s, call 20 s (pairing 90 s), WebSocket ping 10 s, download read timeout 30 s with no overall call limit.

Discovery: Android NSD for `_cabpilot._tcp.`; only entries with TXT `v=1`, a 32-hex id and a private IPv4 are accepted, and only the paired server's id is used. Android 14 and later use the callback resolver, older versions a queued resolver.

## 5. Map screen

Rendering uses MapLibre Native inside an `AndroidView`, with the MapLibre lifecycle driven from Compose. The style is bundled in the APK (`styles/light.json`, `styles/dark.json`) and follows the app theme. The package is read from local storage through a `pmtiles://file://<absolute path>` source. There is no network access for map drawing and no remote style, tile or glyph URL.

The APK bundles Noto Sans Bold glyphs for ranges 0–1279, 7680–7935 and 8192–8447. The style has no sprite; map artwork comes from the package.

Layers in the style, bottom to top: background (the sea), contours (fill, up to zoom 11), land (flat fill from zoom 10, over the same layer's flat pieces), coast, prefab areas (light, dark, green, other), building footprints, routes (ferry and train lines), hidden roads (from zoom 12; only in a package built before layer schema revision 17), road casings (local, junction, main, motorway, from zoom 11), roads in the same four classes, secret roads (the same four classes, dashed), roads over other roads (`elevated-*`: per level 1 then 2, a soft shadow, then casing and fill of the four classes, the shadow from zoom 12), 3D buildings (fill-extrusion, from zoom 13), points of interest, traffic lights, company logos and the other pictures of the `logos` layer, place names for POIs (from zoom 12), route names (from zoom 8), country names (up to zoom 9), city names.

Added by the app on top of the style:

| Layer | Detail |
|---|---|
| Route | white casing (width 10) and a line (width 6) in the theme's teal, over the roads and buildings and under the map's icons and names (`VectorStyle.FIRST_ICON_LAYER`) |
| Destination | circle pin, radius 9, error colour |
| Truck | arrow symbol rotated by the game's heading, map-aligned |
| Map artwork | Facility icons, company logos and road shields are read from the package's image index and added to the style as `logo-<name>` images |

Camera:

- Minimum zoom is the package's minimum; maximum is the package's maximum plus 4 (over-zoom).
- Tilt gestures are disabled; compass, attribution and logo are hidden.
- Follow mode zooms by speed and by the next maneuver, within the package's camera limits: zoom 17 (street level) up to 30 km/h, out to 15.8 at 90 km/h, and back to 17 as a maneuver comes (from 600 m, fully at 250 m). A gesture that changes the zoom ends following, and resuming returns to the automatic zoom. Heading-up uses 45 degrees of tilt and a look-ahead padding of 0.4 of the free height so the truck sits low on the screen. North-up is flat. The default is heading-up (setting `headingUp`, default on); the compass button toggles per session.
- Touching the map ends following ("map moved by hand"); the Recenter button resumes.
- With no marker the first camera shows the whole package.
- Long-press drops a pin with a popup over it and a **Navigate here** button; it leads nowhere until that button is pressed. Only when the link is connected and the map matches the game.

Identity gate (the truck is drawn only when it is safe to):

- A position becomes a marker only if the data is fresh, the game matches, the game's `sourceMapId` equals the package's, the heading is finite and the position is inside the package extent. Otherwise no marker is drawn and a banner explains why.
- Banners: unknown map ("The game's map isn't known yet, so your truck is hidden." with a variant while driving that points to the PC), mismatch ("This map doesn't match your game, so your truck is hidden. Choose another map in Maps."), waiting for position, and "Your truck is outside this map."
- Routes are drawn only when ready and the map matches; progress counts only when the route revision equals the data's and the data is fresh. Notices: "No road found to this place from here", "This map has no route data on the PC. Build the map again on the PC."

Everything on the map floats: cards, square buttons and round readings, neutral black on white (the brand navy in the dark theme), so the middle of the screen stays the map's. The map keeps its own colours.

| Where | What |
|---|---|
| Top left | The turn card (maneuver glyph, distance and words; a roundabout shows its exit number in a ring), under it the distance to the next traffic light on the route from 500 m before it (beside it on a short screen), and the banners |
| Top right | The game clock and the status pill, then Navigate, Maps and Settings. The pills come first, so their changing widths never move the buttons |
| Right side | Voice (only when a route is shown), the compass, and Recenter (only after the map was moved by hand). The compass never moves: down the side of a wide screen it is between the other two, whose places are kept; on a narrow or short screen it is the last, and they join it |
| Bottom left | The readings (`GaugeCluster`): speed, engine, fuel |
| Bottom right | Low fuel while the game warns of it, and the time left to the break and to the sleep (one card with both pictures where the two are the same), over the arrival card |

The compass is a needle that points north, or an arrow over "N" with north at the top. A press switches between 45° heading-up and flat north-up while following; after the map was moved by hand it only tilts or flattens it, or turns it back to north, without moving or zooming.

The map has three layouts (`MapLayout`, chosen in Settings), which differ in the readings:

| Reading | Digital (`Digital.kt`) | Minimalist (`Chips.kt`) | Classic (`Gauges.kt`) |
|---|---|---|---|
| Speed | A large figure on a round face | A chip with the road's limit beside the figure | A dial from 0 to 120 km/h with the figure under the needle; past 120 the needle rests on the last mark and the figure goes on |
| Engine | The figure under an arc that grows from 0 to 3000 rpm and is red from 2500, and the gear on a pill above | The gear and the figure on a chip each, the figure red from 2500 | A dial from 0 to 3000 rpm with a green band (1000 to 1500) and a red one (from 2500), the gear and the figure |
| Fuel | A card with the share of the tank over a bar | A chip with the share of the tank | A small dial from E to F with a needle, and the share of the tank under it; the needle, the pump and the figure are red while the low fuel warning is lit |

Minimalist also draws the turn card, the status pill, the break, sleep and arrival cards and the buttons small (`LocalSmallOverlay`), 20 dp from the edges of a wide screen where the others keep 12 dp. A small button has a 38 dp face in a touch area of 48 dp. Its chips stand tighter in less than 400 dp and take a second row where one is still too short, and on a narrow screen the break and sleep cards stand above them.

In all three:

- The speed is red when faster than the road allows, and said so to a screen reader; the road's limit is its sign (over the speed's shoulder in Digital and Classic).
- The engine's speed is to the nearest 50. The bands are the same for every truck, as the PC does not send the engine's own limit (ASSUMPTION: typical for a heavy diesel).
- Fuel is in litres, with no bar or ring, from a PC that does not send the tank size. The range is read out by a screen reader. While the game's low fuel warning is lit the fuel is red and a card over the break and sleep says "Low fuel" with the range.
- In Digital and Classic they are drawn in shares of their size, so they scale as a whole: up to 1.1 times (Digital) or 1.3 times (Classic) with the text size setting, down beside the Navigate panel or on a short screen, and without the engine's where three would be under 78 % of their size.

Pressing a break or sleep card opens its details in a small card at the bottom right, over the cards, without dimming the map; the close button, Back, a tap on the map or the same card again closes it. It shows the time left, when that is on the game clock, how it compares with the game's time to the job's destination, and a way to a rest place (not while already led to a chosen point). The merged card opens both.

Pressing the fuel reading of any layout, or the low fuel card, opens the same small card about the fuel: the litres in the tank and what it holds over a bar, the level, the game's estimate of the range, a mark on the bar at the level below which the game warns, the average consumption, whether the fuel reaches the job's destination, the AdBlue of a truck that has it, and a way to fuel.

Each of `TelemetryWidget` (speed, speed limit, engine speed, gear, fuel, mandatory break, sleep, game time, cruise control, warning lamps, damage, job, event notices) can be hidden in Settings, in every layout; the others take its room. Hiding fuel also hides the low fuel card, but the offers of a stop and the trip warnings under the turn card stay. The gear without the engine stands on a pill of its own.

Two cards show the game time left until the next mandatory break (a cup) and until the driver has to sleep (a bed), side by side where they fit. Each is red under one hour, with "Break soon" or "Sleep soon" (not on a short screen, nor on a narrow one while both are shown), and absent when the game does not say. The arrival card, on a route, shows the arrival time on the tablet's clock, distance and time left, and the destination ("Planned route" before progress is known, "You have arrived" or "Off route" in their place), with a button to clear a chosen point.

While the cruise control is on, its set speed stands beside the speed limit's sign. Three more small cards join those of the times left, each only while there is something to say: the lamps that are lit (parking brake, air pressure, emergency brakes, oil pressure, coolant temperature, battery, AdBlue), the worst damage once a part is damaged by a whole percent (red from 20%), and the job. Pressing one opens its details; the damage's offers a route to a repair service. On a small phone with large text they shrink to one picture each beside the speed's signs, and the game clock is left out, to keep the turn card whole. A fine, a toll or a delivery that happens while the app is connected is said for eight seconds under the turn card.

On a wide screen each corner is measured on its own (`MapCorners`): the bottom ones first, then each top one in the height its own side leaves, and the cards never take the last 135 dp of width from the readings. A screen is short with less than 360 dp of height between its edges when wide (a phone on its side), or less than 450 dp plus 210 dp times the text size when narrow. There low fuel, the break and the sleep share a row where they fit, as small figures without words, and the arrival is small too; on a narrow one the low fuel card gives way while both the break and the sleep are shown (not in Minimalist), as the fuel reading is red already; a wide one also puts the banners and the offers of a stop beside the turn card.

Below 600 dp of width the arrival card takes the whole width under the dials, and the break and sleep cards stand over the right of them, or above them where they would reach the limit's sign or where the speed or its sign is hidden. When data stops coming, what the cards and dials show is dimmed and their faces stay solid. The cards follow the system text size up to 1.5 times (`HudMaxFontScale`), so at the largest setting they leave room for the map; on a phone too narrow for the turn card beside the top buttons, the buttons take a row above it. The truck sits low on the screen where nothing stands under it, and above the dials where they or the arrival reach the middle; it is centered in the part the Navigate panel leaves.

Under the banners, **Find gas station** appears while the game's low fuel warning is lit and **Find rest stop** within the last hour before sleep or a break; both are hidden while the truck is already led to a chosen point or a place is being looked at, and each while a stop of its kind is on the way.

While the truck is led somewhere, the popup over a place also has **Add stop**: the route then goes by way of it, at most three stops in the order they were added (on a PC that can do it). **Navigate here** leads straight to the place and drops the stops. On the way to a job's destination **Add stop** is the first and highlighted of the two; **Navigate here** then leaves the job's route only until the place is reached or cleared, and the job's route itself has no clear button. The stops are rings on the route, the next one stands first on the arrival card with how far it is by CabPilot's route, and pressing that card lists them with a button to remove each. When no road leads to one, the banner that says so has a button that removes the stop added last.

**Navigate** opens a panel down the right edge of the map (380 dp wide, in place of the buttons along the top, with the status, the arrival and the map buttons moved aside, on a screen 840 dp wide or more; the whole width, and gone once something is picked, on a narrower one) that works with or without a job: a search for a city or company (at most 30 results, with the distance by road and, apart from it, by ferry or train), and, under "Find nearby", a button each for gas stations, rest stops, repair shops and garages. The results take the place of those buttons. The words and their results stay when the panel is closed and opened again, until the clear button in the field empties both, and the pin of a result with them, or a place is chosen with **Navigate here**. Nothing it offers is led to at once. A search result, a nearest-stop button or a long press puts a pin on the map, flies the camera to it (`animateCamera`, 900 ms, to at least zoom 12.5) and opens a popup above the pin with its name, its distance by road and by ferry or train (for a pressed point from `POST /api/v1/navigation/distance`; nothing for a PC that cannot say) and a **Navigate here** button (a pressed point and each nearest stop also say where they are, from `POST /api/v1/navigation/locate`: "Near Lyon, France" within 5 km of the city, "12 km from Lyon, France" beyond it, only the city for a map built before countries were kept, nothing for a PC that cannot say); that button makes it the chosen point, named in the arrival card, closes the panel and centers the map on the truck again. The camera keeps the pin above the dials and left of the panel; where that leaves too little height for the popup and nothing stands in the middle, the pin comes down between the dials and the arrival; elsewhere it comes down as far as the readings allow, for the popup to stand under the turn card. On a narrow screen the popup also leaves the buttons down the side their column, unless less than 336 dp would be left for it. The nearest stops (the 5 quickest to reach, `POST /api/v1/navigation/stops`) show one at a time, with previous and next buttons that stop at the ends and fly to each. A tap on the map closes the popup of a single place (a pressed point, a search result); the popup of the nearest stops stays until its close button or Back, so a stray tap does not lose the place in the list. The panel says so when the PC cannot be asked (not connected, or another map than the game runs).

The [guidance logic](../../docs/navigation.md#turn-by-turn) turns the PC's route stretches into maneuvers and spoken cues.

## 6. Offline map library

Storage: `<app files>/maps`. Per package: `<sha256>.pmtiles`, `<sha256>.manifest.json` and, while downloading, `<sha256>.pmtiles.partial`.

| Rule | Value |
|---|---|
| Packages kept | 4 (`maxMaps`), one per game, module, source map and profile id; least recently opened is removed first |
| Stale partial files | removed after 7 days |
| Cleanup | on start and after every save; removes unusable manifests, packages and stale partials; leaves file names it does not recognise alone |
| Manifest | `schemaVersion` 3, tiles `mvt`/`gzip`/`xyz`, extent 256 to 16384, zoom at most 24, sha256 64 hex, map id at most 200 characters |
| Downloads | one at a time (global lock), only on the user's tap, resumable; leaving the Maps screen cancels the transfer and keeps the partial |
| Open | re-check size and SHA-256 (failure deletes and says "This saved map is damaged and was removed. Download it again."), then read PMTiles metadata and match it to the manifest, then hand to MapLibre |

Maps screen: header with a Refresh button (and a Settings button when it is Home); "On this device" (Open, or Back to map and Close map on the one that is open, and Delete with a confirm dialog) and "On your PC" (already saved ones are hidden). Each entry shows how it fits the game: unknown ("Start the game to check that this map fits it"), matches, or differs ("Built for different mods or game files"). When the game's profile is known, the profile in play is labelled. If the PC is unreachable the saved maps still open.

Choosing what to open: at the start, while a PC is paired, the map last opened. Once the game's profile is known the app opens the saved map that fits it, only once per profile and inputs, in this order: same profile and source map, same source map from another profile name, same profile with changed inputs (opened with a mismatch notice). It never overrides a map the user closed or switched by hand, never acts during a download, and never downloads on its own.

## 7. Settings

Stored in a private SharedPreferences file `settings`. While no PC is paired, the screen offers only Theme and Language: the rest changes the map.

| Setting | Default | Notes |
|---|---|---|
| Theme | System | System, Light, Dark; both from the brand palette (section 8) |
| Layout | Digital | Digital, Minimalist, Classic: how the map shows speed, engine and fuel, and how large what floats over it is (section 5) |
| Shown on the map | All on | a switch for each reading (section 5); kept as the hidden ones, `hidden_widgets`, so a new one shows |
| Keep screen on | On | applies while paired |
| Heading-up map | On | the map's starting orientation |
| Show secret roads | On | the dashed `secret-roads-*` layers; the switch changes their visibility at once, without loading the style again |
| Show traffic lights | On | the `traffic-lights` layer, switched the same way, and the card with the distance to the next light on the route |

The screen also has a "Forget this PC" action (confirm dialog; clears the credential and resets the maps view model, saved maps stay) and the app version.

## 8. Look and components

The app draws its own components on Compose's `foundation`; it does not use a Material library. A new screen is made of these, not of new ones.

| File | What |
|---|---|
| `ui/theme/Theme.kt` | `Cab.colors` (page, card, soft, ink, accent, danger and so on, light and dark, from the brand palette: Cab Navy, Navigation Teal, Ice White, Ink, Dark Teal), `CabShapes` (18 dp cards, 14 dp buttons, 10 dp inside them), `StatusColors`, and `MapOverlayTheme`, which makes the light ink and greys neutral over the map |
| `ui/theme/Type.kt` | `CabType`: seven text sizes in Inter, and `TabularNumbers` for figures that change |
| `ui/theme/PressShade.kt` | How everything pressed answers: its whole face shades, there is no ripple. It is the default indication, so `clickable` is enough |
| `ui/components/Kit.kt` | `Text`, `Panel` (a card), `ActionButton` (primary, quiet, danger), `GlyphButton`, `Field`, `SwitchRow`, `Segments`, `ChoiceRow`, `DropdownRow`, `Question` (a dialog), `ProgressBar`, `BusyBar`, `BusyRing` |
| `ui/components/Page.kt` | The frame of every screen that is not the map: `Page`, `ScreenHeader`, `SectionTitle`, `InfoCard`, `RowsCard`, `PageButton`, `Problem` |
| `ui/components/MapOverlay.kt`, `Gauges.kt`, `Digital.kt`, `Chips.kt`, `Telemetry.kt` | What floats over the map: buttons, glyphs, pill and banners; the readings as dials, as figures and as chips; the turn, rest and arrival cards |

Teal is for the main action, what is on and the needles. Red is for danger and for what is over a limit, always with words or a sign beside it. A button is at least 48 dp, and 56 dp on the map (48 dp in the minimalist layout, whose faces are smaller than what they answer to).

## 9. Strings and languages

- The UI strings are in `res/values/strings.xml` (English) and `res/values-in/strings.xml` (Indonesian), including the plural used for spoken distances.
- ViewModels hold `UiText` (resource id or raw text) so the language follows the device without recreating state.
- `StringsTest` enforces: no empty text, numbered format arguments only, every translation has the same names, arguments and plurals, and no user-facing words typed in Kotlin sources.
- Not in the catalogue: error text that comes from `:core` or the network library (raw text), and gear and compass letters.
- The Indonesian text has not been read through by a native speaker (ASSUMPTION: wording needs review).
- The same strings drive spoken guidance, so a missing translation would also be heard.

## 10. Build and verification

See [Development](../../docs/development.md#build) for Gradle, APK builds and license checks. The unit, integration and architecture tests are described in [TESTING.md](TESTING.md). MapLibre's native libraries make up much of the APK; see [Release artifacts](../../docs/development.md#release-artifacts) for how to compare ABI sizes.

Pairing, the local-network permission prompt, reconnect, revoked and changed identities, and offline maps have been checked on emulators. The app has also been tested on a physical Android tablet during an active ETS2 job.
