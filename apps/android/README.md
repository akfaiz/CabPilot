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
| 4 | Settings | opened from onboarding, the permission screen, the map, or the map library while it is Home. Its last section, About, has the version, a link to the source code and the way to Licenses: a list of what is in the app, and the full text of each license ([how it is made](../../docs/development.md#android-licenses)) |
| 5 | Onboarding | first run (not paired): title, three numbered steps (open Devices on the PC, Add device, scan), "same Wi-Fi" note, Scan button, a "No camera?" section with link (copied from the PC's Add device dialog) and optional PC address fields, and a Settings button so the language can be changed before pairing |
| 6 | Permission | local-network permission not granted (SDK 37 and later); checked again when the app returns to the foreground. With maps saved on the device, **Open saved maps** goes on without the permission: maps open, nothing is asked of the PC, the status says why, and the library has a button to allow access. Once Android no longer asks, the button on either screen opens the app’s page in Android’s settings |
| 7 | Pair again | terminal link states: removed on the PC, or the PC's identity changed. No retries |
| 8 | Maps library | opened from Settings, or with **Go to Maps** on the notice that the map does not match the game; also Home while paired and no map is open, with the PC name, link state and a Settings button. As Home with no map saved it is the last step of setting up: "Get your map" |
| 9 | Map | Home while a map is open |

The app starts on the map last opened (section 6), so the library is seen first only until a map is downloaded; the map itself has no button for it. Back from Settings returns to Home, and back from Maps to where it was opened. Back on the camera or the confirm screen cancels it, also while the PC is being asked: the request then goes from the PC's screen. The screen stays on while paired and no pairing prompt is open, if the setting is on.

Status wording (words first, colour second): "No permission to reach the PC", "Live", "Game paused", "No new data, showing the last values", "Waiting for the game to start", "Connecting...", "PC not reachable. Retrying...", "This device was removed on the PC. Pair again.", "This PC's identity changed. Pair again to trust it."

## 4. Connection architecture

`ConnectionManager` (`:core`) runs the connection and exposes `StateFlow<LiveConnection>`; `ConnectionViewModel` adds pairing and turns errors into `UiText`, and exposes one `StateFlow<AppUiState>`. UI is a pure function of that state.

`LinkState`: `CONNECTING`, `CONNECTED`, `WAITING_TO_RETRY`, `NEEDS_REPAIR`, `IDENTITY_CHANGED`.

Reconnect loop (the first time it reaches the PC after the app starts, it also replaces the token and stores the new one before using it):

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

The styles define the layers and their order. What is not obvious from them:

- `contours` and `land` draw the same package layer: height bands when zoomed out, flat land closer in. The sea is the background.
- Roads over other roads have layers of their own (`elevated-*`), above everything on the ground, with a soft shadow.
- Secret roads are dashed and have layers of their own, so that a setting can hide them.

The app adds the route and its stops, the destination pin and the truck. The route lies over the roads and buildings and under the map's icons and names (`VectorStyle.FIRST_ICON_LAYER`). Facility icons, company logos and road shields come from the package's image index as `logo-<name>` images.

### Camera

- Minimum zoom is the package's minimum; maximum is a few levels past the package's, by over-zoom. Tilt gestures are disabled.
- Follow mode zooms by speed and by the next maneuver: out as the truck goes faster, back to street level as a maneuver comes. A gesture that changes the zoom ends following, and resuming returns to the automatic zoom.
- Heading-up is tilted, with the truck low on the screen to show the road ahead; north-up is flat. A setting picks the one to start with. The compass button switches between them while following; after the map was moved by hand it only tilts or flattens it, or turns it back to north.
- Touching the map ends following; the Recenter button resumes.
- With no marker the first camera is on the middle of the package's `home` (the game's part of the map; the whole package without one), one zoom level closer than all of it fits. Zoomed all the way out, the whole package fits the screen.
- A long press drops a pin ([Finding a place](#finding-a-place)), only while connected and on the map the game runs.

### When the truck and route are drawn

- A position becomes a marker only if the data is fresh, the game matches, the game's `sourceMapId` equals the package's, the heading is finite and the position is inside the package extent. Otherwise no marker is drawn and a banner explains why: the game's map is unknown, it does not match, the position is still awaited, or the truck is outside this map.
- Routes are drawn only when ready and the map matches; progress counts only when the route revision equals the data's and the data is fresh. A notice says when no road leads to the place, or when the map has no route data and must be built again on the PC.

### What floats over the map

Cards, square buttons and round readings float over the map in neutral black on white (the brand navy in the dark theme), so the middle of the screen stays the map's. The map keeps its own colours.

| Where | What |
|---|---|
| Top left | The turn card, under it the distance to the next traffic light on the route, the banners, and the offers of a stop |
| Top right | The game clock and the status pill, then Navigate and Settings. The pills come first, so their changing widths never move the buttons |
| Right side | Voice (only when a route is shown), the compass, and Recenter (only after the map was moved by hand). The compass never moves when the other two come and go. On a phone on its side they wait while the search panel is open: the turn, the clock and the status have the room |
| Bottom left | The readings: speed, engine, fuel |
| Bottom right | The cards for low fuel, the break and the sleep, over the arrival card |

**Units.** The wire is metric; the screen and the spoken directions are metric (km/h, km, m, L, °C, t) or US (mph, mi, ft, gal, mpg, °F, lb). **Units** in Settings (`UnitsChoice`) is By game by default, which is US while American Truck Simulator runs, or before it says while its map is open, and metric otherwise; km and Miles fix it. A battery stays in kWh. The speed dials end at 120 km/h or 100 mph. `presentation/Units.kt` in `:core` holds the conversions.

**Readings.** The map has three layouts (`MapLayout`, chosen in Settings), which differ in the readings: Digital (`Digital.kt`) shows large figures, Minimalist (`Chips.kt`) small chips, and Classic (`Gauges.kt`) dials with needles. Minimalist also draws the cards and buttons small (`LocalSmallOverlay`). In all three:

- The speed is red when faster than the road allows, and said so to a screen reader; the road's limit is its sign. While the cruise control is on, its set speed stands beside the sign.
- The engine's speed is to the nearest 50. Its bands are the same for every truck, as the PC does not send the engine's own limit (ASSUMPTION: typical for a heavy diesel).
- Fuel is in litres or US gallons, with no bar or ring while the size of the tank is not known. It is red while the game's low fuel warning is lit.
- Each `TelemetryWidget` can be hidden in Settings; the others take its room. Hiding fuel also hides the low fuel card, but the offers of a stop and the trip warnings under the turn card stay.

**Dashboard.** The screen mode (`ScreenMode`, chosen in Settings) can make the driving screen a dashboard instead: two large gauges, the speed and the engine with the gear, with a map between them (`Dashboard.kt`). On an upright screen the map is over the two. It has colors of its own whatever the theme, and the layout above does not apply to it. Its style (`DashboardStyle`, chosen in Settings) is one of two:

- **Digital** (`DashboardGauges.kt`) is dark, the map's style included, with segmented rings, large figures and the limit's sign under the speed. Over the limit the ring and the figure are red.
- **Retro** (`RetroGauges.kt`) has chrome dials with needles, and an odometer. A yellow wedge marks the limit on the speed's scale; over it the stretch from there to the needle is red and a lamp is lit. The fuel and the times left are small dials where there is room; on an upright screen, and on a phone on its side while the truck has cards of its own, they are the cards of the Digital style. The map is the light style recolored as paper (`MapRecolor` in `:core`) inside a chrome rim.

The two gauges are always as large as each other: the side with more over or under its gauge says how large. On an upright screen the gauges give way before the map does. The fuel, the cruise speed, the lamps and the damage stand on the left, the times left and the job, with the time left to deliver it, on the right; on an upright screen they are together. The next turn and the arrival are low strips on the map itself, along its top and its bottom (`TurnStrip`, and `ArrivalCard` as a strip); the camera keeps the truck in what they leave clear. In the corners each round gauge leaves free are lamps (`Telltales.kt`): the left blinker and the high beam by the speed, the brakes and the right blinker by the engine. They stay in place and dark while off, and are not there when the game does not tell of them. The blinkers flash as the truck's do. The brakes' lamp shows the step of the retarder or, without it, E for the engine brake. The coolant's temperature is on the engine's gauge, red while its warning is lit, and left out where the gauge is too small to read it. These three can be hidden in Settings like the other readings; they are listed there only in this mode (`TelemetryWidget.dashboardOnly`), as the map does not draw them. Under the turn only the next traffic light and one notice at a time are shown. The offer of a stop is not: the card of what runs out opens to the same button. The details of a card open over the map, so on a wide screen both gauges stay in sight. The device's text size makes the words beside the gauges at most 1.5 times larger, 1.25 on a phone. While a place is searched for, the Navigate panel stands where the engine is, with the speed and the map still in sight; on an upright screen it lies over the map, the gauges stay, and it closes when something is picked. A place looked at is pinned on the dashboard's map, with what can be done with it on a low card in the place of the arrival (`PlaceStrip`); closing that card takes the map back to the truck. The map's view cannot be clipped to a shape, so its round corners are painted over it.

**Cards.** Each is there only while there is something to say:

- the game time left until the next mandatory break and until the driver has to sleep, red under one hour, one card where the two are the same;
- low fuel, with the range;
- the warning lamps that are lit;
- the worst damage, once a part is damaged by a whole percent (red from 20 %);
- the job; for a coach job its details list the stops, the passengers on board and how satisfied they are;
- on a route, the arrival: the time on the tablet's clock, the distance and time left, and the destination, with a button to clear a chosen point;
- for eight seconds, a fine, a toll or a delivery that happens while the app is connected.

Pressing one of the first five, or the fuel reading, opens its details in a small card at the bottom right without dimming the map; the close button, Back, a tap on the map or the same card again closes it. Those of the break, the sleep and the fuel say whether what is left reaches the job's destination, and offer a way to a rest place (not while already led to a chosen point) or a gas station; those of the damage offer a way to a repair service.

**Offers.** **Find gas station** appears while the low fuel warning is lit and **Find rest stop** within the last hour before sleep or a break. Both are hidden while the truck is already led to a chosen point or a place is being looked at, and while the panel stands beside the map, which has buttons for the same stops, or where one cannot be drawn whole; and each while a stop of its kind is on the way.

**Fitting the screen.** `MapCorners` measures each corner on its own: the bottom ones first, then each top one in the height its own side leaves. While the panel stands beside the map, the turn and what is under it keep beside the cards at the bottom right. Below 600 dp of width the arrival card takes the whole width under the readings. On a short or narrow screen, or with large text, cards share a row, lose their words or give way, so that the turn card stays whole and no card covers another. Text follows the system size up to a cap (`HudMaxFontScale`), so the largest setting still leaves room for the map. The truck is centered in the part of the map that is left free. When data stops coming, what the cards and readings show is dimmed and their faces stay solid.

**Stops on the way.** While the truck is led somewhere, the popup over a place also has **Add stop**: the route then goes by way of it, at most three stops in the order they were added (on a PC that can do it). **Navigate here** leads straight to the place and drops the stops. On the way to a job's destination **Add stop** is the highlighted one; **Navigate here** then leaves the job's route only until the place is reached or cleared, and the job's route itself has no clear button. The stops are rings on the route, the next one stands first on the arrival card, and pressing that card lists them with a button to remove each. When no road leads to one, the banner that says so has a button that removes the stop added last.

### Finding a place

**Navigate** opens a panel that works with or without a job. On a wide screen it stands down the right edge, beside the map; on a narrower one it takes the whole width and is gone once something is picked. It says so when the PC cannot be asked (not connected, or another map than the game runs). It holds:

- a search for a city or company: at most 30 results, with the distance by road and, apart from it, by ferry or train. The results take the place of the buttons below. The words and their results stay when the panel is closed and opened again, until the clear button in the field empties both, and the pin of a result with them, or a place is chosen with **Navigate here**;
- under "Find nearby", a button each for gas stations, rest stops, repair shops and garages.

Nothing it offers is led to at once. A search result, a nearest-stop button or a long press puts a pin on the map, flies the camera to it and opens a popup above the pin (a low card under the panel while that stands beside the map, which is then too narrow for a popup) with:

- its name;
- its distance by road and by ferry or train (for a pressed point from `POST /api/v1/navigation/distance`; nothing for a PC that cannot say);
- for a pressed point and each nearest stop, where it is, from `POST /api/v1/navigation/locate`: "Near Lyon, France", however far off the city is; only the city when the map does not say the country, nothing when the PC cannot say;
- a **Navigate here** button, which makes it the chosen point, named in the arrival card, closes the panel and centers the map on the truck again.

The nearest stops (the 5 quickest to reach, `POST /api/v1/navigation/stops`) show one at a time, with previous and next buttons that stop at the ends and fly to each. A tap on the map closes the popup of a single place (a pressed point, a search result); the popup of the nearest stops stays until its close button or Back, so a stray tap does not lose the place in the list.

The camera places the pin so that the popup stands clear of the panel, the turn card and the readings.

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

Maps screen: header with a Refresh button (and a Settings button when it is Home); "On this device" (Open, or Back to map and Close map on the one that is open, and Delete with a confirm dialog) and "On your PC" (already saved ones are hidden). When there are maps of both games, each list has them under the game's name, ETS2 first. Each entry shows how it fits the game: unknown ("Start the game to check that this map fits it"), matches, or differs ("Built for different mods or game files"). When the game's profile is known, the profile in play is labelled. If the PC is unreachable the saved maps still open.

Choosing what to open: at the start, while a PC is paired, the map last opened. Once the game's profile is known the app opens the saved map that fits it, only once per profile and inputs, in this order: same profile and source map, same source map from another profile name, same profile with changed inputs (opened with a mismatch notice). It never overrides a map the user closed or switched by hand, never acts during a download, and never downloads on its own.

## 7. Settings

Stored in a private SharedPreferences file `settings`. The page has four groups: the driving screen (map or dashboard, its gauges, and the info shown), the map, the app, and the paired PC. While no PC is paired it offers only Theme and Language: the rest changes the driving screen.

| Setting | Default | Notes |
|---|---|---|
| Theme | System | System, Light, Dark; both from the brand palette (section 8). The dashboard keeps its own colors, and the page says so while it is on |
| Screen | Map | Map, Dashboard (section 5) |
| Dashboard gauges | Digital | Digital, Retro (section 5) |
| Map gauges | Digital | Digital, Minimalist, Classic: how the map shows speed, engine and fuel, and how large what floats over it is (section 5) |
| Info shown | All on | a row that says how many are shown and opens a dialog (`WidgetsDialog`) with a switch for each reading of the mode (section 5), grouped, and **Show all**; kept as the hidden ones, `hidden_widgets`, so a new one shows |
| Keep the screen on | On | applies while paired |
| Heading-up map | On | the map's starting orientation |
| Secret roads | On | the dashed `secret-roads-*` layers; the switch changes their visibility at once, without loading the style again |
| Traffic lights | On | the `traffic-lights` layer, switched the same way, and the card with the distance to the next light on the route |

The screen also has a "Forget PC" action (confirm dialog; clears the credential and resets the maps view model, saved maps stay) and the app version.

## 8. Look and components

The app draws its own components on Compose's `foundation`; it does not use a Material library. A new screen is made of these, not of new ones.

| File | What |
|---|---|
| `ui/theme/Theme.kt` | `Cab.colors` (page, card, soft, ink, accent, danger and so on, light and dark, from the brand palette: Cab Navy, Navigation Teal, Ice White, Ink, Dark Teal), `CabShapes` (18 dp cards, 14 dp buttons, 10 dp inside them), `StatusColors`, and `MapOverlayTheme`, which makes the light ink and greys neutral over the map |
| `ui/theme/Type.kt` | `CabType`: seven text sizes in Inter, and `TabularNumbers` for figures that change |
| `ui/theme/PressShade.kt` | How everything pressed answers: its whole face shades, there is no ripple. It is the default indication, so `clickable` is enough |
| `ui/components/Kit.kt` | `Text`, `Panel` (a card), `ActionButton` (primary, quiet, danger), `GlyphButton`, `Field`, `SwitchRow`, `Segments`, `ChoiceRow`, `DropdownRow`, `Question` (a dialog), `ProgressBar`, `BusyBar`, `BusyRing` |
| `ui/components/Page.kt` | The frame of every screen that is not the map: `Page`, `ScreenHeader`, `SectionTitle`, `InfoCard`, `RowsCard`, `PageButton`, `Problem` |
| `ui/components/MapOverlay.kt`, `Gauges.kt`, `Digital.kt`, `Chips.kt`, `Telemetry.kt`, `DashboardGauges.kt`, `RetroGauges.kt` | What floats over the map: buttons, glyphs, pill and banners; the readings as dials, as figures and as chips; the turn, rest and arrival cards |

Teal is for the main action, what is on and the needles. Red is for danger and for what is over a limit, always with words or a sign beside it. A button is at least 48 dp, and 56 dp on the map (48 dp in the minimalist layout, whose faces are smaller than what they answer to).

## 9. Strings and languages

- The UI strings are in `res/values/strings.xml` (English) and `res/values-in/strings.xml` (Indonesian), including the plural used for spoken distances.
- ViewModels hold `UiText` (resource id or raw text) so the language follows the device without recreating state.
- `StringsTest` enforces: no empty text, numbered format arguments only, every translation has the same names, arguments and plurals, and no user-facing words typed in Kotlin sources.
- Not in the catalogue: gear and compass letters. The technical text of an error is never shown; one from the map view goes to the Android log.
- The Indonesian text has not been read through by a native speaker (ASSUMPTION: wording needs review).
- The same strings drive spoken guidance, so a missing translation would also be heard.

## 10. Build and verification

See [Development](../../docs/development.md#build) for Gradle, APK builds and license checks. The unit, integration and architecture tests are described in [TESTING.md](TESTING.md). MapLibre's native libraries make up much of the APK; see [Release artifacts](../../docs/development.md#release-artifacts) for how to compare ABI sizes.

Pairing, the local-network permission prompt, reconnect, revoked and changed identities, and offline maps have been checked on emulators. The app has also been tested on a physical Android tablet during an active ETS2 job.
