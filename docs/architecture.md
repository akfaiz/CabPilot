# Architecture

CabPilot is a local-first companion for Euro Truck Simulator 2 (ETS2) and American Truck Simulator (ATS). A plugin inside the game publishes telemetry, a desktop program on the same PC serves it over the LAN and builds maps, and an Android app shows the instruments and a map that follows the truck.

## 1. Deliverables

| Deliverable | What it is | Where |
|---|---|---|
| Telemetry plugin | `cabpilot_telemetry.dll`, a Rust `cdylib` loaded by the game through the official SCS Telemetry SDK. Copies the game's channels (all but physics and wheels), configurations and gameplay events into shared memory, and presses the buttons of the button box through the SDK's input API. | `crates/telemetry-plugin` |
| Desktop companion | One executable (`cabpilot.exe`, on Linux `cabpilot` in an AppImage; GPUI UI). Hosts the companion service (LAN API, pairing, telemetry reader, route engine), installs the plugin, builds map packages, pairs devices. Windows, and Linux with the game under Proton. | `apps/desktop`, `crates/companion-*` |
| Android app | Kotlin and Jetpack Compose. The only interactive driving surface: live gauges, the map (MapLibre Native), CabPilot routes and turn by turn. | `apps/android` |

The desktop has no driving UI: no instruments and no live map. Its Maps page can preview a built package in a window of its own (static, no truck, no telemetry) as an administrator check of a build.

## 2. Principles

