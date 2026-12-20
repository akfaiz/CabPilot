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

State order in `MainActivity.AppRoot` decides what the user sees; there is no navigation graph library.

| Order | Screen | When |
|---|---|---|
| 1 | Blank until stored state is loaded | startup |
| 2 | Confirm pairing | a scanned or opened link is waiting; shows the PC name and address and a Pair button |
| 3 | Scan | camera preview; reports the first QR text once; never logs it |
| 4 | Onboarding | first run (not paired): title, three numbered steps (open Devices on the PC, Add device, scan), "same Wi-Fi" note, Scan button, and a "No camera?" section with link and optional PC address fields |
| 5 | Permission | local-network permission not granted (SDK 37 and later) |
| 6 | Settings | opened from Home or Map |
| 7 | Maps library | opened from Home or Map |
| 8 | Map | a map is open |
| 9 | Home (dashboard) | default when paired |

Back from Settings or Maps returns to Home. Terminal link states (removed on the PC, PC identity changed) show Home with a "Pair again" action instead of retrying.

Home shows speed, gear, rpm and heading readouts (row in landscape, column in portrait), dimmed to 45% when the data is not live. With no map open it shows "No map open yet" and a "Choose a map" button. The screen stays on while paired and no pairing prompt is open, if the setting is on.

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

Layers in the style, bottom to top: background, contours (fill, up to zoom 11), coast, prefab areas (light, dark, green, other), building footprints, routes (ferry and train lines), hidden roads (from zoom 12), road casings (local, junction, main, motorway, from zoom 11), roads in the same four classes, secret roads (the same four classes, dashed), 3D buildings (fill-extrusion, from zoom 13), points of interest, company logos, place names for POIs (from zoom 12), route names (from zoom 8), country names (up to zoom 9), city names.

Added by the app on top of the style:

| Layer | Detail |
|---|---|
| Route | white casing (width 10) and a line (width 6) in the theme's tertiary colour |
| Destination | circle pin, radius 9, error colour |
| Truck | arrow symbol rotated by the game's heading, map-aligned |
| Map artwork | Facility icons, company logos and road shields are read from the package's image index and added to the style as `logo-<name>` images |

Camera:

- Minimum zoom is the package's minimum; maximum is the package's maximum plus 4 (over-zoom).
- Tilt gestures are disabled; compass, attribution and logo are hidden.
- Follow mode starts at zoom 15.5, within the package's camera limits, and keeps the user's zoom afterwards. Heading-up uses 45 degrees of tilt and a look-ahead padding of 0.28 so the truck sits low on the screen. North-up is flat. The default is heading-up (setting `headingUp`, default on); a button toggles per session.
- Touching the map ends following ("map moved by hand"); the Recenter button resumes.
- With no marker the first camera shows the whole package.
- Long-press sets a destination, only when the link is connected and the map matches the game.

Identity gate (the truck is drawn only when it is safe to):

- A position becomes a marker only if the data is fresh, the game matches, the game's `sourceMapId` equals the package's, the heading is finite and the position is inside the package extent. Otherwise no marker is drawn and a banner explains why.
- Banners: unknown map ("The game's map isn't known yet, so your truck is hidden." with a variant while driving that points to the PC), mismatch ("This map doesn't match your game, so your truck is hidden. Choose another map in Maps."), waiting for position, and "Your truck is outside this map."
- Routes are drawn only when ready and the map matches; progress counts only when the route revision equals the data's and the data is fresh. Notices: "No road found to this place from here", "This map has no route data on the PC. Build the map again on the PC."

Overlays: status chip (state and "GAME - module"), Maps and Settings buttons, voice button (only when a route is shown), Recenter, orientation toggle, speed card (speed, gear, heading) and the route card. The route card shows a maneuver glyph with words and distance, a summary of distance and time, "You have arrived", "Off the planned route, finding a new one" when more than 40 m off, or "Planned route", and a button to clear the destination.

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

Maps screen: header with Close map and Refresh; "On this device" (Open, Delete with a confirm dialog) and "On your PC" (already saved ones are hidden). Each entry shows how it fits the game: unknown ("Start the game to check that this map fits it"), matches, or differs ("Built for different mods or game files"). When the game's profile is known, the profile in play is labelled. If the PC is unreachable the saved maps still open.

Choosing what to open: the app opens a saved map by itself only once per profile and inputs, in this order: same profile and source map, same source map from another profile name, same profile with changed inputs (opened with a mismatch notice). It never overrides a map the user closed or switched by hand, never acts during a download, and never downloads on its own.

## 7. Settings

Stored in a private SharedPreferences file `settings`.

| Setting | Default | Notes |
|---|---|---|
| Theme | System | System, Light, Dark; Material 3 schemes from the brand palette (Cab Navy, Navigation Teal, Ice White, Ink, Muted Slate, Dark Teal) |
| Keep screen on | On | applies while paired |
| Heading-up map | On | the map's starting orientation |

The screen also has a "Forget this PC" action (confirm dialog; clears the credential and resets the maps view model, saved maps stay) and the app version.

## 8. Strings and languages

- The UI strings are in `res/values/strings.xml` (English) and `res/values-in/strings.xml` (Indonesian), including the plural used for spoken distances.
- ViewModels hold `UiText` (resource id or raw text) so the language follows the device without recreating state.
- `StringsTest` enforces: no empty text, numbered format arguments only, every translation has the same names, arguments and plurals, and no user-facing words typed in Kotlin sources.
- Not in the catalogue: error text that comes from `:core` or the network library (raw text), and gear and compass letters.
- The Indonesian text has not been read through by a native speaker (ASSUMPTION: wording needs review).
- The same strings drive spoken guidance, so a missing translation would also be heard.

## 9. Build and verification

See [Development](../../docs/development.md#build) for Gradle, APK builds and license checks. The unit, integration and architecture tests are described in [TESTING.md](TESTING.md). MapLibre's native libraries make up much of the APK; see [Release artifacts](../../docs/development.md#release-artifacts) for how to compare ABI sizes.

Pairing, the local-network permission prompt, reconnect, revoked and changed identities, and offline maps have been checked on emulators. Physical-tablet and release checks are listed in [Testing](../../docs/testing.md#open-verification-list).
