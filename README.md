<p align="center">
  <img src="apps/desktop/assets/icons/app-128.png" width="96" height="96" alt="">
</p>

<h1 align="center">CabPilot</h1>

<p align="center">
  Turn your Android phone or tablet into a dashboard, GPS and button box<br>for Euro Truck Simulator 2 and American Truck Simulator.
</p>

<p align="center">
  <a href="https://github.com/akfaiz/CabPilot/releases/latest"><img src="https://img.shields.io/github/v/release/akfaiz/CabPilot" alt="Latest release"></a>
  <a href="https://github.com/akfaiz/CabPilot/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/akfaiz/CabPilot/ci.yml?branch=main&amp;label=CI" alt="CI status"></a>
  <a href="#getting-started"><img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20Android-blue" alt="Platforms: Windows, Linux and Android"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/akfaiz/CabPilot" alt="License"></a>
</p>

<p align="center">
  <a href="https://github.com/akfaiz/CabPilot/releases/latest">Download</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="docs/user-guide.md">User guide</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

CabPilot is a second screen for your truck. A desktop app for Windows and Linux runs beside the game, builds a map from your own game and mods, and sends everything to your Android device over your home network. No cloud and no account.

<table>
  <tr>
    <td width="50%"><img src="docs/images/navigation.webp" alt="The map in the Alps with the route into Innsbruck, the next turn, the speed, gear and fuel, and the arrival time"><br><sub>The map, with your route, your next turn and the shape of the land</sub></td>
    <td width="50%"><img src="docs/images/button-box.webp" alt="The button box open beside the map, with the lanes to use at the top left"><br><sub>The button box, beside the map</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/dashboard-cockpit.webp" alt="A dark dashboard with the speed and engine on moving scales beside the map and small gauges below"><br><sub>The dashboard, Cockpit style</sub></td>
    <td width="50%"><img src="docs/images/dashboard-signs.webp" alt="A light dashboard drawn like road signs, with a large speed, the speed limit and a blue turn sign on the map"><br><sub>The dashboard, Road signs style</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/screen-style.webp" alt="The Screen style page with previews of the five dashboards: Modern, Retro, Road signs, VFD and Cockpit"><br><sub>Ten looks to pick from; these are the dashboards</sub></td>
    <td width="50%"><img src="docs/images/desktop-map.webp" alt="The map preview on the PC, with shaded mountains, country borders and a search for Innsbruck"><br><sub>Your finished map, previewed on the PC</sub></td>
  </tr>
</table>

> [!NOTE]
> **CabPilot is at an early stage.** Expect rough edges; the [changelog](CHANGELOG.md#known-limitations) lists the known limitations. It has been tested on an Android tablet during a job in Euro Truck Simulator 2; American Truck Simulator has had less testing.

## Features

- **Live dashboard.** Speed, speed limit, gear, fuel and the time left until you must rest, over the map or on a full truck dashboard.
- **Ten looks to choose from.** Five over the map and five dashboards, from needles and chrome to road signs, a glowing VFD and an airliner's cockpit. Pick one from its preview.
- **Maps that match your game.** Built from your own game, DLC and map mods, and kept on your device for offline use. Shaded slopes, colors for height and borders show the lay of the land, and you choose what goes into the file.
- **Turn-by-turn navigation.** Spoken directions, the lanes to use and up to three stops, to your job's destination or any place you pick.
- **Button box.** Tap to work the lights, brakes, cruise control, radio, cameras and more. You choose the buttons and their order.
- **Places nearby.** Find the nearest gas station, rest stop, repair shop or garage, or search for a city, company, truck dealer or landmark.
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

- **It stays at home.** No cloud, no account and no analytics. Your data only goes from your PC to your own device. The one thing asked of the internet is whether GitHub has a newer version, and you can turn that off.
- **Your game stays as it is.** CabPilot never changes your saves, your mods or the game's files. It only adds its plugin, which you can remove from inside the app.
- **Only your devices.** A device joins with a QR code and your approval on the PC, and the connection is encrypted. See [Security](docs/security.md).

## Getting started

You need:

- a PC with Euro Truck Simulator 2 or American Truck Simulator, on Windows, or on Linux through Proton (made for the Steam Deck);
- a phone or tablet with Android 8.0 or newer, on the same network as the PC.

### Download

Get the files for your PC and your Android device from the [latest release](https://github.com/akfaiz/CabPilot/releases/latest):

| For | File |
|---|---|
| Windows | `cabpilot-<version>-windows-x86_64-setup.exe` |
| Linux and Steam Deck | `cabpilot-<version>-linux-x86_64.AppImage` |
| Nearly every Android phone and tablet | `cabpilot-<version>-android-arm64-v8a.apk` |
| Any other Android device | `cabpilot-<version>-android-universal.apk` |

The Windows installer is not signed, so Windows may warn you before it runs.

Both apps look for a new version once a day, which you can turn off in **Settings**, and install it when you say so. Version 0.1.0 does not have this yet: install the newer version over it, or on Linux replace the AppImage.

Keep both apps on the same version. With a desktop app of version 0.1.1 or older, a newer Android app shows the route but no directions, and says that the PC needs an update.

### Set it up

1. On the PC, run the installer, open CabPilot and follow the checklist on the **Overview** page. It installs the plugin and builds your map. On Linux, follow [CabPilot on a Steam Deck](docs/user-guide.md#cabpilot-on-a-steam-deck) instead.
2. On your phone or tablet, open the `.apk` file to install it. Android may ask you to allow installs from the app you open it with.
3. On the PC, choose **Devices → Add device** and scan the QR code with the Android app.
4. Download the map on your device, start the game and drive.

The [user guide](docs/user-guide.md) explains each step, the driving screen and what to do when something does not work.

### Build it yourself

On Windows, install the [prerequisites](docs/development.md#prerequisites), then run in PowerShell, from the repository root:

```powershell
.\scripts\build-installer.ps1
.\scripts\build-android.ps1 -Target arm64-v8a
```

The installer and the Android app are then in `dist/`. For Linux, `.\scripts\build-appimage.ps1` builds the AppImage in a container.

## Documentation

| Guide | Contents |
|---|---|
| [User guide](docs/user-guide.md) | Setup, driving with CabPilot and troubleshooting |
| [Documentation index](docs/README.md) | Architecture, app behavior, file formats and protocols |
| [Development guide](docs/development.md) | Setup, builds, release files and developer tools |
| [Changelog](CHANGELOG.md) | What each version adds and changes |
| [Testing](docs/testing.md) | Automated tests, fixtures and recorded checks |
| [Crates](crates/README.md) | What each Rust crate does and what it depends on |

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) has the ground rules and the checks to run before a pull request, and the [code of conduct](CODE_OF_CONDUCT.md) applies to everyone.

Found a bug or have an idea? [Open an issue](https://github.com/akfaiz/CabPilot/issues/new/choose). Report a security problem [in private](SECURITY.md).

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
