# Development guide

How to build, run, check and package CabPilot, and what the developer tools do. Commands and flags were read from the code (`Cargo.toml`, `scripts/*.ps1`, the Gradle files and each tool's argument parser). Tests and what they cover are in [testing.md](testing.md); parts and boundaries are in [architecture.md](architecture.md).

## Prerequisites

| Need | Version or note | Source |
|---|---|---|
| Rust (stable) with `x86_64-pc-windows-msvc` | The workspace uses edition 2024 and `let` chains (stabilized in Rust 1.88). The project's minimum supported Rust version has not been tested. | [Cargo.toml](../Cargo.toml) |
| Visual Studio Build Tools (MSVC, Windows SDK) | Needed for native Windows builds and the desktop app's icon resource. | [Desktop build script](../apps/desktop/build.rs) |
| `cargo-deny` | Install with `cargo install cargo-deny`. | [deny.toml](../deny.toml) |
| JDK 17 or newer | `scripts/build-android.ps1` falls back to Android Studio's bundled JDK (`...\Android Studio\jbr`) when `JAVA_HOME` is unset. | [Android build script](../scripts/build-android.ps1) |
| Android SDK | Install the platform specified by `compileSdk` (including its minor version). Set the SDK path in `apps/android/local.properties` if needed; the file is Git-ignored. | [Android app build file](../apps/android/app/build.gradle.kts) |
| Gradle | Use the checked-in wrapper. Dependency versions are in the version catalog. | [Gradle wrapper](../apps/android/gradle/wrapper/gradle-wrapper.properties), [version catalog](../apps/android/gradle/libs.versions.toml) |
| ETS2 with the CabPilot plugin | Only for live checks. Everything else works with recordings and synthetic data. | |

Windows is the validated platform for the desktop app, the plugin and the shared-memory link (`telemetry-ipc` uses a Windows named mapping; the plugin is a Windows DLL). Building the desktop app on Linux or macOS is unverified. The Android app builds with Gradle on any host that has the SDK (only Windows was used).

See [Architecture](architecture.md#5-crates-apps-and-tools) for where each component lives. Run the checks below locally; the repository has no CI configuration.

## Build

Rust, from the repository root:

```text
cargo build --workspace
cargo build --workspace --release
cargo build -p telemetry-plugin --release     # target/release/cabpilot_telemetry.dll
cargo build -p map-build -p map-check -p scs-inspect -p telemetry-replay
```

Desktop distribution folder (see Release artifacts):

```text
scripts\build-desktop.ps1                # release build and copy to dist\cabpilot-desktop\
scripts\build-desktop.ps1 -DebugBuild    # debug profile; a console window stays open
```

Android, from `apps/android` (use `.\gradlew.bat` instead of `./gradlew` in Windows PowerShell):

```text
./gradlew :core:test                                     # JVM unit tests of the client library
./gradlew :app:testDebugUnitTest                         # unit tests of the app module
./gradlew :app:assembleDebug                             # debug APK
./gradlew :app:lintDebug                                 # lint; warnings are errors
./gradlew :app:checkLicense --no-configuration-cache     # licenses of the release dependencies
./gradlew :app:generateLicenseReport --no-configuration-cache
```

APK through the script (copies into `dist\`):

```text
scripts\build-android.ps1 -Target arm64-v8a                       # debug (the default variant)
scripts\build-android.ps1 -Target universal -Variant release
```

`-Target` is `universal` (default), `arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86` or `all` (one APK per ABI, not universal). A single ABI is built with `-Pcabpilot.abi=<abi>`, which limits the native libraries (MapLibre is most of the APK). A release APK is signed only when `CABPILOT_KEYSTORE`, `CABPILOT_KEYSTORE_PASSWORD`, `CABPILOT_KEY_ALIAS` and `CABPILOT_KEY_PASSWORD` are set; otherwise it is built unsigned (`-unsigned` in the name) and Android will not install it. Keystores and passwords never go in the repository (`*.jks`, `*.keystore` are ignored).

## Run the desktop app

```text
cargo run -p cabpilot-desktop            # binary name: cabpilot
```

- The app keeps its data in `%LOCALAPPDATA%\CabPilot` (elsewhere `$XDG_DATA_HOME/cabpilot` or `~/.local/share/cabpilot`): `maps/` (published packages with their manifests and `.cabroute` graphs), `maps-build/` (staging, emptied around every build), and the server identity and paired-device state.
- A second launch activates the running instance (single-instance guard). Quit from the tray icon.
- Started with `--map-build` as its first argument the program runs the map builder and exits before any window, guard or service starts. The service starts its own executable this way for every map build, so the build is a separate low-priority process that can be killed on cancel. The `map-build-core` library is linked into the desktop binary; there is no second executable to install.
- Development only, behind the `driver` Cargo feature (`cargo run -p cabpilot-desktop --features driver`): `CABPILOT_DATA_DIR` moves the data folder and `CABPILOT_LOOPBACK_ONLY` keeps the service off the network, so a UI test script can click, type and take screenshots. Ordinary builds ignore both variables.
- The game log read for map identity defaults to `Documents\Euro Truck Simulator 2\game.log.txt` under the user profile.

To work on the tablet app against a PC without the game, run the example server (see Working without the game).

## Developer tools

All tools are read-only on game files. Build once, then run from `target/debug` or `target/release`, or use `cargo run -p <tool> -- <args>`.

### `map-build`

The standalone CLI at `tools/map-build` and the desktop's `--map-build` flag both call the library in `crates/map-build`.

```text
map-build build <game folder> --out <package.pmtiles> --user-dir <ETS2 user folder> --profile <ID> --profile-file <profile.sii>
          [--dir map/europe] [--module europe] [--bounds minx,minz,maxx,maxz]
          [--min-zoom N] [--max-zoom N] [--coast auto|background|roads]
map-build profiles --user-dir <ETS2 user folder> --root <profiles folder> [--root ...] [--game-dir <game folder>] [--only <ID>]
map-build identity <game.log.txt>
map-build profile <profile.sii>
```

- `build` needs `--user-dir`, `--profile` and `--profile-file` together; there is no `--mod` option (a profile's mods come from its own `profile.sii`). `<ID>` is the profile's folder name (the hex of its UTF-8 name). Defaults: `--dir map/europe`, `--module europe`, zoom 6 to 14 (maximum allowed 24), whole map when `--bounds` is absent (game meters, x east, z south), `--coast auto`.
- Output: `<out>` (PMTiles v3), its manifest `<out>.manifest.json`, and the route graph `<out>.cabroute`. Details in [map-pipeline.md](map-pipeline.md) and [navigation.md](navigation.md). The build fails if the profile's mods or game files change while it runs.
- `profiles` is what the service runs to list profiles: it looks only in the `--root` folders and prints one `@cabpilot` message per profile, with profile names and paths in it.
- `identity` prints the module, archive counts and the `sourceMapId` the game log implies; `profile` lists a profile file's map module and active mods.
- Exit code 2 and a message on stderr on any error.

The service runs the same code as `cabpilot --map-build build ...` and publishes the result into `maps/` (see [desktop-app.md](desktop-app.md)). `cargo run -p companion-service --example build_map -- [--data-dir DIR] [--user-dir DIR] [--game-dir DIR] [--tool PATH] [--profile NAME] [--list-profiles]` runs that job with its states printed; use a scratch `--data-dir`.

### `map-check`

Read-only checks of the parsers, the graph and recorded drives against real files. Options anywhere on the line: `--dir X` (default `map/europe`) and `--mod FILE` (repeatable, mounted after the game's archives; this mount proves no map identity).

| Subcommand | Arguments | What it checks |
|---|---|---|
| `sectors` | `<archive>` | Parses every `.base` sector; each walk must end exactly at the end of its file. Exit 1 if any fails. |
| `drive` | `<game folder> <recording.cabrec>` | Distance of recorded positions to road curves, then to prefab shapes; prints median, 90 %, 99 % and shares within 3, 5, 10 and 20 m. This is the marker-alignment check (see [testing.md](testing.md)). |
| `prefabs` | `<game folder>` | Prefab descriptors and where prefabs are placed against the nodes they hang on. |
| `looks` | `<game folder>` | Road look definitions; every road item's look is found. |
| `cities` | `<game folder>` | City items and their names. |
| `companies` | `<game folder>` | The nodes a company item lists. |
| `countries` | `<game folder>` | Groups map nodes by the country id in their flags against the country labels. |
| `curves` | `<game folder>` | Prefab navigation curves against the nodes and each other. |
| `spawns`, `items`, `near` | `<game folder>`; `items <Kind>...`; `near <x> <z> [radius, default 50]` | Layout and placement diagnostics. |
| `route` | `<graph.cabroute> <recording.cabrec>` | Snaps a recording to the graph; compares graph road speed with the game's reported limit; for a recording that has a job and the game's own navigation values, compares them with the CabPilot route. |
| `route-sim` | `<graph.cabroute> [--count N] [--seed S] [--save FILE] [--compare FILE]` | Repeatable route quality measurement; exit 1 when a previously found route is lost. See [navigation.md](navigation.md). |
| `clip-graph` | `<graph.cabroute> <out.cabroute> <minx,minz,maxx,maxz>` | Writes the part of a route graph inside a box of game meters as a graph of its own for the same map (vertices, edges with both ends inside, places and stops inside, their names, yards with a gate inside). For a small graph to keep as a fixture. |
| `route-cities`, `route-components`, `route-random` | `<graph> <from> <to>`; `<graph>`; `<graph> <count>` | Route between two cities by game id; strongly connected components; routes between random vertices. |

The usage message printed on a bad command lists only part of these; the dispatcher in `tools/map-check/src/main.rs` is complete.

### `scs-inspect`

```text
scs-inspect info    <archive>
scs-inspect ls      <archive> [path]
scs-inspect cat     <archive> <path>        raw bytes to stdout
scs-inspect texture <archive> <path>        "<w> <h>" on stderr, RGBA bytes on stdout
scs-inspect hash    <archive> <path>        the path's hash and whether the archive has that entry
scs-inspect verify  <archive> [--no-read]   every listed file is found and, unless --no-read, inflates
```

`texture-large` and `texinfo` also exist and are not in the usage text. It never writes a file.

### `telemetry-replay`

```text
telemetry-replay record <file.cabrec> [--seconds N] [--name MAPPING]
telemetry-replay synth  <file.cabrec> [--seconds N]
telemetry-replay info   <file.cabrec>
telemetry-replay replay <file.cabrec> [--speed X] [--loop] [--name MAPPING]
```

- `record` samples the latest frame in the plugin's shared memory (`Local\CabPilot.Telemetry.v1` unless `--name` is given). It counts gaps in the sequence; without `--seconds` it stops on Enter. Windows only; the game must be running with the plugin.
- `synth` writes a deterministic synthetic drive (`--seconds` 10 to 3600, default 60). Works without the game and on any OS.
- `info` prints frames, duration, rate, gaps, driving and paused counts, top speed and channel coverage; it warns about a file cut off mid-record.
- `replay` publishes a recording into the mapping as if the game were running (`--speed` default 1.0, `--loop`). It refuses to start when a publisher already exists for that name (use `--name` for a separate mapping). Windows only.
- The file format is in [protocol/recording-format.md](protocol/recording-format.md). Recordings contain driving positions, so `*.cabrec` is git-ignored.

## Working without the game

- **Synthetic drive through the real pipeline.** `cargo run -p companion-server --example serve -- --loopback --synthetic-drive --synthetic-map --print-link --auto-approve-for-testing` runs the LAN server with a repeating made-up drive and a tiny matching map package, and prints a pairing link. Add `--data-dir DIR` and `--port N` as needed; on an emulator replace the host in the link with `10.0.2.2`. `--auto-approve-for-testing` skips the approval prompt: never use it on a network you do not control. `--synthetic-map` requires `--synthetic-drive`. Add `--synthetic-route` (needs `--synthetic-map`) to give the map route data in memory: the drive's road carried 100 m back and 600 m on, three gas stations, a rest place, a repair service, a garage, a city (Lyon, in France) and a company (Tradeaux), with the navigator running, so the Navigate panel's nearest stops and search, and routes, can be tried.
- **A real map region, driven.** A part of the game's real map (Calais, Lille, Brussels, Antwerp, Rotterdam: three countries, 169 stops, a 17 km route), with its route graph clipped to the same box, for tests and manual runs that need a long real road. It is game data, so it is built on your machine into the ignored `local/fixtures/real-region` and never committed; [Building the real map region](#building-the-real-map-region) says how. `--real-map DIR --drive-from X,Z --drive-to X,Z` serves the package and graph in `DIR` and drives the truck along CabPilot's own route between the two points (game meters), again and again, through the navigator as the game's telemetry would go:

  ```sh
  cargo run -p companion-server --example serve -- --loopback --auto-approve-for-testing --print-link \
    --real-map local/fixtures/real-region --drive-from -31140,-5505 --drive-to -20545,-9305
  ```

  `--drive-kmh N` (default 80) sets the speed; `--low-fuel` and `--break-soon` set the game's warnings so the buttons that offer a stop appear. It needs `--loopback` and is not combined with the synthetic options. Points are found on the nearest roads within 1.5 km, so a city center from `map-check cities <game folder>` works. The drive reports the package's own `sourceMapId`, so the tablet's Maps screen lists the package as matching the game. The `e2e-android` skill (`.claude/skills/e2e-android/SKILL.md`) drives the whole app against this server on an emulator.
- **Replay a recording.** `telemetry-replay replay <file.cabrec>` feeds the desktop app (Windows). A replay carries no map identity from the game log (the log has no session marker for it), so the live marker stays hidden behind the identity gate (ASSUMPTION: derived from how the identity is established; see [telemetry.md](telemetry.md) and [map-pipeline.md](map-pipeline.md)). The example server with `--synthetic-map` is the path that shows a marker.
- **Offline map build.** `map-build build` needs the installation, the ETS2 user folder, and the target profile's `profile.sii`. The profile supplies the module and mod order. The installation supplies the pack-set version and installed DLCs. A complete session-matched game log is required for [live map identity](map-pipeline.md#session-bound-identity-and-the-freshness-gate-live-match).
- **Fake host for the plugin.** The plugin's tests drive its SDK entry points with a fake host; no game is needed.
- **Cross-language check.** `./gradlew :core:test` includes a test that starts the Rust example server (`cargo build -p companion-server --example serve` first; the test is skipped, with a message, when `target/debug/examples/serve.exe` is missing).
- `cargo run -p companion-server --example announce` and `cargo run -p telemetry-ipc --example watch` are small helpers for mDNS announcement and for watching the shared memory (not documented further here; read the files for their arguments).

### Building the real map region

`local/fixtures/real-region` is not in the repository: it is derived from SCS Software's game data, and game data is never committed (see [CONTRIBUTING.md](../CONTRIBUTING.md)). `local/` is ignored by git, so build the region once per machine. Skip this if the folder already holds `region.pmtiles`, `region.pmtiles.manifest.json` and `region.pmtiles.cabroute`. `cargo test -p map-route --test real_region` skips itself when they are missing and checks them when they are there.

It needs the game installed, the ETS2 user folder and the two release tools. The build reads the game's archives only; the game's own profiles, saves and mod order are not read or changed, because it uses a scratch profile of its own with no mods.

1. **The scratch profile.** A file of this content, anywhere in `local/`, for example `local/fixtures/scratch-profile/profile.sii`. The profile ID is the hex of the name (`73637261746368` is `scratch`); the manifest then names the profile `scratch` and nothing of yours.

   ```
   SiiNunit
   {
   user_profile : _nameless.scratch
   {
    profile_name: "scratch"
    map_path: "/map/europe.mbd"
    active_mods: 0
   }
   }
   ```

2. **Tools.** `cargo build --release -p map-build -p map-check`.
3. **Build the package and the full graph** into a work folder (`local/fixtures/build`). `--bounds` cuts only the tiles; the route graph always covers the whole map, about 46 MB. The build takes several minutes. The box below is game meters (x east, z south), from Calais through Lille, Brussels and Antwerp to Rotterdam:

   ```sh
   target/release/map-build build "<game folder>" --out local/fixtures/build/region.pmtiles \
     --user-dir "<ETS2 user folder>" --profile 73637261746368 \
     --profile-file local/fixtures/scratch-profile/profile.sii --bounds -33000,-13000,-17000,0
   ```

   (Space-separated options: `--bounds=...` is rejected.) It writes `region.pmtiles`, `region.pmtiles.manifest.json` and `region.pmtiles.cabroute` beside `--out`.
4. **Clip the graph** to the same box, and put the three files together:

   ```sh
   mkdir -p local/fixtures/real-region
   target/release/map-check clip-graph local/fixtures/build/region.pmtiles.cabroute \
     local/fixtures/real-region/region.pmtiles.cabroute -33000,-13000,-17000,0
   cp local/fixtures/build/region.pmtiles local/fixtures/build/region.pmtiles.manifest.json local/fixtures/real-region/
   ```

   The clipped graph is under 1 MB and routes the same as the full one inside the box. It keeps the manifest's `sourceMapId`, which the package and graph must share.
5. **Check it.** `cargo test -p map-route --test real_region` (the manifest and graph belong together, cities and countries are named in English, a Calais to Rotterdam route of 10 to 25 km exists, and there are fuel, rest and repair stops and garages), then run the server as above.

Useful points: Calais `-31140,-5505`, Lille `-26839,-2930`, Brussels `-23504,-3583`, Antwerp `-22265,-6197`, Rotterdam `-20545,-9305`. To use another region, change the box in steps 3 and 4 and the points; the tests expect this one. Rebuild after a change of `LAYER_SCHEMA_REVISION` or of the route graph format, or when the tablet no longer accepts the package.

## Conventions

- **License.** `GPL-3.0-or-later`; see [LICENSE](../LICENSE).
- **Dependencies.** Follow [deny.toml](../deny.toml) for Rust's license and source policy. Add every shipped dependency to [licenses/README.md](licenses/README.md).
- **Android licenses.** `:app:checkLicense` fails on a license that is not in `apps/android/app/allowed-licenses.json`.
- **Lints.** Workspace-wide: `unsafe_op_in_unsafe_fn` is denied, `missing_debug_implementations` warns, clippy `all` warns. Android: lint warnings are errors; Kotlin warnings are errors in `:core`.
- **Language.** User-visible words live in `apps/desktop/locales/` (embedded with `rust-i18n`) and Android's `strings.xml` catalogs. Both apps support English and Indonesian. On Android `StringsTest` fails if the Kotlin code shows words of its own or a translation drifts.
- **Pinned UI crate.** The desktop UI crate is pinned to an exact version in `apps/desktop/Cargo.toml` (`gpui-kit = "=1.0.0"`); no git dependencies.
- **Data.** Never commit game archives, mod files, extracted maps, textures, recordings made from them, or secrets. `*.scs`, `*.cabrec`, `*.apk`, keystores, `/local/`, `/tests/private/` and `/dist/` are git-ignored. Fixtures are synthetic (see [testing.md](testing.md)). No personal data (profile names, account ids, user names in paths) in code, tests, docs or logs.

Before a pull request:

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check                    # `cargo deny check licenses` works offline
```

and, for Android changes, from `apps/android`: `./gradlew :core:test :app:testDebugUnitTest :app:lintDebug` and `./gradlew :app:checkLicense --no-configuration-cache`.

## Release artifacts

`scripts/build-desktop.ps1` writes `dist/cabpilot-desktop/`, emptying it first so it holds only the latest build:

```text
dist/cabpilot-desktop/
  cabpilot-<version>.exe          # cabpilot-<version>-debug.exe with -DebugBuild
  cabpilot_telemetry.dll          # the in-game plugin; keeps its plain name
```

The two files must stay together: the app installs the plugin DLL from its own folder into the game, only when the player clicks install. The map builder is inside the exe. The script refuses to run while a copy is running from `dist`. `<version>` is `workspace.package.version` in `Cargo.toml`.

`scripts/build-android.ps1` writes `dist/cabpilot-<versionName>-<variant>-<abi>[-unsigned].apk`, using the `versionName` in [the app build file](../apps/android/app/build.gradle.kts). The release build uses R8. To compare package sizes, build the same release with `-Target universal` and with the device's ABI, then compare the APKs in `dist/`.

There is no installer, updater or signing for the desktop app, and the Android release is built unsigned unless a keystore is supplied.

## Extending the map

A new layer or a style change touches these places, in order:

1. **Data.** Read it from the game files in `scs-map` / `scs-world` (parsers and geometry; byte layouts are documented in [game-formats.md](game-formats.md)) and gather it in `crates/map-build/src/build/` (`collect.rs` for shapes and points, `pictures.rs` for icons, `package.rs` for the tiles).
2. **Tiles.** Add the layer name constant and the writer in `crates/map-tiles/src/vtiler.rs` (and `mvt.rs` for new geometry encodings). Bump `LAYER_SCHEMA_REVISION` in `vtiler.rs`: it is part of the package identity, so a changed layer builds a new package and old ones are replaced. The reader in `mvt_read.rs` serves the desktop preview and tests.
3. **Style.** Add the layer to `apps/android/app/src/main/assets/styles/light.json` and `dark.json` (the same layer ids in both). `VectorStyleTest` checks the APK styles use local assets. Glyphs come from the APK and map artwork comes from the package; `VectorStyle` rejects sprite declarations.
4. **Desktop preview.** If the layer should show on the Maps page, extend `apps/desktop/src/features/maps/preview/{scene,style}.rs`.
5. **Tests and docs.** Add a golden or unit test beside the writer, run `cargo test -p map-tiles`, and update [map-pipeline.md](map-pipeline.md) and [protocol/map-package.md](protocol/map-package.md) in the same change.

When a shared fixture changes (`docs/protocol/fixtures/`), the Rust and Kotlin tests read the same file, so run both suites. `CABPILOT_UPDATE_FIXTURES=1 cargo test -p map-tiles --test pmtiles` rewrites `package.pmtiles`; `cargo test -p companion-server print_certificate_fixture -- --ignored --nocapture` prints a new certificate fixture.
