# CabPilot

**Your virtual driving companion.** By akfaiz.

CabPilot is a local-first companion for virtual truck drivers. It targets Euro Truck Simulator 2 (ETS2) first; American Truck Simulator is a later goal. A native Windows desktop app installs a telemetry plugin into the game and builds a map from your own game files. A native Android app shows live instruments and a map that follows the truck. No cloud service or account is needed to drive, pair a device or use a saved map.

> **Status: pre-alpha.** CabPilot has been tested on a physical Android tablet while driving an active job in Euro Truck Simulator 2. There is no Windows installer yet.

## What it does

| Part | What it is |
|---|---|
| **CabPilot Telemetry** (`crates/telemetry-plugin`) | A small Rust plugin that the game loads through the official SCS Telemetry SDK. It copies speed, RPM, pose, heading and more into shared memory and does nothing else inside the game. |
| **CabPilot Companion** (`apps/desktop`) | A Rust desktop app (GPUI). It finds the game, installs the plugin when you press a button, builds a map package per game profile, serves it to your devices over the local network and pairs devices with a QR code. It lives in the tray. |
| **CabPilot for Android** (`apps/android`) | A Kotlin and Jetpack Compose app. It pairs with the PC, shows live truck data, downloads and keeps maps offline, and draws them with MapLibre Native with the truck on top. It can route to a job's destination or a chosen point and give turn by turn guidance. |

The desktop app installs the plugin and builds maps. The Android app has no access to the game's folders.

### Map

The map is built from the game's own files: base game, installed DLC maps and the active map mods of the chosen profile (ProMods builds). It is a vector map in a single PMTiles file, drawn on the tablet from APK-bundled styles, offline. It holds roads (the game's secret roads apart), prefab and map areas, city and country names, facilities with the game's own icons, company logos, 3D buildings, ferry and train lines, traffic lights, elevation bands and a coast line.

### Navigation

CabPilot works out its own route on the PC from a road graph built next to the map: to the job's destination or a chosen place, by way of up to three stops. The app finds nearby gas stations, rest stops, repair shops and garages, and searches cities and companies. The route can differ from the game's GPS, which the SDK does not expose. See [docs/navigation.md](docs/navigation.md).

### Principles

- Local first. No cloud, no account, no analytics.
- Official telemetry interface only. No memory scanning, no injection, no changes to game archives, saves or mod load order. CabPilot installs its plugin only when asked; the DLL can be removed manually.
- Game and mod content stays on your machines. Maps and logos are read from your own installation and are never part of this repository or of a release.
- Pairing uses a QR code and a pinned, self-signed TLS identity; the server only listens on private network addresses. See [docs/security.md](docs/security.md).

## Quick start

Use Windows with the Rust MSVC toolchain, plus a JDK and the Android SDK to build the APK. See the [development guide](docs/development.md#prerequisites) for prerequisites.

```powershell
.\scripts\build-desktop.ps1
.\scripts\build-android.ps1 -Target arm64-v8a
```

Open the desktop executable from `dist/cabpilot-desktop/` with `cabpilot_telemetry.dll` beside it. Install the debug APK from `dist/`, connect the tablet and PC to the same network, then use **Devices → Add device** to pair the tablet. The desktop app's Overview walks through plugin installation and map setup.

## Documentation

- [Documentation index](docs/README.md) — architecture, app behavior, formats and protocols.
- [Crates](crates/README.md) — what each Rust crate does and how they depend on one another.
- [Development guide](docs/development.md) — setup, builds, release artifacts and developer tools.
- [Testing](docs/testing.md) — automated tests, fixtures and recorded checks.

## Roadmap

- **Expand mod and route support:** editable mod order, a map-module override, unpacked mods with map data, better depot destinations, built-up-area speed limits in route times, turn restrictions beyond the lanes a junction offers, and search for landmarks and dealers. See [navigation limitations](docs/navigation.md#known-limitations).
- **Polish the apps:** dashboard presets beyond the three layouts and the switch for each reading, plugin uninstall, in-app identity reset, and a decision on keeping the desktop map preview. Check with the real game that [the plugin can be installed after the game exits](docs/telemetry.md#link-states-stale-paused-disconnected).
- **Prepare releases:** Windows installer, signing and verified updates; Android packaging and compatibility; accessibility and security reviews; performance checks, license notices and user documentation.
- **Later:** layout editor, trip history, American Truck Simulator, Linux and Steam Deck, macOS, differential map updates and more map layers.

## License

Copyright (C) akfaiz and CabPilot contributors. CabPilot is free software under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`); see [LICENSE](LICENSE).

The license covers CabPilot's own code only. Game archives, mod content, extracted maps and SCS trademarks are not part of this repository and are not covered by it. CabPilot is not affiliated with or endorsed by SCS Software.

Contributing: see [CONTRIBUTING.md](CONTRIBUTING.md).
