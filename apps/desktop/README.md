# Desktop app

The desktop app for Windows and Linux runs the companion service (LAN server, telemetry reader, map builder, plugin installer) and gives the player a small window to set it up. Related: [architecture.md](../../docs/architecture.md), [security.md](../../docs/security.md), [map-pipeline.md](../../docs/map-pipeline.md), [telemetry.md](../../docs/telemetry.md), [development.md](../../docs/development.md), [testing.md](../../docs/testing.md).

Layout: binary `cabpilot` and library `cabpilot-desktop` in `apps/desktop`. The UI holds no server logic; it talks to the service through the `AdminApi` trait in `crates/companion-service`.

## 1. Stack

The app uses GPUI Kit for the UI and `tray-icon` for the notification area. Dependency versions are in [the desktop manifest](Cargo.toml) and [workspace lockfile](../../Cargo.lock). Release builds use the Windows subsystem and open no console window. See [Development](../../docs/development.md#run-the-desktop-app) for the test driver.

The service runs on its own Tokio runtime with 2 worker threads, separate from the UI thread.

It runs on Windows and on Linux (x86_64, Wayland or X11, Vulkan), where the game is the Windows build under Proton. On Linux it has been run on a Steam Deck, and on a virtual display with a stand-in for the game under Wine in another container; see [CabPilot on a Steam Deck](../../docs/user-guide.md#cabpilot-on-a-steam-deck).

## 2. Start-up flow

1. If the first argument is `--map-build`, the process runs the [map build job](#7-map-build-from-the-desktop) and exits before the UI and service start.
2. Acquire the single-instance guard (name `CabPilot`: on Windows a named mutex and event, on Linux an abstract socket with the user's id in its name). If another instance exists, ask it to show its window and exit (observed about 100 ms). If the guard itself fails, continue with a warning.
3. Resolve the data folder: `%LOCALAPPDATA%\CabPilot`, on Linux `$XDG_DATA_HOME/cabpilot` or `~/.local/share/cabpilot` (a driver build may override it).
4. Load `desktop-settings.txt` (section 6).
5. Start the service. If it fails (damaged identity or device file, no private network, port in use), the app still opens with a placeholder service and the Overview and Devices pages say why and what to do. The service reports the reason as a value (`ServerProblem`); the words are the desktop catalogue's.
6. Start GPUI with an explicit quit mode, then language, theme, tray and the main window.
7. The window is 780 x 560, centred, minimum 640 x 480, titled from the catalogue (`app_name`).
8. A 100 ms shell loop handles second-launch activations, tray commands (Open, Quit), confirmed quit requests, and pending pairing approvals (which open the window), and a downloaded update, for which the app quits and starts it.

**Quit** in the sidebar and the Windows close button open the same confirmation. Its checkbox remembers the choice for the close button, which then keeps CabPilot in the tray or quits without asking; the Settings page changes it back. The sidebar always asks. **Keep in tray** closes the window and frees its GPU surface while the service keeps running. **Quit CabPilot** removes the tray icon, releases the instance guard, calls `shutdown()` on the service (closing streams and withdrawing the mDNS announcement), and quits GPUI. **Cancel** or Escape keeps the window open. If the tray icon could not be created, only Cancel and Quit CabPilot are offered.

Data folder contents: `identity/`, `devices.json`, `navigation.json`, `controls.json`, `checkpoints.json`, `maps/`, `maps-build/` (staging), `updates/`, `update-check.json`, `desktop-settings.txt`.

## 3. Tray

| Element | Behaviour |
|---|---|
| Icon | the same `apps/desktop/assets/cabpilot.ico` embedded in the Windows executable; Windows selects the tray size. On Linux `assets/icons/app-128.png` |
| Tooltip | the app name |
| Left click, double click | open the window (the menu does not show on left click) |
| Menu | "Open CabPilot"; a live, read-only game-status line; separator; "Quit" |

The game-status line follows Overview even while the window is closed to the tray.

On Linux the icon is a StatusNotifierItem on D-Bus. A desktop that shows none (`IsStatusNotifierHostRegistered` is false or nobody answers), such as the Steam Deck's Game Mode, counts as no tray: the app does not offer to stay in it, and closing the window quits.

## 4. Window, pages and sidebar

The window opens at 780 x 560. In Game Mode (gamescope marks its X servers with the root window property `GAMESCOPE_XWAYLAND_SERVER_ID`) it takes the whole screen, and the scale is set so that 1024 x 640 layout pixels fit: 1.25 on the Deck's own screen. GPUI's own choice there is about 2, from the screen's size in millimeters. `GPUI_X11_SCALE_FACTOR`, if set, decides instead (`platform/game_mode.rs`).

Sidebar (208 px): app name, pages in this order, and Quit at the bottom.

| Page | Contents |
|---|---|
| Overview | game connection, devices connected, server status, map identity, and the setup checklist until it is finished |
| Maps | build progress and result, then a section per game with its profiles (each with its Build button and maps) and its other maps, preview |
| Devices | server note, paired devices, Add device, Remove |
| Settings | theme, language and closing the window, what paired devices may do, each game's folders and plugin, the version and updates |

There is no Logs page and no Games page. The shell has the service status re-read every 250 ms and the views redraw only when it changed; the Devices page also redraws every 20 s so "paired 3 min ago" stays right.

### Overview

Game connection (with the game’s name once it is known), server status, connected device count and map identity appear in a card above the setup checklist. Each step has its button at the right, or under the words where both do not fit. Only the button of the next step stands out: the first unfinished step that has one.

1. **Plugin.** The state is one of unknown, game not found, chosen folder without the game, bundled plugin missing, not installed, outdated, current. The button is shown only for not installed and outdated; for a game or a chosen folder that is not found there is one that opens the game's card in Settings. One game with the current plugin finishes the step if the other merely has none; an outdated plugin or a wrong folder in either game keeps it open.
2. **Map.** Finished when a current package is available for the profile in the game log (or the only known profile; with several profiles and none in the game log, any of them). The step says which profile is ready. Otherwise the button opens the Maps page.
3. **Device.** Finished when at least one device is paired; the button opens the Add device dialog.

Once all three are finished, one summary takes the checklist’s place: the profile whose map is ready, how many devices are paired, and a reminder to download the map on the Android device. Under it a game without the plugin can still get it. A step that becomes unfinished again brings the checklist back.

If the companion service fails to start, Overview, Maps and Devices show the reason and recovery guidance in place of data the app couldn’t load.

While there is a newer version, a card under the status says so, with **Update and restart** and **What's new**, then the progress and what went wrong. A look for one that failed is told in Settings only.

### Devices

Lists each device with when it was paired, whether it is connected or when it was last seen, and a Remove button. A device is connected while one of its live streams is open, and last seen is updated when the stream closes. Remove asks for confirmation and says the device must pair again to return. A note under the title appears only when the server is starting or stopped; a failed server shows an alert with its recovery.

The Add device dialog cannot be dismissed by clicking outside. It moves through these steps:

- **Scan:** the QR code, instructions, a countdown to expiry, a button that copies the pairing link for a device without a camera, a network choice when the PC has several private addresses, and a hint to allow CabPilot on private networks when Windows Firewall asks.
- **Approve:** the device's name and address with Deny and Allow, and a countdown after which it is denied.
- **Result:** paired, expired, not completed, or unavailable with the reason.

Closing the dialog or pressing Escape withdraws the code and denies a waiting device. A pairing request opens the window even if it was closed to the tray.

The QR code is always black on white with a quiet zone, in every theme, because scanners need it. If the link cannot be encoded the dialog says it is too long and asks to restart. How pairing is secured: [security.md](../../docs/security.md).

### Maps

From top to bottom: the build's status (only once a build has been started), then a section per game, the one that runs first, with one block per game profile and the maps whose profile is not found on the PC.

- **Build status:** whose map it is, the step and progress with Cancel while running; afterwards the result, what failed and how to recover, or canceled.
- **Open Settings** is beside what the game's folders can put right: no profile found, profiles that cannot be read and a failed build. It opens the game's card there.
- **Profile list:** read by the map tool in a child process, so it never holds up the window. While the window is open the profiles are read again every 10 s, so a change to a profile or a mod shows within about that. If a reading fails for a game that has no profiles to show from an earlier one, the page says so for that game, with why and what to do, beside the other game's profiles.
- **Profile block:** the profile in the game comes first when it is verified. Each has the name, mod count, module (a ProMods map package is recognized by its file name), whether the PC's map is up to date, out of date (the mods, the game files or the map format changed) or missing, a Build button and its own maps with Preview and Delete.
- **Build button:** primary only for a profile without a current map that is being played or is the only one. A blocked profile shows why and what to do, and its button is disabled. All Build, Preview and Delete buttons are disabled while a build runs.
- **What goes into the map** is asked before every build (`build_dialog.rs`): a checkbox for each [part that can be left out](../../docs/map-pipeline.md#parts-that-can-be-left-out), as they were for the last build. **Build map** (or Enter) starts and keeps the choice in the settings; **Cancel**, Escape or a click beside it changes nothing. The line of a map says what was left out of it.
- **Preview** opens the map in a [window of its own](#8-map-preview). There is one such window: Preview on another map shows that one in it, and on the same map brings it to the front. It closes when its map is deleted or replaced, when a build starts, and with the main window.

### Settings

Cards of rows (`ui/setting.rs`): the name and explanation of a setting at the left, what changes it at the right, or under the words where both do not fit. The page scrolls to the card that gets the keyboard.

- **General:** theme (System, Light or Dark; default System), language (English, Bahasa Indonesia, Deutsch or Português (Brasil); default English) and what the close button does (ask, keep in tray or quit; default ask). The language changes the window and tray without a restart.
- **Paired devices:** two switches, on by default, that apply at once. **Button box** lets devices press the game's buttons ([what bounds it](../../docs/security.md#the-button-box)). **Game checkpoints** lets them be led by the checkpoints of the in-game map ([what is read](../../docs/navigation.md#destination)); while it is off no save is read.
- **Euro Truck Simulator 2** and **American Truck Simulator:** the game's folders and its plugin. Each installation folder defaults to Steam library discovery, and each user folder with profiles and mods to Windows Documents, or on Linux to the Documents folder in the game's Proton prefix. The row says which folder was found, or that there is none. A change applies at the next start; while one is waiting, that game's card has a button that restarts the app. The plugin can be installed and updated here as on the Overview, and removed, after a question.
- **About and updates:** the version, from `CARGO_PKG_VERSION`, whether it is the newest, and a button to look now; a newer version with the buttons to install it and to read what is new; and a switch, on by default, for looking once a day. Last, the license and a button that opens the source code on GitHub in the browser. A copy that cannot [update itself](../../crates/companion-service/README.md#updater) has a link to the download page instead.

## 5. Plugin installation

The Overview step and the Settings page use the installer in `companion-service` ([how it works](../../crates/companion-service/README.md#plugin-installer)). The installer uses the configured game installation or finds it through Steam libraries, refuses while the game runs, copies atomically with SHA-256 checks and rolls back on failure. A failure message names the folder when Windows denies access. The state and the maps folder are read again every 3 s on a background thread, and at once after an install, a removal, a build or a deletion, so reading the status never touches the disk. The plugin comes from the DLL beside the running executable. The Overview has a line for each game found on the PC, with Install or Update when there is something to do; with neither game found, it says so once. Settings has Remove when a plugin is there.

## 6. Settings file, wording and theme

`desktop-settings.txt` in the data folder has `theme=system|light|dark`, `language=en|id|de|pt-BR`, and optional `game_dir`, `game_user_dir` (ETS2), `ats_dir` and `ats_user_dir` (ATS) values, each `<key>=<absolute path>`. `map_left_out=<parts with commas between>` is what the last map was built without (nothing when absent). `map_type=plain|elevation` is the type of the map in the preview (`terrain` when absent). A missing file gives defaults, unknown lines are ignored, and a save writes a temporary file and renames it, so a crash cannot leave a half-written file.

`rust-i18n` embeds the catalogs in `apps/desktop/locales/` (`en.json`, `id.json`, `de.json`, `pt-BR.json`) in the executable. Views read the language from the GPUI app context and pass it to the translation lookup. English is the fallback. A text that names Windows has a second key ending in `_linux` (`i18n::system_key`). The locale files use `%{name}` placeholders for values like profile names; a catalog also gives the language's decimal separator. Tests check that every file has the same keys and placeholders. `companion-service` reports typed problems and refused commands, which the desktop translates. Technical details from the system or parser are shown as provided.

Theme: `apps/desktop/src/ui/theme.rs` holds a light and a dark palette applied over the GPUI Kit theme, plus shared sizes (page padding 24, card padding 16, card radius 12, spacing 12, content width 680, sidebar 208). Brand colours: Cab Navy and Ice White for surfaces, Navigation Teal for live state and the main action, a darker teal where the accent carries words on a light page. The title bar follows the theme (Windows DWM). The QR is the one deliberate exception.

## 7. Map build from the desktop

The build runs as a child process of the same executable (`cabpilot --map-build build ...`), so the GUI stays responsive and a crash or cancel cannot corrupt it. The pipeline itself is in [map-pipeline.md](../../docs/map-pipeline.md); this is what the app adds.

| Aspect | Behaviour |
|---|---|
| Launch | arguments: game installation and user folders, staging output path, map directory and module, profile id, profile file |
| Window | none (on Windows `CREATE_NO_WINDOW`) |
| Priority | below normal (on Linux a niceness of 10), so the game and the rest of the PC stay smooth |
| Output | standard output is read line by line; lines that start with `@cabpilot ` carry a JSON message (profile read, build step), the rest is for people; standard error is capped at 16 KiB |
| Cancel | the flag is polled every 100 ms; the child is killed, state becomes Canceled, nothing is published |
| Staging | `maps-build/` is cleared before and removed after each build; it must not be inside `maps/` |
| Progress and publication | see the [map build job](../../crates/companion-service/README.md#map-build-job) for progress, checks, and publish and replacement order |
| Warnings | at most 20, each cut to 200 characters |
| Delete | manifest first, then package, then sidecar; refused while a build runs |
| Listing | read again every 3 s in the background, and after a build or a deletion |

Defaults: whole map, zoom 6 to 14 (from 4 where it goes on to the whole world). The build reads the target profile's own `profile.sii`; it can differ from the last profile played. See [where build inputs come from](../../docs/map-pipeline.md#what-comes-from-where).

## 8. Map preview

A check that a package is good, not a driving view. MapLibre Native in Rust (`mln-rs`) draws the package in the Android app's own style, light or dark with the window theme, so the preview shows what the device will show: the same layers, names, pictures and shaded slopes. It leaves out the live truck position and the navigation route.

The map fills a window titled "Preview of the map for <profile>", 1100 x 760 at first (at most 90% of the screen) and 480 x 360 at least. In Game Mode, which shows one window at a time, it takes the place of the Maps page instead, with a **Close preview** button and without the full screen button.

Search: the field in the top left corner (Ctrl+F) finds cities, company depots, truck dealers and landmarks by name, up to 30, with the [search the device uses](../../docs/navigation.md#destination); without a truck to measure from, the order can differ. The arrow keys and Enter choose; Enter alone takes the first. The map then goes there at zoom 12.5 and marks the place with its name until the field is emptied. It reads the route data beside the package (`.cabroute`), off the UI thread when the preview opens, and keeps only the places and names of it (`PlaceIndex`). A map without that data says that it cannot be searched.

Map type: **Plain**, **Elevation** or **Terrain** in the top right corner draws the land in one color, in the colors for height, or in those with the slopes shaded too, as the setting of that name on the device does. Terrain is the default, and the choice is kept in the settings. A type that the map was built without (shaded relief, colors for height) is off, with the reason in its tooltip, and the preview shows the nearest simpler one.

Full screen: F11 or the button in the corner. Escape goes one step back at a time: from the field to the map, then out of the full screen, and in Game Mode out of the preview; it does not close the window.

Controls: drag to pan; mouse wheel zoom (a 40 px notch, 240 px per zoom level); double-click zoom; arrow keys pan 96 px; `+` and `-` zoom by 0.5; `0` or Home fits the game's part of the map, which is also the first view; a map that goes on to the whole world is seen by zooming out or dragging. Zoom in, zoom out, fit and full screen are one group of icon buttons in the bottom right corner; a zoom button is off at its end of the range. A failure reads "The map could not be opened: ...", or "This PC cannot draw the map: ..." over the map.

Parameters: tiles are 512 px; over-scroll 25%; fit uses 90% of the view (on the package's `home`, or all of it without one); zoom range is the package's minus 1 to plus 2, or from the zoom that fits all of it for a map that goes on to the whole world; at most 2,000 pictures of up to 256 KiB and 512 px a side. Pictures are drawn at the style's icon sizes times 0.6 for each of their pixels.

How it draws (`features/maps/preview`):

- **A thread of its own** (`renderer.rs`, named `map-preview`) holds the map and the graphics device while a preview is open. The window sends it the view it wants; it draws off screen, reads the pixels back and hands the window a picture. Reason: GPUI takes no texture of another renderer on Windows and Linux. Only the newest view and the newest picture count, so a slow drawing drops frames and does not fall behind.
- **While a picture is on its way** the window moves and scales the last one to the view (`Viewport::place`), so the map follows the pointer at once.
- **Graphics:** Vulkan, or OpenGL where Vulkan fails for any reason. A PC with neither gets the message; the rest of the app does not depend on it.
- **Nothing from the network** (`resources.rs`): the style and the glyphs are compiled in from the Android app's assets, and the tiles and pictures come from the package. A request for anything else is answered with "not found". MapLibre's cache database is not built in and its shader cache is off, so the preview writes no files.
- **GPUI's browser platform** is replaced by an empty crate ([patches](patches/gpui_platform_web/Cargo.toml)), because its pin of `unicode-properties` leaves no version for `mln-rs`.

Time from a new view to its picture, with a package of the base game at 1200 x 700 while dragging, at zoom 8 to 14: median 1.5 ms and 95% under 3.1 ms with Vulkan, 1.6 to 3.1 ms and under 4.6 ms with OpenGL; the first picture takes about 0.2 s (release build, GeForce RTX 5060 Ti; the ignored test `real_package_drag` in `renderer.rs`). A full screen takes longer: at 1920 x 1080 a median of 3 to 4 ms and 95% under 5 ms, at 3840 x 2160 a median of 12 to 14 ms and 95% under 31 ms. ASSUMPTION: integrated graphics are slower but fast enough; none was measured.

## 9. Build and run

See [Development](../../docs/development.md#run-the-desktop-app) for running from source and [Release artifacts](../../docs/development.md#release-artifacts) for the packaged app and its installer. There is no auto-start with the system. In an AppImage a restart from Settings starts the AppImage again, not the executable in its mount.
