# Desktop app

The Windows app runs the companion service (LAN server, telemetry reader, map builder, plugin installer) and gives the player a small window to set it up. Related: [architecture.md](architecture.md), [security.md](security.md), [map-pipeline.md](map-pipeline.md), [telemetry.md](telemetry.md), [development.md](development.md), [testing.md](testing.md).

Layout: binary `cabpilot` and library `cabpilot-desktop` in `apps/desktop`. The UI holds no server logic; it talks to the service through the `AdminApi` trait in `crates/companion-service`.

## 1. Stack

The app uses GPUI Kit for the UI and `tray-icon` for the notification area. Dependency versions are in [the desktop manifest](../apps/desktop/Cargo.toml) and [workspace lockfile](../Cargo.lock). Release builds use the Windows subsystem and open no console window. See [Development](development.md#run-the-desktop-app) for the test driver.

The service runs on its own Tokio runtime with 2 worker threads, separate from the UI thread.

Windows is the only supported platform. The non-Windows single-instance stub always reports "primary" and is not validated.

## 2. Start-up flow

1. If the first argument is `--map-build`, the process runs the [map build job](#7-map-build-from-the-desktop) and exits before the UI and service start.
2. Acquire the single-instance guard (Windows named mutex and event, name `akfaiz.CabPilot`). If another instance exists, ask it to show its window and exit (observed about 100 ms). If the guard itself fails, continue with a warning.
3. Resolve the data folder: `%LOCALAPPDATA%\akfaiz\CabPilot` (a driver build may override it).
4. Load `desktop-settings.txt` (section 6).
5. Start the service. If it fails (damaged identity or device file, no private network, port in use), the app still opens with a placeholder service and the Overview and Devices pages say why and what to do. The service reports the reason as a value (`ServerProblem`); the words are the desktop catalogue's.
6. Start GPUI with an explicit quit mode, then language, theme, tray and the main window.
7. The window is 780 x 560, centred, minimum 640 x 480, titled from the catalogue (`app_name`).
8. A 100 ms shell loop handles second-launch activations, tray commands (Open, Quit), confirmed quit requests, and pending pairing approvals (which open the window).

**Quit** in the sidebar and the Windows close button open the same confirmation. Its checkbox remembers the choice for the close button, which then keeps CabPilot in the tray or quits without asking; the Settings page changes it back. The sidebar always asks. **Keep in tray** closes the window and frees its GPU surface while the service keeps running. **Quit CabPilot** removes the tray icon, releases the instance guard, calls `shutdown()` on the service (closing streams and withdrawing the mDNS announcement), and quits GPUI. **Cancel** or Escape keeps the window open. If the tray icon could not be created, only Cancel and Quit CabPilot are offered.

Data folder contents: `identity/`, `devices.json`, `maps/`, `maps-build/` (staging), `desktop-settings.txt`.

## 3. Tray

| Element | Behaviour |
|---|---|
| Icon | the same `apps/desktop/assets/cabpilot.ico` embedded in the Windows executable; Windows selects the tray size |
| Tooltip | the app name |
| Left click, double click | open the window (the menu does not show on left click) |
| Menu | "Open CabPilot"; a live, read-only game-status line; separator; "Quit" |

The game-status line follows Overview even while the window is closed to the tray.

## 4. Window, pages and sidebar

Sidebar (208 px): app name, pages in this order, and Quit at the bottom.

| Page | Contents |
|---|---|
| Overview | setup checklist, game connection, devices connected, server status, map identity |
| Maps | build, progress, profile picker, maps list, preview |
| Devices | server note, paired devices, Add device, Remove |
| Settings | theme, language, ETS2 folders, About |

There is no Logs page and no Games page. The shell has the service status re-read every 250 ms and the views redraw only when it changed; the Devices page also redraws every 20 s so "paired 3 min ago" stays right.

### Overview

Game connection, connected device count, server status and map identity appear above the “Get ready to drive” checklist:

1. Plugin. The state is one of unknown, game not found, bundled plugin missing, not installed, outdated, current. The button reads Install (not installed) or Update (outdated) and is shown only for those two states. When finished the step is one line.
2. Map. Finished when a current package is available for the profile in the game log (or the only known profile; with several profiles and none in the game log, any of them). The step says which profile is ready and reminds the player to download its map on the tablet. Otherwise the button opens the Maps page.
3. Device. Finished when at least one device is paired; the button opens the Add device dialog.

If the companion service fails to start, Overview, Maps and Devices show the reason and recovery guidance in place of data the app couldn’t load.

### Devices

Lists each device with "paired N ago" and "connected now" or "last seen N ago", and a Remove button. A device is connected while one of its live streams is open, and last seen is updated when the stream closes. Remove asks for confirmation (danger-styled) and says the device stops getting data and must pair again to return. A one-line note under the title appears only when the server is starting or stopped; a failed server shows an alert with its recovery.

Add device dialog (600 px wide, cannot be dismissed by clicking outside):

- Scan step: QR on the left, instructions on the right, a countdown to expiry, and a network choice when the PC has several private addresses. A hint says: when Windows Firewall asks, allow CabPilot on private networks.
- Approve step: "Allow <device name> to pair?" with Deny and Allow, the requesting address, and "If you do nothing, it's denied in N s." The same dialog moves from scan to approve.
- Result steps: paired, expired, not completed, unavailable (with the reason).
- Closing the dialog withdraws the code and denies a waiting device; Escape does the same. A pairing request opens the window even if it was closed to the tray.

QR drawing: dark modules are painted as quads inside one canvas element, at least 1 px per module (whole pixels, centred), a 4-module quiet zone, error correction level M, always black on white in every theme (scanners need it). The view is 264 px square. If the link cannot be encoded the dialog says it is too long and asks to restart. How pairing is secured: [security.md](security.md).

### Maps

From top to bottom: the build's status (only once a build has been started), one block per game profile, then "Other maps".

- Build status: the step while running (starting, reading, tiling, publishing) with a progress bar and Cancel; the progress bar's accessible name is the step and the percentage. Afterwards the result (tiles, size, mods, replaced packages, warnings and the profile), what failed and how to recover, or canceled.
- Profile list: read by the map tool in a child process, so it never holds up the window. Until the first answer the page says it is looking for profiles; if a reading fails and there is nothing to show, it says why and what to do. While the window is open the profiles are read again every 10 s, so a change to a profile or a mod shows within about that. Each reading starts a process (about 0.55 s on the measurement machine with three profiles).
- Profile block: one per game profile found on the PC (the verified live profile first when available). It has the name, a detail line ("In the game now" when applicable, mod count, module ("with ProMods" when a ProMods map package is among the mods, judged by its file name), and whether the PC's map is up to date, out of date or missing), its Build button and its own maps.
- Build button: Build map, Build again when this profile has a map, or Try again after its build failed. It is primary only for a profile without a current map that is being played or is the only one. All Build buttons are disabled while a build runs. A blocked profile shows why and what to do, and its button is disabled.
- Map lines: "<GAME> module, X.X MB, built N ago" with Preview and Delete. Delete asks "Delete it" or "Keep". Both are disabled while a build runs.
- Other maps: maps whose profile is not found on the PC; each line also names the profile.
- The preview closes automatically when its map is deleted or replaced or when a build starts, because an open file cannot be deleted on Windows.

### Settings

Under Appearance, choose a theme (System, Light, or Dark; default System) and a language (English or Bahasa Indonesia; default English). The language dropdown updates the desktop interface and tray without restarting, and the choice is saved for the next launch. The installation folder defaults to Steam library discovery; the user folder containing profiles and mods defaults to Windows Documents. Choose either folder directly for a custom location. Folder changes apply at the next start; while one is waiting, a Restart CabPilot button stops the service and starts the app again. Closing the window chooses what the close button does (Ask me, Keep in tray, or Quit CabPilot; default Ask me). The About card shows the version from `CARGO_PKG_VERSION`.

## 5. Plugin card

The Overview step uses the installer in `companion-service` (rules and safety: [security.md](security.md), section 8). It uses the configured game installation or finds it through Steam libraries, refuses while the game runs, copies atomically with SHA-256 checks and rolls back on failure. A failure message names the folder when Windows denies access. The state and the maps folder are read again every 3 s on a background thread, and at once after an install, a build or a deletion, so reading the status never touches the disk. The plugin comes from the DLL beside the running executable. Euro Truck Simulator 2 only.

## 6. Settings file, wording and theme

`desktop-settings.txt` in the data folder has `theme=system|light|dark`, `language=en|id`, and optional `game_dir=<absolute path>` and `game_user_dir=<absolute path>` values. An older `game_log` setting is migrated to its parent folder. A missing file gives defaults, unknown lines are ignored, and a save writes a temporary file and renames it, so a crash cannot leave a half-written file.

`rust-i18n` embeds `apps/desktop/locales/en.json` and `id.json` in the executable. Views read the language from the GPUI app context and pass it to the translation lookup. English is the fallback. The locale files use `%{name}` placeholders for values like profile names; tests check that both files have the same keys and placeholders. `companion-service` reports typed problems and refused commands, which the desktop translates. Technical details from the system or parser are shown as provided.

Theme: `apps/desktop/src/ui/theme.rs` holds a light and a dark palette applied over the GPUI Kit theme, plus shared sizes (page padding 24, card padding 16, card radius 12, spacing 12, content width 680, sidebar 208). Brand colours: Cab Navy and Ice White for surfaces, Navigation Teal for live state and the main action, a darker teal where the accent carries words on a light page. The title bar follows the theme (Windows DWM). The QR is the one deliberate exception.

## 7. Map build from the desktop

The build runs as a child process of the same executable (`cabpilot --map-build build ...`), so the GUI stays responsive and a crash or cancel cannot corrupt it. The pipeline itself is in [map-pipeline.md](map-pipeline.md); this is what the app adds.

| Aspect | Behaviour |
|---|---|
| Launch | arguments: game installation and user folders, staging output path, map directory and module, profile id, profile file |
| Window | none (`CREATE_NO_WINDOW`) |
| Priority | below normal, so the game and the rest of the PC stay smooth |
| Output | standard output is read line by line; lines that start with `@cabpilot ` carry a JSON message (profile read, build step), the rest is for people; standard error is capped at 16 KiB |
| Cancel | the flag is polled every 100 ms; the child is killed, state becomes Canceled, nothing is published |
| Staging | `maps-build/` is cleared before and removed after each build; it must not be inside `maps/` |
| Progress and publication | see the [desktop build job in the pipeline](map-pipeline.md#desktop-build-job) for progress, checks, and publish and replacement order |
| Warnings | at most 20, each cut to 200 characters |
| Delete | manifest first, then package, then sidecar; refused while a build runs |
| Listing | read again every 3 s in the background, and after a build or a deletion |

Defaults: whole map, zoom 6 to 14. The build reads the target profile's own `profile.sii`; it can differ from the last profile played. See [where build inputs come from](map-pipeline.md#what-comes-from-where).

## 8. Map preview

A check that a package is good, not a driving view. It opens the PMTiles file with the map crate's reader, decodes tiles off the UI thread and paints them with GPUI paths, in the tablet's light or dark style (following the window theme). It sits in a panel (32 rem tall) under the map card titled "Preview of the map for <profile>".

Controls: drag to pan; mouse wheel zoom (a 40 px notch, 240 px per zoom level); double-click zoom; arrow keys pan 96 px; `+` and `-` zoom by 0.5; `0` or Home fits the map. Hint text: "Drag to move. Scroll or press + and - to zoom." A failure reads "The map could not be opened: ...".

Parameters: tiles are 512 px; cache of 160 tiles with least-recently-used eviction; over-scroll 25%; fit uses 90% of the panel; zoom range is the package's minus 1 to plus 2; while a tile loads the nearest parent tile (up to 3 levels up) is drawn; at most 400 labels.

Lines shorter than half a pixel on screen are not drawn. A frame is built on the UI thread whenever the view changes, and a built path cannot be moved, so dragging rebuilds it: in the base game, with a package of the current revision, a frame of the busiest tile of a zoom takes 8 ms at zoom 8, 16 to 17 ms at 9 and 10, 13 ms at 11, 9 ms at 12 and under 3 ms above (release build, 1200 x 700 view; measured by the ignored tests `real_package_*` in `frame.rs`). Draws, in order: the sea (the style's background color), elevation bands (faded out from zoom 6 to 11), the flat land (faded in from zoom 10 to 11, from the same `contours` layer), coast, prefab areas (light, dark, green, other), building footprints, routes (ferry and train lines), roads (casings, roads; secret roads dashed; a package of an earlier revision also holds faint hidden roads, drawn first), names (countries, then cities, with a halo, collisions resolved in favour of the more important name).

The preview omits points of interest, company logos, 3D buildings, live truck position, navigation routes and the APK's glyph fonts. It does draw ferry and train lines stored in the package.

## 9. Build and run

See [Development](development.md#run-the-desktop-app) for running from source and [Release artifacts](development.md#release-artifacts) for packaging the executable and plugin together. There is no installer or auto-start with Windows.
