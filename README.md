<p align="center">
  <img src="apps/desktop/assets/icons/app-128.png" width="96" height="96" alt="">
</p>

<h1 align="center">CabPilot</h1>

<p align="center">
  Live instruments, offline maps and turn-by-turn guidance on your Android phone or tablet for Euro Truck Simulator 2 and American Truck Simulator.
</p>

<p align="center">
  <a href="#getting-started">Getting started</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

CabPilot turns an Android phone or tablet into a second screen for your truck. A desktop app for Windows and Linux reads the game's telemetry, builds a map from your own game files and works out the route. The Android app shows it all over your home network, with no cloud service and no account.

> [!NOTE]
> **CabPilot is pre-alpha.** There is no published release yet, so you build it from source. It has been tested on a physical Android tablet during an active job in Euro Truck Simulator 2.

## Features

- **Live instruments.** Speed and speed limit, RPM, gear, fuel, and the time left until you must rest, over the map in one of three layouts or on a full dashboard. Units follow the game: miles in ATS, kilometers in ETS2.
- **A map of your own game.** Built from the base game, your DLC and the active map mods of the profile you choose, in that profile's order, then kept on your Android device for offline use. It has company logos, 3D buildings, ferry and train lines and traffic lights.
- **Turn-by-turn guidance.** A route to your job's destination or to any place you pick, with up to three stops, spoken directions, the lanes to use and roundabout exits.
- **A button box.** Work the lights, brakes, radio, cameras and more from the Android device, with the buttons and the order you choose, and a light on those that are on.
- **Places on the way.** Find the nearest gas station, rest stop, repair shop or garage, or search for a city or company.
- **English and Indonesian**, in both apps.

The game's own GPS route is not available to other programs, so CabPilot's route can differ from it. See [Navigation](docs/navigation.md).

## How it works

```mermaid
flowchart LR
    game["ETS2 / ATS"] --> plugin["Telemetry plugin"]
    plugin -->|shared memory| desktop["Desktop app"]
    files["Game, DLC and mod files"] -->|read only| desktop
    desktop -->|local network, encrypted| android["Android app"]
```

| Part | Role |
|---|---|
| [Telemetry plugin](crates/telemetry-plugin) | A small Rust library the game loads through the official SCS Telemetry SDK. It copies the truck's data to shared memory and does nothing else inside the game. |
| [Desktop app](apps/desktop) | Installs the plugin when you ask it to, builds the maps, finds routes, pairs devices and serves them. It can stay in the tray. Written in Rust with GPUI. |
| [Android app](apps/android) | Shows the instruments, the map and the guidance. It never touches the game's folders. Written in Kotlin with Jetpack Compose and MapLibre. |

[Architecture](docs/architecture.md) describes the parts in detail.

## Privacy and safety

- **Local only.** No cloud, no account and no analytics. The server listens on private network addresses only.
- **Your game stays as it is.** No memory scanning or injection, and no changes to game archives, saves or mod order. The plugin is the only thing CabPilot adds to the game's folder, and you can remove it from inside the app.
- **Your content stays with you.** Maps and logos come from your own installation and are never part of this repository or a release.
- **Paired devices only.** A device joins by QR code, and the connection is encrypted and pinned to your PC. See [Security](docs/security.md).

## Getting started

### Requirements

- Windows, with Euro Truck Simulator 2 or American Truck Simulator; or Linux, with the game running through Proton (made for the Steam Deck)
- An Android phone or tablet with Android 8.0 or newer, on the same network as the PC
- To build: Rust with the MSVC toolchain, Visual Studio Build Tools, JDK 17 or newer and the Android SDK. [Prerequisites](docs/development.md#prerequisites) has the details.

### Build

In PowerShell, from the repository root:

```powershell
.\scripts\build-installer.ps1
.\scripts\build-android.ps1 -Target arm64-v8a
```

Both write to `dist/`. The installer needs [NSIS](https://nsis.sourceforge.io) 3; `build-desktop.ps1` builds the app without one.

For Linux, `.\scripts\build-appimage.ps1` builds an AppImage in a container. [CabPilot on a Steam Deck](docs/development.md#cabpilot-on-a-steam-deck) has the setup.

### Set up

1. Run `dist/cabpilot-<version>-windows-x86_64-setup.exe`, or open the app in `dist/cabpilot-desktop/`. Keep `cabpilot_telemetry.dll` beside it.
2. Follow the checklist on the **Overview** page to install the plugin and build the map of your profile.
3. Install the debug APK from `dist/` on your phone or tablet.
4. On the PC, choose **Devices → Add device** and scan the QR code in the Android app.
5. Download the map on your phone or tablet, start the game and drive.

## Documentation

| Guide | Contents |
|---|---|
| [Documentation index](docs/README.md) | Architecture, app behavior, file formats and protocols |
| [Development guide](docs/development.md) | Setup, builds, release files and developer tools |
| [Changelog](CHANGELOG.md) | What each version adds and changes |
| [Testing](docs/testing.md) | Automated tests, fixtures and recorded checks |
| [Crates](crates/README.md) | What each Rust crate does and what it depends on |

## Roadmap

In order of priority:

1. **First release:** GitHub releases with an unsigned Windows installer and an Android package signed with the project's own key (Android installs no unsigned APK), verified updates, and a user guide.
2. **Maps and routes:** read map mods that are unpacked folders, find the gate of the depots that have none yet, and search for landmarks and dealers. See the [known limitations](docs/navigation.md#known-limitations).
3. **Later:** accessibility and security reviews, a layout editor, trip history, more interface languages, and support for macOS.

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) has the ground rules and the checks to run before a pull request.

## Credits

CabPilot's readers for the game's files were written with the help of what these projects worked out about the formats:

- [TsMap](https://github.com/dariowouters/ts-map) by Dario Wouters
- [TruckSim Maps](https://github.com/truckermudgeon/maps) by truckermudgeon
- [ScsFileBrowser-RS](https://github.com/pratikpatel8982/ScsFileBrowser-RS) by pratikpatel8982
- [ConverterPIX](https://github.com/mwl4/ConverterPIX) by Michal Wojtowicz
- [SCS Blender Tools](https://github.com/SCSSoftware/BlenderTools) by SCS Software

The apps are built with [GPUI Kit](https://github.com/longbridge/gpui-kit) and [MapLibre Native](https://github.com/maplibre/maplibre-native). Every third-party component and its license is listed in the [license review](docs/licenses/README.md).

## License

Copyright (C) Ahmad Faiz. CabPilot is free software under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`). See [LICENSE](LICENSE). The telemetry plugin, which the game loads, has an [additional permission](PLUGIN-EXCEPTION.txt) for that.

The license covers CabPilot's own code only, not game archives, mod content or maps built from them. CabPilot is not affiliated with or endorsed by SCS Software. Euro Truck Simulator 2 and American Truck Simulator are trademarks of SCS Software.
