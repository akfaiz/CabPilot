# companion-service

What the desktop app does, without its UI. `CompanionService` owns the LAN server, pairing, the paired-device list, the mDNS announcement, the telemetry source, the switch of the button box, the map build job, the plugin installer and the updater, on its own Tokio runtime. It must never depend on GPUI.

| Module | What |
|---|---|
| `api`, `status`, `problem` | `AdminApi`, the typed commands of the desktop UI; `AdminStatus`, the snapshot it reads; and what can go wrong, as data that the UI puts into words |
| `service` | Starting, the commands, and the supervisor that keeps the server on the PC's private addresses |
| `approval` | The administrator's yes or no for a device |
| `map_build`, `map_progress` | The [map build job](#map-build-job) and its progress |
| `map_identity` | Attaches the identity of the running game's map to the telemetry |
| `profiles` | The game profiles, their mods and their maps |
| `plugin_install` | The [plugin installer](#plugin-installer) |
| `update` | The [updater](#updater) |
| `paths` | Where the service keeps its data, and where Steam and the games are |

`AdminApi` calls are synchronous and quick, so they are safe on the UI thread. Pairing approval, plugin install, map build, updates and revocation exist only there, not on the LAN API. The runtime model is in [Architecture](../../docs/architecture.md#6-desktop-runtime-model).

```sh
cargo test -p companion-service
cargo run -p companion-service --example build_map -- --list-profiles     # the real build job, states printed
```

Use a scratch `--data-dir` with `build_map`.

## Plugin installer

The desktop app ships `cabpilot_telemetry.dll` beside its own executable (`scripts/build-desktop.ps1` puts it there; the name must not change). The app never downloads a plugin. The Overview page and Settings show the state and the install button, and Settings the remove button too; nothing is written until the administrator presses one.

The installer is per game (`PluginInstaller` for ETS2 and one for ATS), with the same plugin DLL for both.

**State** (read only; a look at the disk is reused for 3 seconds, and also says which installation folder was found: `AdminStatus::folders`):

| State | Meaning |
|---|---|
| Unknown | Not looked at yet |
| Bundle missing | The DLL beside the app is missing (reinstall CabPilot) |
| Game not found | No folder of that game found, and none chosen in Settings |
| Chosen folder invalid | The folder chosen in Settings does not hold the game; Steam is not searched instead |
| Not installed | The game's `plugins` folder has no CabPilot plugin |
| Outdated | A file with the plugin's name exists but its SHA-256 differs from the shipped one (another build or a damaged file). An unchanged plugin is [the same file in every release](../../docs/development.md#release-artifacts) |
| Current | Same SHA-256 as the shipped plugin |

**Finding the game** (no registry access): the folder chosen in Settings, or the Steam folders under `%ProgramFiles(x86)%` and `%ProgramFiles%` (on Linux `~/.local/share/Steam`, `~/.steam/steam`, `~/.steam/root` and the folder of Steam's Flatpak) and every library listed in `libraryfolders.vdf`, such as one on an SD card. A folder counts only if it contains the game's program (`bin/win_x64/eurotrucks2.exe` or `amtrucks.exe`) and `base.scs`. Target: `<game>/bin/win_x64/plugins/cabpilot_telemetry.dll`.

On Linux only the Windows build of a game counts, as it runs under Proton. Its user folder is then in the prefix Proton keeps for it: `<library>/steamapps/compatdata/<app id>/pfx/drive_c/users/steamuser/Documents/<game>`.

**Install or update** (the same action repairs an outdated or damaged file):

1. Refuse if the game connection is not `disconnected` and the running game is this one or not known (see [Link states: stale, paused, disconnected](../../docs/telemetry.md#link-states-stale-paused-disconnected)). Windows also refuses if the game holds the file open (sharing violation).
2. Copy the bundled file to `cabpilot_telemetry.dll.new` and compare SHA-256; on mismatch delete the copy and stop.
3. Rename an existing plugin to `cabpilot_telemetry.dll.bak`, rename the `.new` file into place, and compare SHA-256 again.
4. Only after that check passes delete the `.bak`. A failed step puts the old plugin back and removes the staged file. A successful install leaves nothing but the plugin in the folder.

**Remove**: refused like an install, then deletes `cabpilot_telemetry.dll` and any `.new` or `.bak` of it. The `plugins` folder stays, and a plugin that is not there is not an error. It does not need the bundled file.

Plugin files are capped at 16 MiB when hashed and must be regular files (symlinks are not followed). Errors name the folder and what to do (close the game, or copy the file by hand when the folder needs administrator rights).

**What it never touches**: any other file in the `plugins` folder (other vendors' telemetry plugins coexist, since the game calls all plugins), the game archives, saves, the mod load order, the registry. The first time the game loads the plugin it shows a notice that can only be answered with OK, as seen in the running game.

Tests: the states, an install that is re-checked and leaves no backup, refusal while the game runs or the bundle is missing, rollback after a failed swap, a file held open with no sharing, a removal that leaves other plugins alone, discovery through Steam libraries without a game log, and the Overview card in a headless window. The install and remove buttons themselves have not been tried on a real game folder.

## Updater

Looks for a newer version of the desktop app and downloads it when asked. The rules it keeps are in [Security](../../docs/security.md#updates), what it expects of a release in [Development](../../docs/development.md#updates-of-the-apps).

It does nothing unless the app passes an `UpdateTarget` in the `ServiceConfig`: `WindowsInstaller`, or `AppImage` with the path of the file. `UpdateState` says where it is: `Unsupported`, `Unknown`, `Checking`, `Current`, `Available`, `Downloading`, `Restarting`, `Failed`.

- **Looking.** 5 seconds after the start, then every 24 hours; an hour after a failure. `update-check.json` in the data folder has the switch. A failure of a look nobody asked for is not shown.
- **Downloading.** On Windows to `updates/` in the data folder, on Linux beside the AppImage, as a hidden `.part` file that gets its name only after size and SHA-256 match.
- **Installing.** `ready_update` then names the program to start once the app has closed: the installer with `/S /UPDATE`, or the AppImage itself. It waits while a map build runs. If the program does not start, the app starts again as it was.

## Map build job

One job builds for either game. Profiles are read from each game that has a user folder, and a profile is named by game and id, since ids (the name in hex) repeat across games.

The desktop service starts its own executable with `--map-build`. `profiles --user-dir <dir> --root <profiles folder> [--game-dir <dir>] [--only <ID>]` reads each profile and the mods it names and answers, per profile, with what a build of it needs (module, mods, `sourceMapId`, profile file) or why it cannot be built. `identity <game.log.txt>` says which map the running game loaded; the map identity stage asks for it once per load. Before a build the service asks again for that one profile, then runs `build` to mount archives, read map data and build the package. The child has no console window and runs at a lower priority (on Linux it lowers its own) so a build during a drive does not make the game stutter.

**States** (`MapBuildState`): `Idle`, `Running(phase)`, `Succeeded(game, tiles, size, mods, warnings, replaced, profile)`, `Failed(problem)`, `Canceled`. Phases `Starting`, `Reading`, `Tiling`, `Publishing` come from the tool's messages and only move forward. One job at a time; starting while one runs is refused. A failure is a value that the desktop puts into words with what to do about it.

**Progress** is an estimate from announced steps, not a measurement of work (`map_progress.rs`). It never goes back. Each step is a `BuilderEvent` on a line of its own and is worth about its share of the time. The bar shows what is done of the total, up to 98 percent; publishing is 99.

| Message | Worth |
|---|---|
| `mounted`, `libraryLoaded` | 1 each |
| `sectorsRead` | 6 |
| `roadsCollected` | 7 |
| `graphBuilt`, `landDrawn`, `groundRead` (side by side, in any order) | 9, 14 and 7 |
| `linesCollected` | 1 |
| `tilingStarted` (first and last zoom) | 5 |
| `waterDrawn` | 7 |
| `shadingDrawn` | 13 |
| all `zoomBuilt` together | 13, and 8 more each with the colors for height and with the shading; split over the zoom levels by the time they take |
| `packageWritten` | the bar goes to 98 |

A part that is left out of the map is worth nothing: `waterDrawn` without water, `shadingDrawn` without shading, `groundRead` without all three parts that need the ground.

The worths come from timing six builds on one PC. On average the bar was 5 to 8 points off the real share of the time in ETS2, and 13 to 15 in ATS with a background map of 30,000 px, where the graph and the land take half of the time and the bar runs behind. ASSUMPTION: other PCs share the time out alike.

**Publishing rules** (`publish` in `map_build.rs`):

1. The tool writes into a staging folder (`maps-build` beside `maps` in the service data folder), which the job empties before and removes after.
2. The staging folder must have exactly one package visible to the server's catalog reader. Its source identity, profile id, game (`ets2` or `ats`) and module must match the build plan; its `mapId` must have a `blake3:` prefix and at least 12 lowercase hexadecimal characters. Otherwise nothing is published.
3. File name: `<game>-<module>-<first 12 hex of the map id>.pmtiles`. Moves happen in this order: route graph, package, manifest. The server lists a map only when its manifest exists, so a half-published map is never offered.
4. Replacement: packages with the same game's prefix that share game, module, `sourceMapId` and profile but have a different `mapId` are removed (manifest first, then package and graph). Another profile's package of the same mods, packages of other mod sets, and any file the player put in the folder are never touched.
5. Cancel stops the child process and publishes nothing; a known-good package is never replaced by a canceled, failed or checked-and-rejected build.
6. Deleting a map from the desktop removes its manifest first, then the package and graph; refused while a build runs.
7. The package and manifest are each written as `.partial` and renamed when complete, so a cut-off build leaves nothing at the final name.

A published map is up to date when its `sourceMapId` is the one the profile's mods make now, its manifest has the current `LAYER_SCHEMA_REVISION`, and its route graph is there in the version `map-route` reads. The last two are looked at when the maps folder is listed (`complete`).
