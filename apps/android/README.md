# CabPilot for Android

The Kotlin and Jetpack Compose client shows live telemetry, offline maps and turn-by-turn guidance. `app` holds the Android UI and `core` is the Kotlin/JVM client library.

- [Build, test and check dependencies](../../docs/development.md#build)
- [Run on an emulator without the game](../../docs/development.md#working-without-the-game)
- [Desktop–Android protocol](../../docs/protocol/lan-api-v1.md)

The app pairs with the PC, shows live truck data, and draws the truck on an offline map package that the PC built. Related: [security.md](../../docs/security.md) (pairing, pinning, input limits), [navigation.md](../../docs/navigation.md) (routing and guidance logic), [map-pipeline.md](../../docs/map-pipeline.md) (how the package is built), [telemetry.md](../../docs/telemetry.md), [development.md](../../docs/development.md), [testing.md](../../docs/testing.md), [protocol/lan-api-v1.md](../../docs/protocol/lan-api-v1.md).

The app runs on phones and tablets, in landscape and portrait. It is designed first for a device mounted in the truck in landscape.

## 1. Modules and toolchain

| Module | Role |
|---|---|
| `:core` | Pure Kotlin/JVM, no Android classes. Three packages that depend inward only (`LayeringTest` checks it): `domain` (protocol models, pairing link, `PairedServer`/`PairedSession`, `ConnectionManager`, discovery rules, telemetry tracker, map manifest and projection, which turn announcements are new, and the ports `CredentialRepository`, `LanApi`, `ServerFinder`), `data` (the OkHttp `LanClient`, pinned trust, map library and files, PMTiles), `presentation` (display text, map notices, route on map, vector style). JVM unit tests plus a cross-language test against the real Rust `serve` example. Shared fixtures come from `docs/protocol/fixtures`. |
| `:app` | Compose UI, Android integration (Keystore, NSD, camera, TTS, MapLibre), ViewModels, resources. Packages by feature: `connection`, `maps`, `settings`, `updates`, `data` (`CredentialStore`), `ui`. `CabPilotApp` owns an `AppContainer` that builds the dependencies once; `AppViewModelFactory` gives the ViewModels their interfaces through the constructor, so they run on the JVM with fakes. Screens receive `PairedInfo` (no key pin, no token); `UiLayerTest` keeps credentials and network types out of `ui`. The debug source set also holds a developer activity that loads a side-loaded package; it is not in release builds. |

Application id: `com.akfaiz.cabpilot`. SDK requirements and app version are defined in [the app build file](app/build.gradle.kts); dependency versions are in [the Gradle catalog](gradle/libs.versions.toml).

Strictness: lint treats warnings as errors; `:core` compiles with all warnings as errors. Release builds use R8 (keeping `androidx`, `kotlin`, `kotlinx` package scopes). App bundle language splits are disabled (`bundle.language.enableSplit=false`) because voice guidance may need both string sets.

## 2. Manifest and permissions

| Permission | Why |
|---|---|
| `INTERNET` | Talk to the PC (private network only; cleartext is disabled), and ask GitHub for a [newer version](#update-the-app). |
| `ACCESS_LOCAL_NETWORK` | Required on Android 17 (SDK 37) for any LAN traffic, including NSD. The app checks it before every network action. |
| `REQUEST_INSTALL_PACKAGES` | Hand a downloaded update to Android's installer. |
| `CAMERA` (feature not required) | Scan the pairing QR. Devices without a camera can paste the link instead. |

`MainActivity` is exported, `singleTask`, and handles `cabpilot://pair` VIEW intents. Backup and device transfer are excluded (see [security.md](../../docs/security.md)).

## 3. Screens and navigation

State order in `AppRoot` decides what the user sees; there is no navigation graph library.

| Order | Screen | When |
|---|---|---|
| 1 | Opening | Startup, while the map last opened is checked: blank, and "Opening…" after 0.4 s |
| 2 | Confirm pairing | A scanned or opened link is waiting; shows the PC's name and address and a Pair button |
| 3 | Scan | Camera preview; reports the first QR text once and never logs it |
| 4 | Settings | Opened from onboarding, the permission screen, the map, or the map library while it is Home. **Screen style** leads to the looks of the driving screen ([Settings](#7-settings)), and its last section, About, to the licenses ([how they are made](../../docs/development.md#android-licenses)) |
| 5 | Onboarding | Not paired yet: three steps, Scan, and a "No camera?" section that takes a link and an optional PC address |
| 6 | Permission | Local-network permission not granted (SDK 37 and later); checked again when the app returns to the foreground. **Open saved maps** goes on without it, and nothing is asked of the PC. Once Android no longer asks, the button opens the app's page in Android's settings |
| 7 | Pair again | Terminal link states: removed on the PC, or the PC's identity changed. No retries |
| 8 | Maps library | Opened from Settings or from the notice that the map does not match the game; also Home while paired and no map is open |
| 9 | Map | Home while a map is open |

The app starts on the map last opened (section 6). Back from Settings returns to Home, and back from Maps to where it was opened. Back on the camera or the confirm screen cancels it, also while the PC is being asked: the request then goes from the PC's screen. The screen stays on while paired and no pairing prompt is open, if the setting is on. The link's state is always said in words, with color second.

## 4. Connection architecture

`ConnectionManager` (`:core`) runs the connection and exposes `StateFlow<LiveConnection>`; `ConnectionViewModel` adds pairing, turns errors into `UiText` and exposes one `StateFlow<AppUiState>`. The UI is a pure function of that state. The protocol is the [LAN API](../../docs/protocol/lan-api-v1.md); what follows is the app's own part.

`LinkState`: `CONNECTING`, `CONNECTED`, `WAITING_TO_RETRY`, `NEEDS_REPAIR`, `IDENTITY_CHANGED`.

- **Reconnect.** Backoff starts at 1 s and doubles up to 15 s. Each round tries the discovered addresses first, then the stored ones, with the pinned key; if all fail it listens once for the PC with NSD for 3 s (`DISCOVERY_MS`). A new address is saved only after a pinned connection to it works.
- **Ends.** `401` goes to `NEEDS_REPAIR` and stops. A pin mismatch at one address tries the others; a mismatch on every answering address goes to `IDENTITY_CHANGED` and stops.
- **Token.** The first time the app reaches the PC after it starts, it replaces the token and stores the new one before using it.
- **Stream.** The buffer holds 256 events; a client that falls behind closes and reconnects. `TelemetryTracker` marks data stale after 1000 ms on the device's own monotonic clock and never extrapolates a position. `Freshness` is `LIVE`, `STALE` or `OFFLINE`.
- **Buttons.** `ActiveLink.hold` presses a button of the game, says so again every 200 ms and lets go when it is cancelled. Each stream has its own queue, so a press never waits for the next connection.
- **Timeouts.** Connect 10 s, call 20 s (pairing 90 s), WebSocket ping 10 s, download read 30 s with no overall limit.
- **Discovery.** Android 14 and later use the callback resolver, older versions a queued one.
- The device name sent at pairing is manufacturer plus model, at most 48 characters.

## 5. Map screen

Rendering uses MapLibre Native inside an `AndroidView`, with the MapLibre lifecycle driven from Compose. The style is bundled in the APK (`styles/light.json`, `styles/dark.json`) and follows the app theme. The package is read from local storage through a `pmtiles://file://<absolute path>` source. There is no network access for map drawing and no remote style, tile or glyph URL.

The APK bundles Noto Sans Bold glyphs for ranges 0–1279, 7680–7935 and 8192–8447. The style has no sprite; map artwork comes from the package's image index as `logo-<name>` images.

The styles define the layers and their order. What is not obvious from them:

- `land-plain`, `land` and `contours` draw the same package layer. `land` is flat land from zoom 10, and `contours` over it the height bands at every zoom, less opaque closer in. `land-plain` is flat land at every zoom, hidden until the map type is Plain. The sea is the background.
- `hillshade` shades the slopes, over the bands and under the water. Its source `heights` is a second archive inside the package, copied to `<sha256>.heights.pmtiles` beside it when the map is opened (`PmtilesArchive.copyHeights`) and removed with the map. For a package without heights, or when there is no room for the copy, `VectorStyle` leaves the source and the layer out.
- `water`, the rivers and lakes on the land, has the color of the sea and lies under the coast line, so that a river mouth has no edge. In a package with heights it holds the sea too, which keeps the shading off it.
- `borders-*` are the borders of countries and, fainter, of states, under the roads. Dashes and dots tell them from the plain dashes of ferry lines and secret roads.
- Roads over other roads have layers of their own (`elevated-*`), one set per level, above everything on the ground. They look the same as on the ground. What tells above from below are the `fades-*` layers over the roads of each level: near a crossing the road below goes darker and the one above stays as it is (light) or goes lighter (dark). There is no shadow.
- `countries`, the names of countries and states up to zoom 9, is the last layer, over `places`: the renderer finds room for the names of the top layer first, so a city gives way to a country.
- Secret roads are dashed and have layers of their own, so that a setting can hide them.
- The app adds the route and its stops, the destination pin and the truck. The route lies over the roads and buildings and under the map's icons and names (`VectorStyle.FIRST_ICON_LAYER`).

### Camera

- Minimum zoom is the package's minimum; maximum is a few levels past the package's, by over-zoom. Tilt gestures are disabled.
- Follow mode zooms by speed and by the next maneuver: out as the truck goes faster, back to street level as a maneuver comes. **Map zoom** in Settings draws all of that larger or smaller (`MapZoom`). Touching the map ends following; the Recenter button resumes it, with the automatic zoom.
- Heading-up is tilted, with the truck low on the screen to show the road ahead; north-up is flat. A setting picks the one to start with. The compass button switches between them while following; after the map was moved by hand it only tilts or flattens it, or turns it back to north.
- With no marker the first camera is on the middle of the package's `home` (the game's part of the map; the whole package without one), one zoom level closer than all of it fits. Zoomed all the way out, the whole package fits the screen.
- A long press drops a pin ([Finding a place](#finding-a-place)), only while connected and on the map the game runs.

### Files

`MapScreen` only joins the parts; each has a file in `ui/map`.

| File | What |
|---|---|
| `MapScreenState.kt` | What the person has done: following, the place looked at, the open details and panel |
| `MapRoom.kt` | How the screen is shared, as numbers only: `MapRoom` (what covers the map, where the camera puts the truck or a place) and `HudFit` (what fits at this size and text). Covered by `MapRoomTest` |
| `MapHud.kt`, `DashboardHud.kt` | Where everything over the map stands, on the map and on the dashboard, from one `Hud`: the state, the `Drive` (what there is to show), the room and the actions |
| `HudNotices.kt`, `HudButtons.kt` | The next turn with what there is to say under it, and the buttons with the clock and the status |
| `MapDetails.kt`, `MapPanels.kt`, `PlacePopup.kt` | The details of a pressed card, the search and button panels, and the popup of a place |
| `DrivingPreview.kt`, `MapPicture.kt` | The driving screen made small, for the page that chooses its look |
| `MapLook.kt` | The colors of the map, the route and the truck for each style of the dashboard |
| `VectorMapView.kt`, `OwnLayers.kt`, `MapViewLifecycle.kt` | MapLibre: the camera and the style, the app's own layers (route, pins, truck), and the view's lifecycle |

### When the truck and route are drawn

- A position becomes a marker only if the data is fresh, the game matches, the game's `sourceMapId` equals the package's, the heading is finite and the position is inside the package extent. Otherwise no marker is drawn and a banner explains why.
- Routes are drawn only when ready and the map matches; progress counts only when the route revision equals the data's and the data is fresh. A notice says when no road leads to the place, or when the map has no route data and must be built again on the PC. Another says to update the PC when its `hello` does not promise `guidance`: the route is drawn then, but nothing tells the turns.

### What floats over the map

Cards, square buttons and round readings float over the map in neutral black on white (the brand navy in the dark theme), so the middle of the screen stays the map's.

| Where | What |
|---|---|
| Top left | The turn card, with the distance to the next traffic light on the route at its side and the lanes to use along its foot, under it the banners, and the offers of a stop |
| Top right | The game clock and the status pill, then Buttons, Navigate and Settings |
| Right side | Voice (only when a route is shown), the compass, and Recenter (only after the map was moved by hand) |
| Bottom left | The readings: speed, engine, fuel |
| Bottom right | The cards for low fuel, the lamps, the damage and the break and the sleep, over those of the job and the arrival |

**Units.** The wire is metric; the screen and the spoken directions are metric or US. **Units** in Settings (`UnitsChoice`) is By game by default: US while American Truck Simulator runs, or its map is open before the game is known, and metric otherwise. A battery stays in kWh. The conversions are in `presentation/Units.kt` in `:core`.

**Readings.** Five layouts (`MapLayout`), of which `GaugeCluster` draws the chosen one: Digital (`DigitalGauges.kt`) shows large figures in rings, Panel (`PanelReadings.kt`) all of them on one card, LCD (`LcdReadings.kt`) on the glass of a segment display, Minimalist (`MinimalistReadings.kt`) small chips, with the cards and buttons small too (`LocalSmallOverlay`), and Classic (`ClassicGauges.kt`) black instruments with needles. On a narrow screen (under 600 dp, a phone held upright) the cards and buttons are small in every layout, the arrival is a strip of two lines, as on the dashboard, and the figures and dials are 70 % of their size (the panel and the display 75 %). On a wide one the readings, the turn and the cards at the right are 90 % of theirs (`CARD_SHARE`), and the readings of a phone on its side 85 %; the buttons keep their size.

In the digital layout the speed's ring fills in segments of 5, up to the last figure of the classic dial. The road's limit is a red mark on it, with the stretch past it in red, and its sign stands in the ring's opening; the set speed of the cruise control is over the figure, with a pointer in the ring. The engine's ring has the gear in it, and the fuel's how far it goes. The small cards are round there (`OverlayLook.ROUND`): each picture on a disc, the damage in a ring of its share, and a label over the figure, which a small card leaves out.

The classic instruments are black in a chrome rim in either theme, with the needle, hub and colors of the retro dashboard. The numbers are drawn over the needle, so it never hides the one it points at. The road's limit and the set speed stand in the corners under the speed's dial, and the gear is the large figure on the engine's.

In the panel layout the engine's speed is a row of bars, one for each 100 rpm, green where it runs best and red where too fast. Under it stand the speed with the limit's sign, over a bar on which the limit is a red mark; a tile with the gear and the set speed of the cruise control, a dash while there is none and the gear is hidden; and the fuel in eight parts with how far it goes. The card is as wide as what is shown needs. The small cards are one card there too (`JoinedFigures`), with a line between two figures, and each part still opens its own details.

In the LCD layout the readings are digits of seven segments, drawn and not a font; those that are off show faintly. The engine's speed is bars that rise, red where it runs too fast, with a line under those where it runs best. Under it stand the speed with the limit's sign and the set speed of the cruise control, the gear over the engine's speed, and the fuel in eight parts with how far it goes. The display has colors of its own for day and night. The small cards are one display too, with the numbers in segments and no labels. So is every other card that tells something: the turn, the arrival, the job, the notices, the clock and the state (`CardFace`, with `Figure` for the numbers). The details a press opens, the popup over a place and the two panels stand on the same glass, in the app's own letters.

**Buttons and cards.** What floats over the map is made of what the readings beside it are (`OverlayLook`, given to all of it by `MapOverlay`):

| Look | Buttons | On (Voice, Buttons) | Cards |
|---|---|---|---|
| Digital | Round | Teal | White or navy, the small ones round |
| Panel, Minimalist, Modern | Rounded squares | The accent color | White or navy; Modern's own black |
| LCD | The glass of the display in a frame | The display turned over: a lit ground | The same glass |
| Classic | Round and black in a chrome rim | A green picture, as the cruise control's | Black with a chrome edge, in either theme |
| Retro | Black with a chrome edge | Amber | The same, as the bar of lamps |
| Road signs | White with a black edge, and flat | The blue of the signs | The same white plates; the turn and the arrival on a blue sign (`BlueSign`), and the clock and the state written on the panel without a card |
| VFD | Black glass in a thin line, with small corners | A lit picture | The same glass, with every number in segments; the turn is in amber (`TurnDisplay`), and the clock and the state stand on the panel without a card |
| Cockpit | Black in a thin line, with small corners | A picture in cyan | The same plates, with the way in magenta (`TurnPlate`); the state stands under the clock, on the panel without a card |

Only the face differs: a button's size, place and touch area do not. The red of the compass is the display's in LCD, that of the needles in Classic and Retro, that of the limit's sign among road signs, and that of what warns on the VFD and in the cockpit.

In all five layouts:

- The speed is red when faster than the road allows, which a screen reader is told too.
- The engine's bands are the same for every truck, as the PC does not send the engine's own limit (ASSUMPTION: typical for a heavy diesel).
- Fuel has no bar or ring while the size of the tank is not known, and is red while the game's low fuel warning is lit or it does not last to the job's destination.
- Each `TelemetryWidget` can be shown or hidden in Settings; the others take the room of a hidden one. Hiding fuel also hides the low fuel card, but not the trip warnings under the turn card, and the map then has the offer of a gas station in its place.

**Dashboard.** The screen mode (`ScreenMode`) can make the driving screen a dashboard instead (`Dashboard.kt`), laid out as a truck's. It has colors of its own whatever the theme, and the layout above does not apply. It is made for a screen on its side only, and locks the driving screen to that, either way up (`LandscapeOnly`); the other screens turn as they like. Android takes no notice of the lock in a split screen and, from version 16 on, on a tablet (a smallest width of 600 dp or more): the parts then stand in the upright window as they do in a wide one. Its style (`DashboardStyle`) is **Modern** (`ModernGauges.kt`), **Retro** (`RetroGauges.kt`, as in an American truck; `Leather.kt` works out the grain of the panel itself, so no picture is shipped), **Road signs** (`SignGauges.kt`, `SignRow.kt`), which is light, or **VFD** (`VfdGauges.kt`, `VfdCards.kt`), all in segments and blocks on black glass, or **Cockpit** (`CockpitTapes.kt`, `CockpitRow.kt`), after the main display of an airliner. The last three have a layout of their own ([Road signs](#road-signs), [VFD](#vfd), [Cockpit](#cockpit)). All show the app's own map styles in other colors (`MapRecolor` in `:core`, picked by `MapLook`): the dark one, and for the road signs the light one.

Modern and Retro are laid out so:

| Where | What |
|---|---|
| Along the top | The game clock and the status, the bar of lamps, then Buttons, Navigate and Settings |
| The sides | Two gauges of the same size: the speed, with the limit, the cruise control's set speed and the odometer, and the engine with the gear. Modern has the gear in the middle and the engine's speed in small figures; Retro says the speed on a display too, as the needle hides the number it points at |
| Under the speed | Small gauges for the fuel, the AdBlue and the brakes' air |
| Under the engine | Small gauges for the coolant's temperature, the oil's pressure and the battery's voltage |
| Between the gauges | The map, 30 % of the width, and under it the times left, the damage and the job. On a phone on its side it is 42 % or more, with the arrival under the map too; while a panel is open at the side it is 30 %. Then, and on a small phone, the job is only its picture there |

What differs from the map screen:

- The small gauges are worked out in `:core` (`Instrument`). Red on a scale is where the game says it warns; without that level there is no red. The scales end at 10 bar for the air, 7 bar for the oil and 40 to 120 °C for the coolant; the battery's is that of a 24 V system, or of a 12 V one where the level it warns at (or, without it, the voltage) is below 18 V (ASSUMPTION: these fit the game's trucks).
- The lamps (`Telltales.kt`) stay dark while off, and are not there when the game does not tell of them. While a warning is lit a press on the bar tells what it is.
- The next turn and, except on a phone on its side, the arrival are low strips on the map itself (`TurnStrip`, and `ArrivalCard` as a strip); the camera keeps the truck in what they leave clear. On a phone on its side the lanes take the place of the turn's words. There a trip warning takes the place of the arrival for eight seconds, and so does news from the game, that also with large text. On a phone on its side and with large text on a wide screen Voice and the compass stand with the buttons at the top.
- The times left, the damage and the job are the map screen's cards (`FigurePill`) as a part of the panel (`LocalDashboardStyle`).
- The offer of a stop is not shown by itself: the gauge or card of what runs out opens to the same button.
- What it shows is chosen apart from the map's (`AppSettings.widgets`), the lamps and the small gauges too; Settings lists those the map screen does not have only in this mode (`TelemetryWidget.dashboardOnly`).
- The Navigate panel stands where the engine is. A place looked at has a low card in the place of the arrival (`PlaceStrip`), and the map takes the room of the trip too.
- The map's view cannot be clipped to a shape, so its round corners are painted over it.
- The device's text size makes the words beside the gauges at most 1.25 times larger.

#### Road signs

This style draws the panel as road signs, by the same `DashboardHud` and `DashboardLayout` with a policy of its own (`signsPolicy`). It differs from Modern and Retro in this:

| Where | What |
|---|---|
| Left, 36.5 % of the width | Two white plates (`SignSpeed`, `SignEngine`): the speed with the limit's sign, the odometer and the set speed over a road, driven as far as the speed, with a red mark at the limit; and the gear on green beside the engine's speed. A plate with nothing to show leaves its room to the other one, or to the map |
| Right | The map, with the turn (`TurnSign`) and the arrival on blue signs at its left and Voice and the compass in the corner across, on a phone on its side too. The camera keeps the truck, and a place looked at, in the part beside the signs (`MapCover.left`). On a map narrower than 420 dp, as beside an open panel, the signs are as wide as it is and the truck stands between them |
| Along the bottom | `SignRow`: a blue sign for each small gauge, the damage, the times left, and the job on a yellow one. They share the whole width, and one that has something wrong turns red |

- The words on the plates and in the row are sized with their sign, not with the device's text size, and get smaller where they would not fit.
- The Navigate panel takes the right of the map, over the row. A place looked at has its card (`PlaceStrip`) in the place of the arrival, and the row stays.

#### VFD

This style is a vacuum fluorescent display: what is lit is blue-green, green where the engine runs best, amber for the gear and the way on, and red for what warns, and the segments that are off show faintly. It has a policy of its own too (`vfdPolicy`):

| Where | What |
|---|---|
| Left | One under the other, with a line between: the engine's speed as bars that climb under a curve (`VfdEngine`); the speed in large segments with the limit, the set speed, the odometer and the gear in its frame (`VfdSpeed`); and the small gauges as blocks, three in a row or two where they would be too narrow, with a red line under the blocks where the game warns (`VfdInstruments`). One with nothing to show leaves its room to the others or, where none has, to the map |
| Right, 37 % of the width | The map over the times left, the damage and the job. On a phone on its side it is as wide as in the other two, with the arrival under the map |

- The digits are those of the LCD layout (`SegmentDigits`), with the letters of a gear. The parts at the left are sized by their room, not by the device's text size.
- The map draws a road as two edges with nothing between them, brighter for the larger roads (`MapRecolor.VFD`), and the route in amber.
- The lanes stand beside the distance where they fit there; the turn's words are then said to a screen reader only.
- The Navigate panel takes the right side. The map moves beside it, and the gauges get narrower.

#### Cockpit

This style is laid out as the main display of an airliner, and its colors mean what they do there: green is as it should be, cyan is what the driver set, magenta is the way to go, and red is a limit or what warns. Its policy is `cockpitPolicy`:

| Where | What |
|---|---|
| Left | The speed on a tape that runs behind a window with the figure (`CockpitSpeed`): over it the set speed and the limit's sign, under it the unit and the odometer. What is over the limit is striped red along the tape, and a cyan mark stands at the set speed, or at the end of the tape while that is out of sight |
| Middle | The map, under a tape of the heading (`HeadingTape`), with the turn and the arrival at its left and Voice and the compass in the corner across. The truck keeps the middle, under its heading, but for a place looked at |
| Right | The engine's speed on a tape under the gear (`CockpitEngine`), green along it where the engine runs best and red where it is too fast |
| Along the bottom | `CockpitRow`: an upright scale for each small gauge and the damage, dark red where the game warns, then the times left and the job |

- A tape that shows nothing leaves its room to the map.
- The heading is the truck's, also while the map has north at its top.
- Two dashed arcs ahead of the truck say how far the road there is (`RangeRings` in `:core`), at round distances that go by how close the map follows. They are layers of the map itself, in game meters as the distance to the turn is, and are there only while the map follows the truck.
- What is on the tapes and in the row is sized with them, not with the device's text size.
- On a map narrower than 420 dp, as beside an open panel, the turn and the arrival are as wide as it is.
- The Navigate panel takes the right side, over the row; the map gets narrower and the tapes move with it.

**Cards.** Each is there only while there is something to say:

- the game time left until the next mandatory break and until the driver has to sleep, red under one hour, the sleep also where it comes before the job's destination. Both are one widget (`TelemetryWidget.REST`), with only the break where the two are the same;
- low fuel, with the range;
- the warning lamps that are lit;
- the worst damage, once a part is damaged by a whole percent (red from 20 %);
- the job (`JobCard`), or the next stop of a coach job. The time left is red once it is up or where it does not last to the destination. Where there is little room the card is one figure, the time, or its picture;
- on a route, the arrival, with how much of [the trip](../../docs/navigation.md#the-trip) is done and the way left ([how it is counted](../../docs/navigation.md#distance-and-time-on-the-panel));
- for eight seconds, a fine, a toll, a crossing by ferry or train, or a delivery that happens while the app is connected.

A press on any of these but the last, or on the fuel reading, opens its details without dimming the map; another press, or Back, closes them. Those of the break, the sleep and the fuel say whether what is left reaches the job's destination and offer a way to a rest place (not while already led to a chosen point) or a gas station; those of the damage offer a repair service.

**Offers.** **Find gas station** appears while the low fuel warning is lit and **Find rest stop** within the last hour before sleep or a break, each only where the widget of the fuel or the rest is hidden: a widget is red then and opens to the same button. Both are hidden while the truck is already led to a chosen point, a place is being looked at or the panel stands beside the map, and each while a stop of its kind is on the way.

**Trip warnings.** That the time to the sleep, the fuel or the time to the delivery does not last to the destination ([how it is judged](../../docs/navigation.md#distance-and-time-on-the-panel)) is said under the turn card for eight seconds, and again only once it was over for a minute; the red reading stays. It is not said beside the offer of the same stop. While the job is hidden no reading shows a delivery that will be late: that is said for as long as it is true.

**Fitting the screen.** `MapCorners` measures each corner on its own: the bottom ones first, then each top one in the height its own side leaves. On a short or narrow screen, or with large text, cards share a row, lose their words or give way, so that the turn card stays whole and no card covers another; there the lanes (`LaneArrows.kt`) take the place of the turn card's words, which a screen reader still says. On a small phone with large text Voice, the compass and Recenter stand at the top left, across from the other buttons (`HudFit.sideOnTop`), and a trip warning that a red reading tells too is left out where it would be cut off. Text follows the system size up to a cap (`HudMaxFontScale`). When data stops coming, what the cards and readings show is dimmed.

**Stops on the way.** While the truck is led somewhere, the popup over a place also has **Add stop**; **Navigate here** leads straight to the place and drops the stops. The details of the trip list the stops with a button to remove each. When no road leads to one, the banner that says so has a button that removes the stop added last. The rules of stops are in [Destination](../../docs/navigation.md#destination).

### Finding a place

**Navigate** opens a panel that works with or without a job. On a wide screen it stands down the right edge, beside the map; on a narrower one it takes the whole width and is gone once something is picked. It says so when the PC cannot be asked (not connected, or another map than the game runs). It holds a search for a city, company, truck dealer or landmark, whose words and results stay until they are cleared or a place is chosen, and under "Find nearby" a button each for gas stations, rest stops, repair shops and garages.

Nothing it offers is led to at once. A search result, a nearest-stop button or a long press puts a pin on the map, flies the camera to it and opens a popup above the pin (a low card under the panel while that stands beside the map) with:

- its name, and its distance by road and by ferry or train;
- for a pressed point and each nearest stop, where it is: "Near Lyon, France", only the city when the map does not say the country;
- a **Navigate here** button, which makes it the chosen point, closes the panel and centers the map on the truck again.

What the PC cannot say is left out. The nearest stops show one at a time, with previous and next buttons that fly to each. A tap on the map closes the popup of a single place; that of the nearest stops stays until its close button or Back, so a stray tap does not lose the place in the list. How places are found and ranked is in [Destination](../../docs/navigation.md#destination).

### Pressing the game's buttons

**Buttons** opens a panel (`ButtonBoxPanel`) with buttons for the truck, the radio, the cameras and the game; the map and the dashboard show the same ones. It stays open until it is closed, and only one of it and the Navigate panel is open at a time.

| Screen | Where it stands |
|---|---|
| Upright map | At the bottom, with everything else above it. Where that leaves little height, the arrival and the buttons at the top give way until it is closed |
| Wide map | Down the right edge, as the Navigate panel; on a narrower one over the right half |
| Dashboard | Where the Navigate panel stands in that style: in the place of the engine in Modern and Retro, at the right in the others |

- A button is down as long as the finger is (`ConnectionViewModel.pressButton`), so the horn sounds until it is lifted. A drag scrolls the panel and presses nothing.
- **Lights.** A filled dot is on, a ring is off, and a number is the step of the retarder (`ButtonLight` in `:core`). They come from the telemetry and not from the press. A button the game says nothing of, such as the radio's, has none.
- While nothing can be pressed the buttons are dim and a line says why (`ControlsState`, or no connection).
- The pencil puts the panel itself in order (`ButtonGridEditor`): the same grid, where a button is dragged to its place and a cross takes it off. Where the panel scrolls, the finger rests on the button first. A screen reader has the moves as actions of the button.
- The plus lists only the buttons that are not on the panel, by group (`AddButtonsDialog`). A press adds one after the others; it keeps its place in the list, with a tick, until the list is closed, and a second press takes it back.
- **Buttons on the panel** in Settings has the same grid and list, for when the panel is not seen (`ButtonBoxDialog`).

## 6. Offline map library

Storage: `<app files>/maps`. Per package: `<sha256>.pmtiles`, `<sha256>.manifest.json` and, while downloading, `<sha256>.pmtiles.partial`.

| Rule | Value |
|---|---|
| Packages kept | 4 (`maxMaps`), one per game, module, source map and profile id; least recently opened is removed first |
| Stale partial files | removed after 7 days |
| Cleanup | on start and after every save; removes unusable manifests, packages and stale partials; leaves file names it does not recognise alone |
| Manifest | `schemaVersion` 1, tiles `mvt`/`gzip`/`xyz`, extent 256 to 16384, zoom at most 24, sha256 64 hex, map id at most 200 characters |
| Downloads | one at a time (global lock), only on the user's tap, resumable; leaving the Maps screen cancels the transfer and keeps the partial |
| Open | re-check size and SHA-256 (failure deletes and says "This saved map is damaged and was removed. Download it again."), then read PMTiles metadata and match it to the manifest, then hand to MapLibre |

Maps screen: header with a Refresh button (and a Settings button when it is Home); "On this device" (Open, or Back to map and Close map on the one that is open, and Delete with a confirm dialog) and "On your PC" (already saved ones are hidden). When there are maps of both games, each list has them under the game's name, ETS2 first. Each entry shows how it fits the game: unknown ("Start the game to check that this map fits it"), matches, or differs ("Built for different mods or game files"). When the game's profile is known, the profile in play is labelled. If the PC is unreachable the saved maps still open.

Choosing what to open: at the start, while a PC is paired, the map last opened. Once the game's profile is known the app opens the saved map that fits it, only once per profile and inputs, in this order: same profile and source map, same source map from another profile name, same profile with changed inputs (opened with a mismatch notice). It never overrides a map the user closed or switched by hand, never acts during a download, and never downloads on its own.

## 7. Settings

Stored in a private SharedPreferences file `settings`. Under the link to the map library the page has six groups: the display (the style of the driving screen, the theme, the info shown and the buttons), the map, navigation and voice, the app, the paired PC, and About. The engine, the voice and the speed are shown only while the directions are spoken. Where the page is wide, as on a phone on its side, a row's choices stand beside its name and not under it. While no PC is paired it offers only Theme, Language and About: the rest changes the driving screen.

| Setting | Default | Notes |
|---|---|---|
| Screen style | Map: Digital | opens a page (`DrivingViewScreen`) with a [preview](#previews-of-the-driving-screen) of each look: Digital, Panel, LCD, Minimalist and Classic of the map, Modern, Retro, Road signs, VFD and Cockpit of the dashboard (section 5). A press takes one at once and stays on the page. Kept in `screen_mode`, `layout` and `dashboard_style`, which `DrivingView` in `:core` joins, so the map keeps its look while the dashboard is on |
| Theme | System | System, Light, Dark; both from the brand palette (section 8). The dashboard keeps its own colors, and the page says so while it is on |
| Info shown | Map: speed, limit, cruise control, fuel, warning lamps, event notices. Dashboard: everything but the damage | a row that says how many are shown and opens a dialog (`WidgetsDialog`) with a switch for each reading of the mode (section 5), grouped, with **Show all** and **Default**; the map and the dashboard each keep their own, as the shown ones in `map_widgets` and `dashboard_widgets`, so a new reading is off for who has kept settings |
| Buttons on the panel | 12: lights, high beam, beacon, wipers, the blinkers and hazard lights, engine and parking brake, differential lock, trailer, horn | opens the editor (section 5). Kept as the shown ones in their order in `button_box`; a name the app does not know is skipped |
| Map type | Terrain | Plain, Elevation or Terrain, kept in `map_type`: shows and hides the layers of the ground (`VectorStyle.groundLayers`) at once, on the map and the dashboard alike. Plain shows `land-plain`, Elevation `land` and `contours`, Terrain those and `hillshade`. Without heights in the map Terrain looks as Elevation does |
| Map zoom | 100% | a slider (`SliderRow`) from 50% to 200% in steps, kept in `map_zoom`: how large the map is while it follows the truck, on the map and the dashboard alike |
| Heading-up map | On | the map's starting orientation |
| Secret roads | On | the dashed `secret-roads-*` layers; the switch changes their visibility at once, without loading the style again |
| Traffic lights | On | the `traffic-lights` layer, switched the same way, and the distance to the next light on the route |
| Navigation mode | the PC's | Best, Shortest, Small roads ([Navigation modes](../../docs/navigation.md#navigation-modes)). Not in `settings`: the PC keeps it for all its devices, and the row shows the `mode` of its last `RouteUpdate`. It is disabled, and says why, while the PC is not connected or is too old to have modes; a mode the PC refused is told in its note |
| Speak the directions | Off | the same as the Voice button on the map; kept in `voice_on` |
| Speech engine | the device's | the engines installed on the device, by package in `speech_engine`; one that is gone means the device's. Another engine starts with its own voice. Shown only where there are several; Samsung's is left out from Android 15 on, as it then refuses other apps and Android then starts another without a word |
| Voice | Automatic | the engine's voices for the language spoken that need no internet, by number (and country where there are several), kept by the engine's name for it in `speech_voice`; one that is not there means Automatic |
| Speaking speed | Normal | Slow, Normal, Fast, against the speed the device is set to. **Try the voice** says a sample as it would be heard on the way |
| Language | the device's | English, Bahasa Indonesia, Deutsch or Português (Brasil), each written in itself; kept in `language`. It is there without a paired PC too |
| Units | By game | By game (miles in ATS, kilometers in ETS2), kilometers or miles, kept in `units` |
| Keep the screen on | On | applies while paired |
| Check for updates automatically | On | in About; kept in `check_for_updates` ([Update the app](#update-the-app)) |

The screen also has a "Forget PC" action (confirm dialog; clears the credential and resets the maps view model, saved maps stay) and the app version.

### Previews of the driving screen

`DrivingPreview` is no picture that is shipped: it draws the real `MapHud` or `DashboardHud` on a made-up drive, laid out for the size of this window (a dashboard for that of the window on its side, and as wide as the page where the others stand two to a row) and made small by a coarser `LocalDensity`. So it follows the theme, the language, the units, the text size and **Info shown**, and a change to a card or gauge shows in it by itself. In place of MapLibre it has `MapPicture`, a drawn piece of map in the colors of the styles. Its four colors of each style are copied from `light.json` and `dark.json`: change them together. A preview takes no touch and no focus, and a screen reader hears only the name of the look.

Each preview is a whole screen to build and to draw. So the page puts them in one at a time, with an empty frame until then, and keeps them all while it is open instead of only those in sight; each is kept as a picture (an offscreen layer), so scrolling draws none of them again; and a press on a look does not change what they are given.

### Update the app

`UpdateViewModel` asks `GitHubReleases` (`:core`) for a newer version when the app comes to the front, at most once every 24 hours, or an hour after a failure. A failure is told only to a person who pressed **Check for updates**. While there is a newer version the button to Settings has a dot, and a card at the top of Settings offers it. Nothing is shown over the map.

**Download and install** fetches the APK for the device (`arm64-v8a`, or `universal` where that is not the first ABI) to `<app cache>/updates`, checks it and opens Android's installer through a `FileProvider`. The first time, Android asks to allow installs from CabPilot. The checked file is kept, so a second try does not download again. Debug builds do not update, as their signature is another. The rules are in [Security](../../docs/security.md#updates).

## 8. Look and components

The app draws its own components on Compose's `foundation`; it does not use a Material library. A new screen is made of these, not of new ones.

| File | What |
|---|---|
| `ui/theme/Theme.kt` | `Cab.colors` (page, card, soft, ink, accent, danger and so on, light and dark, from the brand palette: Cab Navy, Navigation Teal, Ice White, Ink, Dark Teal), `CabShapes` (18 dp cards, 14 dp buttons, 10 dp inside them), `StatusColors`, and `MapOverlayTheme`, which makes the light ink and greys neutral over the map, or everything black in the classic layout |
| `ui/theme/Type.kt` | `CabType`: seven text sizes in Inter, and `TabularNumbers` for figures that change |
| `ui/theme/PressShade.kt` | How everything pressed answers: its whole face shades, there is no ripple. It is the default indication, so `clickable` is enough |
| `ui/components/Kit.kt` | `Text`, `Panel` (a card), `ActionButton` (primary, quiet, danger), `GlyphButton`, `Field`, `Question` (a dialog) |
| `ui/components/Rows.kt`, `Progress.kt` | The rows of a card (`SwitchRow`, `SliderRow`, `Segments`, `ChoiceRow`, `DropdownRow`), and `ProgressBar`, `BusyBar`, `BusyRing` |
| `ui/components/Glyphs.kt`, `ManeuverGlyph.kt`, `LaneArrows.kt`, `Telltales.kt` | The drawn signs: those of the buttons, the next maneuver, the lanes and the lamps |
| `ui/components/Page.kt` | The frame of every screen that is not the map: `Page` (with `toEdge` a list goes on under the navigation bar and ends with `pageEnd`), `ScreenHeader`, `SectionTitle`, `InfoCard`, `RowsCard`, `PageButton`, `Problem` |
| `ui/components/MapOverlay.kt`, `OverlayLook.kt`, `Hud.kt` | What everything over the map is made of: the buttons, the status pill, the banners, the look they take from the readings (`OverlayLook`), and how their text grows (`HudScale`) |
| `ui/components/TurnCard.kt`, `ArrivalCard.kt`, `TripLine.kt`, `Pills.kt`, `Lengths.kt` | The next turn, the arrival, the line of the trip, the pills for the next light (on a small phone with large text), the fuel and the rest, and the words for a distance or a time |
| `ui/components/Readings.kt`, `Gauges.kt`, `InstrumentRow.kt` | `Readings`, made once from a snapshot, what picks the way to draw it (`GaugeCluster`, `InstrumentRow`), and the words and signs all of them share |
| `ui/components/DigitalGauges.kt`, `ClassicGauges.kt`, `ModernGauges.kt`, `RetroGauges.kt`, `Leather.kt` | One look each, of readings that stand by themselves: `<Look>Speed`, `<Look>Engine` and so on |
| `ui/components/SignGauges.kt`, `SignRow.kt` | The road signs: the plates of the speed and the engine, and the row along the bottom |
| `ui/components/VfdGauges.kt`, `VfdCards.kt` | The VFD: the engine, the speed and the small gauges, and the trip |
| `ui/components/CockpitTapes.kt`, `CockpitRow.kt` | The cockpit: the tapes of the speed, the engine and the heading, and the row along the bottom |
| `ui/components/PanelReadings.kt`, `LcdReadings.kt`, `MinimalistReadings.kt` | One look each, of readings that are laid out together: `<Look>Readings` |
| `ui/components/DialParts.kt`, `FittedReadings.kt`, `CardFace.kt` | What several looks are made of: scales, needles and the black instrument; how readings fit the room; and the card that is glass in the LCD layout |

Teal is for the main action, what is on and the needles. Red is for danger and for what is over a limit, always with words or a sign beside it. A button is at least 48 dp, and 56 dp on the map (48 dp in the minimalist layout and on a narrow screen, where the faces are smaller than what they answer to).

## 9. Strings and languages

- The UI strings are in `res/values/strings.xml` (English), `res/values-in` (Indonesian), `res/values-de` (German) and `res/values-pt` (Brazilian Portuguese, also used for other Portuguese locales), including the plural used for spoken distances.
- Figures are written as the app's language writes them (a decimal comma in Indonesian, German and Portuguese): the default locale follows the language.
- ViewModels hold `UiText` (resource id or raw text) so the language follows the device without recreating state.
- `StringsTest` enforces: no empty text, numbered format arguments only, every translation has the same names, arguments and plurals, and no user-facing words typed in Kotlin sources.
- Not in the catalogue: gear and compass letters. The technical text of an error is never shown; one from the map view goes to the Android log.
- The German and Portuguese texts have not been read through by native speakers (ASSUMPTION: wording needs review).
- The same strings drive spoken guidance, so a missing translation would also be heard.

## 10. Build and verification

See [Development](../../docs/development.md#build) for Gradle, APK builds and license checks. The unit, integration and architecture tests are described in [TESTING.md](TESTING.md). MapLibre's native libraries make up much of the APK; see [Release artifacts](../../docs/development.md#release-artifacts) for how to compare ABI sizes.

Pairing, the local-network permission prompt, reconnect, revoked and changed identities, and offline maps have been checked on emulators. The app has also been tested on a physical Android tablet during an active ETS2 job.