| Principle | Consequence in the code |
|---|---|
| Local-first, no cloud | No account, no cloud service, no Internet requirement. The server binds private IPv4 addresses only and never opens a router port (no UPnP). Style, glyphs and tiles of the map ship in the APK or the package. The only thing asked of the Internet is whether there is a [newer version](security.md#updates), and everything works without an answer. |
| Official SDK only | The plugin uses the entry points of the SCS SDK (its telemetry and input APIs) and nothing else. No memory scanning, no injection. What goes into the game is presses of a fixed list of buttons ([the rules](security.md#the-button-box)). |
| Never modify game files | The only thing CabPilot writes into the installation is its own plugin file, when the administrator presses the install button, and it deletes that file on Remove ([Plugin installer](../crates/companion-service/README.md#plugin-installer)). Map building reads the installation and profile files; live map verification reads the game log. Saves and mod load order are never touched. |
| Untrusted input | Game and mod archives and map sectors are parsed in a child process (section 4), never in the server. Every size, count and offset is checked against the real length and explicit limits before it drives an allocation or loop; a file that does not add up is rejected, not half-trusted. |
| Own data stays local | Map packages are built on the user's PC from the user's own game files. Game archives, mod content, extracted maps, textures and recordings are never committed (`.gitignore`: `*.scs`, `*.mbd`, `*.cabrec`, `/local/`). |
| Telemetry never blocks the game | The plugin does no I/O, takes no cross-process lock and allocates nothing in the per-frame path ([telemetry-plugin](../crates/telemetry-plugin/README.md)). |
| Contracts independent of UI | The wire contract (`docs/protocol`) and the service API do not depend on GPUI or on Compose. |

### License

CabPilot is `GPL-3.0-or-later`; the rules for dependencies are in [CONTRIBUTING.md](../CONTRIBUTING.md) and the reviewed components in [licenses/README.md](licenses/README.md). The plugin is GPL code that runs inside a game that is not, so [PLUGIN-EXCEPTION.txt](../PLUGIN-EXCEPTION.txt) allows loading it into ETS2 and ATS and distributing it for that. It covers `telemetry-plugin`, `telemetry-ipc` and `scs-sdk-sys`, and nothing else; the last also carries the MIT notice of the SCS SDK.

## 3. Components and data flow

```mermaid
flowchart LR
    subgraph Game["ETS2 or ATS process"]
        SDK[SCS Telemetry SDK] --> Plugin[telemetry-plugin]
    end
    Plugin -->|"named shared memory, seqlock, one frame"| Source
    Server -->|"second region, one counter per button"| Plugin
    subgraph PC["cabpilot.exe (one process)"]
        Source[telemetry source thread, 20 Hz] --> Identity[map identity stage]
        Identity --> Nav[route stage]
        Nav --> Hub[(TelemetryHub, latest value)]
        Hub --> Server[companion-server: HTTPS, WSS]
        UI[GPUI UI, polls AdminStatus] <--> Svc[companion-service]
        Svc --- Server
    end
    Log[game.log.txt] --> Identity
    Server <-->|"LAN, pinned TLS"| Android[Android app]
    Archives[game and mod archives] --> Builder["cabpilot.exe --map-build (child process)"]
    Profile[profile.sii] --> Builder
    Builder -->|"profiles and progress, one message per line"| Svc
    Builder --> Pkg[(".pmtiles + manifest + .cabroute")]
    Pkg --> Server
    Svc -->|start, cancel| Builder
```

Live path, in order:

1. The game calls the plugin once per frame; the plugin publishes one `TelemetryFrame` (about 60 per second, the game's frame rate) into shared memory.
2. The telemetry source thread of the desktop process polls the region every 50 ms (20 Hz), converts the newest frame to a wire `TelemetrySnapshot` and tracks staleness and restarts.
3. The map identity stage attaches `sourceMapId` and `profile` when the game log proves which map the running session loaded.
4. The route stage attaches route progress and computes the CabPilot route.
5. The result lands in `TelemetryHub`, a `tokio::sync::watch` holder of the latest snapshot. Each connected device gets the newest snapshot on its WebSocket at most 20 times per second ([LAN API](protocol/lan-api-v1.md)).

The way back is the button box: a press on the device goes over the same WebSocket to `companion-server` (`controls`), into a second shared-memory region, and from there the plugin hands it to the game in its next frame. The two regions are apart so that the telemetry stays read-only to the desktop process.

Map path, in order: the service starts the same executable with `--map-build`. With `profiles` the child reads the game's profiles and the mods they name, for the list on the Maps page; with `build` it builds one; with `checkpoints` it reads those of the in-game map from the newest save, when a device asks to be led by them. The child reads archives through `scs-vfs`, assembles geometry with `scs-world`, and writes the package (`map-tiles`, [format](protocol/map-package.md)) and route graph (`map-route`); the [map pipeline](map-pipeline.md) has the steps. The service moves the files into `maps` with the manifest last. Android downloads and verifies the map package for offline use; the server uses the route graph locally.

## 4. Process boundaries

| Process | Runs | Rules |
|---|---|---|
| Game (ETS2 or ATS) | The plugin, on the game's thread | Short callbacks only. No database, no network, no archive work. No panic may cross the FFI boundary. |
| Desktop (`cabpilot.exe`) | GPUI UI thread, the service's Tokio runtime, the telemetry source thread, tray and single-instance guard | A per-user process, not an elevated service. A second launch signals the first and exits. A close request lets the user keep the process in the tray or quit it; the tray option is available only when the tray icon was created. |
| Map build (child) | The same `cabpilot.exe`, started with `--map-build` plus the tool's arguments (`profiles`, `build` or `checkpoints`) | `main` checks the flag first, before the single-instance guard, the service or any window. The child opens profiles, saves and archives and parses them outside the desktop process; it runs with no console window at a lower priority. It tells the service what it finds and how far it is in messages on standard output (`cabpilot-protocol`, `builder.rs`). |
| Android app | Client of the LAN API | Stores verified map packages locally and draws the live overlay. Has no access to the PC's game folders. |

Telemetry keeps working when a map build fails or is cancelled; a build is a separate process and cannot stall the server.

The desktop process opens no profile and no archive. To identify the running map it reads only the game log and Workshop `versions.sii` files, both bounded text, and the names, sizes and times of files, among them every file of an unpacked mod that carries map data.

## 5. Crates, apps and tools

| Paths | Responsibility |
|---|---|
| `apps/desktop` | GPUI app, tray, single-instance guard, settings, and map preview. |
| `apps/android` | `app` integrates Compose, Android permissions, camera and MapLibre. `core` implements the Kotlin/JVM client and local map library. |
| `crates` | The Rust libraries and the plugin. [crates/README.md](../crates/README.md) says what each does, what depends on what, and which dependencies are not allowed. |
| `tools` | [Developer tools](development.md#developer-tools) for map checks, archive inspection, recording or replaying drives, and making the world map in `map-tiles`. |
| `packaging` | The NSIS definition of the Windows installer, and the container that builds and checks the Linux AppImage. |
| `scripts`, `docs` | Distribution builds and documentation, including protocol specifications and shared fixtures. |

Each app, crate and tool has a README with its modules and the reference that belongs to it alone.

## 6. Desktop runtime model

```mermaid
flowchart TD
    UI["GPUI main thread: windows, pages, tray commands"] -->|"quick synchronous calls"| Admin["AdminApi (trait object)"]
    UI -->|"status() every 250 ms"| Admin
    Admin --> Svc[CompanionService]
    Svc --> RT["Tokio runtime, 2 worker threads: supervisor, server, discovery"]
    Svc --> Src["telemetry-source thread, 50 ms poll"]
    Svc --> Child["map build child process"]
```

- **Composition root** (`apps/desktop/src/main.rs`): handles `--map-build` first; otherwise acquires the single-instance guard, loads settings, starts the service, then runs GPUI with `QuitMode::Explicit`. If the service cannot start, the window still opens and says why (`UnavailableService`).
- **GPUI main thread**: window lifecycle, rendering, tray commands. A GPUI task drains tray and activation commands every 100 ms (the tray forwards its events over a std channel). Every 250 ms (`STATUS_POLL`) `Shell` has the `ServiceModel` entity read `AdminApi::status()`; the views observe the model, which notifies them only when the snapshot changed. Overview, Maps and Settings are entities that own their state; Overview asks for another page or the Add device dialog with events. The Devices page is a function of the status.
- **The seam**: `AdminApi` is a small synchronous trait; every method is quick and never waits on the network, so it is safe on the UI thread. `AdminStatus` is plain data, with problems as values that the desktop catalogue puts into words, and never carries the 20 Hz telemetry stream, so the UI cannot be driven by it. Privileged actions (pairing, approval, plugin install, map build, updating the app, revoking a device) exist only here, not on the LAN API.
- **Service threads**: a Tokio multi-thread runtime with 2 workers named `cabpilot-service` runs the supervisor (refreshes live counts every 250 ms and checks the PC's private addresses every 5 s, restarting the server on a change), the server and the discovery announcement. The telemetry source is a plain thread (`telemetry-source`), not a Tokio task. Map identity resolution polls the game log every 2 s on a blocking worker.
- **Map preview**: `features/maps/preview` draws the package with MapLibre (`mln-rs`) in the Android style, on a thread and a graphics device of its own, and hands GPUI finished pictures ([how](../apps/desktop/README.md#8-map-preview)). `map-tiles` reads the package and `map-route` finds places by name in the route data beside it; nothing comes from the network.
- **Platform**: `apps/desktop/src/platform` holds what differs between Windows and Linux: the tray (`tray-icon`), the single-instance guard, the game's Documents folder and the restart. Other targets are not supported.
- **Data folder**: `%LOCALAPPDATA%\CabPilot`, on Linux `~/.local/share/cabpilot` (`paths::default_data_dir`): server identity (`server.key` and certificate), `devices.json`, `navigation.json` (the [navigation mode](navigation.md#navigation-modes)), `controls.json` (whether devices may press the game's buttons), `checkpoints.json` (whether they may be led by the game's checkpoints), `update-check.json` (whether to look for newer versions), `desktop-settings.txt`, `maps/` (published packages), `maps-build/` (staging), `updates/` (on Windows, the installer of a newer version).
- **Development**: the `driver` feature lets a scripted UI driver run the app with its own data folder (`CABPILOT_DATA_DIR`) and loopback-only service (`CABPILOT_LOOPBACK_ONLY`). Ordinary builds ignore both variables.

## 7. Cross-cutting rules

| Rule | Detail |
|---|---|
| SI units on the wire | Meters, meters per second, liters, kilometers, radians. The UI converts to km/h or mph. Absent values are JSON `null`, never `0`. |
| Game plane is the truth | Positions, distances, routing, heading and the "is the truck inside the map" test use game meters (x east, y up, z south). The extent is half-open: a position outside has no marker and is never clamped. Only drawing uses the synthetic Mercator transform; Rust and Kotlin share `fixtures/mercator.json`. |
| One heading rule | Fixed by a recorded drive and a shared fixture; see [Heading and axis convention](telemetry.md#heading-and-axis-convention). |
| Staleness is decided by the receiver | On the receiver's own monotonic clock, from the arrival of new frames, never from timestamps the sender wrote. Threshold 1 second. The PC decides for the plugin link, the Android device for the network link. |
| Latest value, no telemetry backlog | The plugin publishes the newest frame only, and `TelemetryHub` holds one snapshot. A slow WebSocket client can skip snapshots. See [Security](security.md#4-network-exposure-and-access-control) for limits and timeouts. |
| Fail visible, not silent | An unsupported record or game version produces a named error or a labelled degraded result, not a misleading map. A missing channel is `null`, not zero. A failed install puts the old plugin back and says what to do. |
| No cross-language re-derivation | Conventions that two languages must agree on (heading, projection, pairing link grammar, discovery records, message shapes) live in a fixture that both test suites read. |

## 8. Known limits

- Windows and Linux (x86_64) only for the desktop app. On Linux only the games' Windows builds under Proton are supported, not their Linux builds.
- One service serves both games. Each has its own plugin installation, game folders, profiles and maps; a profile is told apart by game and id, as profile ids repeat across games. Map identity reads the log of the game whose telemetry is running.

Those of routes and maps are in [Navigation](navigation.md#known-limitations) and [Map pipeline](map-pipeline.md#known-limitations-and-open-items), and those of the installer and updates in [Release artifacts](development.md#release-artifacts).

See the [documentation index](README.md) for component guides and specifications.
