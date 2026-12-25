<p align="center">
  <img src="apps/desktop/assets/icons/app-128.png" width="96" height="96" alt="">
</p>

<h1 align="center">CabPilot</h1>

<p align="center">
  Turn your Android phone or tablet into a dashboard, GPS and button box<br>for Euro Truck Simulator 2 and American Truck Simulator.
</p>

<p align="center">
  <a href="#getting-started">Getting started</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

CabPilot is a second screen for your truck. A desktop app for Windows and Linux runs beside the game, builds a map from your own game and mods, and sends everything to your Android device over your home network. No cloud and no account.

<table>
  <tr>
    <td width="50%"><img src="docs/images/navigation.webp" alt="The map with the route, the next turn and its lanes, the speed and the arrival time"><br><sub>The map, with the next turn and the lanes to use</sub></td>
    <td width="50%"><img src="docs/images/button-box.webp" alt="The button box open beside the map"><br><sub>The button box</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/dashboard-modern.webp" alt="Speed and engine gauges on both sides of a small map, with lamps above and small gauges below"><br><sub>The dashboard, Modern style</sub></td>
    <td width="50%"><img src="docs/images/dashboard-retro.webp" alt="The same dashboard with round dials and needles"><br><sub>The dashboard, Retro style</sub></td>
  </tr>
</table>

> [!NOTE]
> **CabPilot is pre-alpha.** There is no published release yet, so for now you build it yourself. It has been tested on an Android tablet during a job in Euro Truck Simulator 2; American Truck Simulator has had less testing.

## Features

- **Live dashboard.** Speed, speed limit, gear, fuel and the time left until you must rest, over the map or on a full truck dashboard.
- **Maps that match your game.** Built from your own game, DLC and map mods, and kept on your device for offline use.
- **Turn-by-turn navigation.** Spoken directions, the lanes to use and up to three stops, to your job's destination or any place you pick.
- **Button box.** Tap to work the lights, brakes, cruise control, radio, cameras and more. You choose the buttons and their order.
- **Places nearby.** Find the nearest gas station, rest stop, repair shop or garage, or search for a city or company.
- **Timely warnings.** Know when your fuel, your sleep or the delivery deadline will not last to the destination.
- **English, Indonesian, German and Brazilian Portuguese**, in both apps.

CabPilot plans its own route, because other programs cannot read the one on the game's GPS. The two can differ.

## How it works

```mermaid
flowchart LR
    game["ETS2 / ATS"] --> desktop["CabPilot on your PC"]
    desktop -->|home network| android["CabPilot on your phone or tablet"]
```

1. A small [plugin](crates/telemetry-plugin) in the game passes on what your truck is doing. The desktop app installs it when you ask.
2. The [desktop app](apps/desktop) builds your map, plans the route and sends both to your device.
3. The [Android app](apps/android) shows the map, the dashboard and the buttons.

[Architecture](docs/architecture.md) has the technical details.

## Privacy and safety

- **It stays at home.** No cloud, no account and no analytics. Your data only goes from your PC to your own device.
- **Your game stays as it is.** CabPilot never changes your saves, your mods or the game's files. It only adds its plugin, which you can remove from inside the app.
- **Only your devices.** A device joins with a QR code and your approval on the PC, and the connection is encrypted. See [Security](docs/security.md).

## Getting started

You need:

- a PC with Euro Truck Simulator 2 or American Truck Simulator, on Windows, or on Linux through Proton (made for the Steam Deck);
- a phone or tablet with Android 8.0 or newer, on the same network as the PC.

### Build it

Until the first release, build both apps on Windows. Install the [prerequisites](docs/development.md#prerequisites), then run in PowerShell, from the repository root:

```powershell
.\scripts\build-installer.ps1
.\scripts\build-android.ps1 -Target arm64-v8a
```

The installer and the Android app are then in `dist/`. For Linux, `.\scripts\build-appimage.ps1` builds an AppImage in a container; [CabPilot on a Steam Deck](docs/development.md#cabpilot-on-a-steam-deck) has the setup.

### Set it up

1. On the PC, run `cabpilot-<version>-windows-x86_64-setup.exe` and follow the checklist on the **Overview** page. It installs the plugin and builds your map.
2. On your phone or tablet, install the `.apk` file.
3. On the PC, choose **Devices → Add device** and scan the QR code with the Android app.
4. Download the map on your device, start the game and drive.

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

1. **First release:** ready-made downloads for Windows, Linux and Android, verified updates, and a user guide.
2. **Maps and routes:** map mods that are unpacked folders, the gates of depots that have none yet, and search for landmarks and dealers. See the [known limitations](docs/navigation.md#known-limitations).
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
