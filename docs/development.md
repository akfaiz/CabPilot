# Development guide

How to build, run, check and package CabPilot, and what the developer tools do. Commands and flags were read from the code (`Cargo.toml`, `scripts/*.ps1`, the Gradle files and each tool's argument parser). Tests and what they cover are in [testing.md](testing.md); parts and boundaries are in [architecture.md](architecture.md).

## Prerequisites

| Need | Version or note | Source |
|---|---|---|
| Rust (stable) with `x86_64-pc-windows-msvc` | The workspace uses edition 2024 and `let` chains (stabilized in Rust 1.88). The project's minimum supported Rust version has not been tested. | [Cargo.toml](../Cargo.toml) |
| Visual Studio Build Tools (MSVC, Windows SDK) | Needed for native Windows builds and the desktop app's icon resource. | [Desktop build script](../apps/desktop/build.rs) |
| `cargo-deny` | Install with `cargo install cargo-deny`. | [deny.toml](../deny.toml) |
| NSIS 3 | Only for the Windows installer. Install with `winget install NSIS.NSIS`. | [Installer build script](../scripts/build-installer.ps1) |
| A container engine | Only for the Linux AppImage and the Linux checks; the build script finds the one that is installed. The machine needs about 15 GB of disk. | [Dockerfile](../packaging/linux/Dockerfile) |
| JDK 17 or newer | `scripts/build-android.ps1` falls back to Android Studio's bundled JDK (`...\Android Studio\jbr`) when `JAVA_HOME` is unset. | [Android build script](../scripts/build-android.ps1) |
| Android SDK | Install the platform specified by `compileSdk` (including its minor version). Set the SDK path in `apps/android/local.properties` if needed; the file is Git-ignored. | [Android app build file](../apps/android/app/build.gradle.kts) |
| Gradle | Use the checked-in wrapper. Dependency versions are in the version catalog. | [Gradle wrapper](../apps/android/gradle/wrapper/gradle-wrapper.properties), [version catalog](../apps/android/gradle/libs.versions.toml) |
| ETS2 or ATS with the CabPilot plugin | Only for live checks. Everything else works with recordings and synthetic data. | |

Windows is the validated platform for the desktop app, the plugin and the shared-memory link (`telemetry-ipc` uses a Windows named mapping; the plugin is a Windows DLL). The desktop app is also built, linted and tested for Linux, in a container ([Linux](#linux)); macOS is unverified. The Android app builds with Gradle on any host that has the SDK (only Windows was used).

See [Architecture](architecture.md#5-crates-apps-and-tools) for where each component lives. Run the checks below locally before you push; [CI](#continuous-integration) runs them again.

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
scripts\build-installer.ps1              # the same release build, packed as dist\cabpilot-<version>-windows-x86_64-setup.exe
scripts\build-appimage.ps1               # the Linux app, as dist\cabpilot-<version>-linux-x86_64.AppImage
scripts\build-appimage.ps1 -Check        # clippy and tests on Linux, and the plugin's tests under Wine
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

- The app keeps its data in `%LOCALAPPDATA%\CabPilot` (elsewhere `$XDG_DATA_HOME/cabpilot` or `~/.local/share/cabpilot`): `maps/` (published packages with their manifests and `.cabroute` graphs), `maps-build/` (staging, emptied around every build), the server identity and paired-device state, and `updates/` (on Windows, the installer of a newer version until the next one).
- A second launch activates the running instance (single-instance guard). Quit from the tray icon.
- Started with `--map-build` as its first argument the program runs the map builder and exits before any window, guard or service starts. The service starts its own executable this way for every map build, so the build is a separate low-priority process that can be killed on cancel. The `map-build` library is linked into the desktop binary; there is no second executable to install.
- Development only, behind the `driver` Cargo feature (`cargo run -p cabpilot-desktop --features driver`): `CABPILOT_DATA_DIR` moves the data folder and `CABPILOT_LOOPBACK_ONLY` keeps the service off the network, so a UI test script can click, type and take screenshots. Ordinary builds ignore both variables.
- The game log read for map identity defaults to `Documents\<game name>\game.log.txt` under the user profile.

To work on the Android app against a PC without the game, run the example server (see Working without the game).

## Developer tools

All tools are read-only on game files. Build once, then run from `target/debug` or `target/release`, or use `cargo run -p <tool> -- <args>`.

| Tool | Does |
|---|---|
| [`map-build`](../crates/map-build/README.md#command-line) | Builds a map package and route graph; lists profiles; shows a map identity |
| [`map-check`](../tools/map-check/README.md) | Checks the parsers, the graph and recorded drives against real files; measures route quality; clips a graph |
| [`scs-inspect`](../tools/scs-inspect/README.md) | Looks inside a game archive |
| [`telemetry-replay`](../tools/telemetry-replay/README.md) | Records a drive, describes it, replays it without the game |
| [`world-data`](../tools/world-data/README.md) | Makes the world map in `map-tiles` from Natural Earth; needed only to change it |

## Working without the game

- **Synthetic drive through the real pipeline.** `cargo run -p companion-server --example serve -- --loopback --synthetic-drive --synthetic-map --print-link --auto-approve-for-testing` runs the LAN server with a repeating made-up drive and a tiny matching map package, and prints a pairing link. Add `--data-dir DIR` and `--port N` as needed; on an emulator replace the host in the link with `10.0.2.2`. `--auto-approve-for-testing` skips the approval prompt: never use it on a network you do not control. `--synthetic-map` requires `--synthetic-drive`. Add `--synthetic-route` (needs `--synthetic-map`) to give the map route data in memory: the drive's road carried 100 m back and 600 m on, three gas stations, a rest place, a repair service, a garage, a city (Lyon, in France), a company (Tradeaux), a truck dealer (Volvo) and a landmark (Old Lighthouse), with the navigator running, so the Navigate panel's nearest stops and search, and routes, can be tried.
- **A real map region, driven.** A part of the game's real map (Calais, Lille, Brussels, Antwerp, Rotterdam: three countries, 169 stops, a 17 km route), with its route graph clipped to the same box, for tests and manual runs that need a long real road. It is game data, so it is built on your machine into the ignored `local/fixtures/real-region` and never committed; [Building the real map region](#building-the-real-map-region) says how. `--real-map DIR --drive-from X,Z --drive-to X,Z` serves the package and graph in `DIR` and drives the truck along CabPilot's own route between the two points (game meters), again and again, through the navigator as the game's telemetry would go. The truck is of the game the package names, so an ATS package is driven as ATS, at 55 mph and without AdBlue:

  ```sh
  cargo run -p companion-server --example serve -- --loopback --auto-approve-for-testing --print-link \
    --real-map local/fixtures/real-region --drive-from -31140,-5505 --drive-to -20545,-9305
  ```

  `--drive-kmh N` (default 80) sets the speed; `--low-fuel` and `--break-soon` set the game's warnings so the readings turn red, or the buttons that offer a stop appear where those are hidden; `--job` gives a made-up cargo job and `--coach` a coach job; `--lights` works the lamps, the engine brake and the retarder in turn and gives the dashboard's small gauges their figures; `--faults` lights the warnings and damages the truck. It needs `--loopback` and is not combined with the synthetic options. Points are found on the nearest roads within 1.5 km, so a city center from `map-check cities <game folder>` works. The drive reports the package's own `sourceMapId`, so the Android app's Maps screen lists the package as matching the game. The `e2e-android` skill (`.claude/skills/e2e-android/SKILL.md`) drives the whole app against this server on an emulator.
- **Replay a recording.** `telemetry-replay replay <file.cabrec>` feeds the desktop app (Windows). A replay carries no map identity from the game log (each replay is a new session, and only the plugin writes a session's marker into the log), so the live marker stays hidden behind the [identity gate](map-pipeline.md#session-bound-identity-and-the-freshness-gate-live-match). The example server with `--synthetic-map` is the path that shows a marker.
- **Offline map build.** `map-build build` needs the installation, the game's user folder, and the target profile's `profile.sii`. The profile supplies the module and mod order. The installation supplies the pack-set version and installed DLCs. A complete session-matched game log is required for [live map identity](map-pipeline.md#session-bound-identity-and-the-freshness-gate-live-match).
- **Fake host for the plugin.** The plugin's tests drive its SDK entry points with a fake host; no game is needed.
- **Cross-language check.** `./gradlew :core:test` includes a test that starts the Rust example server (`cargo build -p companion-server --example serve` first; the test is skipped, with a message, when `target/debug/examples/serve`, `serve.exe` on Windows, is missing).
- `cargo run -p companion-server --example announce` and `cargo run -p telemetry-ipc --example watch` are small helpers for mDNS announcement and for watching the shared memory (not documented further here; read the files for their arguments).

### Building the real map region

`local/fixtures/real-region` is not in the repository: it is derived from SCS Software's game data, and game data is never committed (see [CONTRIBUTING.md](../CONTRIBUTING.md)). `local/` is ignored by git, so build the region once per machine. Skip this if the folder already holds `region.pmtiles`, `region.pmtiles.manifest.json` and `region.pmtiles.cabroute`. `cargo test -p map-route --test real_region` skips itself when they are missing and checks them when they are there.

It needs the game installed, its user folder and the two release tools. The build reads the game's archives only; the game's own profiles, saves and mod order are not read or changed, because it uses a scratch profile of its own with no mods.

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
3. **Build the package and the full graph** into a work folder (`local/fixtures/build`). `--bounds` cuts only the tiles; the route graph always covers the whole map, about 53 MB. The build took 17 to 20 s on one PC. The box below is game meters (x east, z south), from Calais through Lille, Brussels and Antwerp to Rotterdam:

   ```sh
   target/release/map-build build "<game folder>" --out local/fixtures/build/region.pmtiles \
     --user-dir "<game user folder>" --profile 73637261746368 \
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

Useful points: Calais `-31140,-5505`, Lille `-26839,-2930`, Brussels `-23504,-3583`, Antwerp `-22265,-6197`, Rotterdam `-20545,-9305`. To use another region, change the box in steps 3 and 4 and the points; the tests expect this one. Rebuild after a change of `LAYER_SCHEMA_REVISION` or of the route graph format, or when the Android app no longer accepts the package.

## Measuring map builds

`scripts\bench-map-build.ps1` builds `map-build` from one or more versions of the code, has each make the same map several times in turn, and shows time, processor time, memory and file sizes side by side, with the difference to the first one. Use it before and after a change that may cost time or memory, or change the size of a map.

```powershell
scripts\bench-map-build.ps1                                    # the files as they are, ETS2 without mods, 3 runs
scripts\bench-map-build.ps1 -Ref main, .                       # compared with main; "." is the files as they are
scripts\bench-map-build.ps1 -Ref v0.2.0, HEAD -Game ets2, ats -Runs 5
scripts\bench-map-build.ps1 -Ref main, . -Profile "My profile"  # with the mods of a profile
scripts\bench-map-build.ps1 -Ref main, . -Without shading       # without a part of the map
```

- It needs an installed game, which it finds through Steam (else `-GameDir`). It only reads the game, its mods and the profiles; without `-Profile` it makes up a profile without mods.
- Compare the fastest times. The first run reads the game's files from the disk, so use at least two, and close the game.
- "Same files" tells whether the package and the route graph are those of the first version to the byte, as they should be after a change that is only about speed.
- The memory is the most that any run took, as Windows counts it for the process.
- Everything goes to `target\bench`: the programs, so that a commit is built once, the logs, and `results.csv` with every run so far. `-KeepMaps` keeps the maps there too. They are made from the game's files: do not commit or pass them on.

## Conventions

- **License.** `GPL-3.0-or-later`; see [LICENSE](../LICENSE).
- **Dependencies.** Follow [deny.toml](../deny.toml) for Rust's license and source policy. Add every shipped dependency to [licenses/README.md](licenses/README.md).
- **Android licenses.** `:app:checkLicense` fails on a license that is not in `apps/android/app/allowed-licenses.json`. Every build also fails on a library that [the licenses in the app](#android-licenses) do not cover.
- **Lints.** Workspace-wide: `unsafe_op_in_unsafe_fn` is denied, `missing_debug_implementations` warns, clippy `all` warns. Android: lint warnings are errors; Kotlin warnings are errors in `:core`.
- **Language.** User-visible words live in `apps/desktop/locales/` (embedded with `rust-i18n`) and Android's `strings.xml` catalogs. Both apps support English, Indonesian, German and Brazilian Portuguese. On Android `StringsTest` fails if the Kotlin code shows words of its own or a translation drifts.
- **Pinned UI crate.** The desktop UI crate is pinned to an exact version in `apps/desktop/Cargo.toml` (`gpui-kit = "=1.2.0"`); no git dependencies.
- **Data.** Never commit game archives, mod files, extracted maps, textures, recordings made from them, or secrets. `*.scs`, `*.cabrec`, `*.apk`, keystores, `/local/`, `/tests/private/` and `/dist/` are git-ignored. Fixtures are synthetic (see [testing.md](testing.md)). No personal data (profile names, account ids, user names in paths) in code, tests, docs or logs.

### Claude Code skills

[`.claude/skills`](../.claude/skills) holds instructions that Claude Code loads when a task calls for them:

| Skill | For | Source |
|---|---|---|
| `check-changes` | The checks below, picked by what changed and run side by side | CabPilot |
| `e2e-android` | The Android app on an emulator against the real server | CabPilot |
| `e2e-desktop` | The desktop app through its UI driver, with throwaway data | CabPilot |
| `jetpack-compose-performance` | Finding and fixing slow Compose code | [android/skills](https://github.com/android/skills) at `c3391a1`, Apache-2.0 |
| `maplibre-native-gl-js-parity` | Style features that MapLibre Native lacks or got late | [maplibre-agent-skills](https://github.com/maplibre/maplibre-agent-skills) at `fcad441`, MIT |

The last two are unchanged copies with their license beside them; to update one, read the new version and replace the folder. They are not shipped in any app. Where a skill disagrees with this guide or `CLAUDE.md`, the project's own rules win.

### Before a pull request

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check                    # `cargo deny check licenses` works offline
```

and, for Android changes, from `apps/android`: `./gradlew :core:test :app:testDebugUnitTest :app:lintDebug` and `./gradlew :app:checkLicense --no-configuration-cache`.

### Continuous integration

[`ci.yml`](../.github/workflows/ci.yml) runs on GitHub Actions for every push to `main` and every pull request to it, and by hand from the Actions tab. A change to Markdown files alone does not start it; the fixtures and license texts in `docs/` do, because tests read them. Its jobs run at the same time:

| Job | What it runs |
|---|---|
| Quality | `cargo fmt`, `cargo deny` |
| Windows | clippy and all Rust tests |
| Linux | the same on Linux, and the plugin under Wine: what `scripts\build-appimage.ps1 -Check` runs, in the same Debian |
| Android | tests, lint and licenses, with `RustServerTest` against a server built in the job |

No job has the game, so tests that need its files or a real map skip themselves. The compiler version is set in the workflow, once for all jobs and once in the image of the Linux job, and in `release.yml`; a new package in [the Dockerfile](../packaging/linux/Dockerfile) goes into the workflow too. Actions are pinned to a commit.

## Release artifacts

`scripts/build-desktop.ps1` writes `dist/cabpilot-desktop/`, emptying it first so it holds only the latest build:

```text
dist/cabpilot-desktop/
  cabpilot-<version>.exe          # cabpilot-<version>-debug.exe with -DebugBuild
  cabpilot_telemetry.dll          # the in-game plugin; keeps its plain name
  LICENSE.txt
  licenses/                       # notices of everything linked into the two files
```

The exe and the DLL must stay together: the app installs the plugin DLL from its own folder into the game, only when the player clicks install. The map builder is inside the exe. The script refuses to run while a copy is running from `dist`. `<version>` is `workspace.package.version` in `Cargo.toml`. The Visual C++ runtime is linked in (`+crt-static`), as a PC may not have it; this build uses `target/x86_64-pc-windows-msvc`.

The app offers a plugin update whenever the SHA-256 of the installed DLL differs from that of its own, so an unchanged plugin must come out as the same file in every release. Three things see to that:

- the linker writes no build time into it (`/Brepro` here, `--no-insert-timestamp` in the Dockerfile);
- `telemetry-plugin`, `telemetry-ipc` and `scs-sdk-sys` stay at version `0.0.0`, as Cargo hashes the version of a crate into its code. A crate of this repository that the plugin comes to depend on needs the same;
- the plugin is built by a cargo command of its own. In one command with the app, it would get the features the app asks of shared crates such as `windows-sys`, and change with them.

Another Rust compiler, linker or version of `windows-sys` can still change the file, and the app then offers an update once.

`scripts/write-notices.ps1`, which it calls, collects the license files of the linked crates. It stops at a crate that has none: copy upstream's text to `docs/licenses/texts` and name it in the script. The notices of the Rust standard library come from the `rust-docs` component of the toolchain.

`scripts/build-installer.ps1` runs that build and packs it into `dist/cabpilot-<version>-windows-x86_64-setup.exe` with [NSIS](https://nsis.sourceforge.io) 3 (`winget install NSIS.NSIS`); `-SkipBuild` packs the build that is there. The definition is [`packaging/windows/cabpilot.nsi`](../packaging/windows/cabpilot.nsi). The installer:

- installs for the current user in `%LOCALAPPDATA%\Programs\CabPilot`, without administrator rights, as `cabpilot.exe` in every version;
- never touches the game: the app installs the plugin when the player clicks;
- does not go on while the app runs (a silent run, `/S`, ends with exit code 3);
- with `/S /UPDATE`, as [the app's own update](#updates-of-the-apps) starts it, waits up to 60 seconds for the app to close and starts the new one at the end;
- on uninstall, keeps `%LOCALAPPDATA%\CabPilot` (maps, settings, paired devices) unless the player ticks it, and leaves the plugin in the game's folder and says how to take it out;
- is in English only; the app has its own language setting.

`scripts/build-android.ps1` writes `dist/cabpilot-<version>-android-<abi>.apk`, with `-debug` or `-unsigned` before the extension for a debug or an unsigned release build. It uses the version in `Cargo.toml`, from which [the app build file](../apps/android/app/build.gradle.kts) takes `versionName` and `versionCode`. The release build uses R8. To compare package sizes, build the same release with `-Target universal` and with the device's ABI, then compare the APKs in `dist/`.

### Linux

`scripts/build-appimage.ps1` writes `dist/cabpilot-<version>-linux-x86_64.AppImage`. It collects the notices, then runs the stages of [`packaging/linux/Dockerfile`](../packaging/linux/Dockerfile) in containers:

- the app is built on Debian 13 and needs glibc 2.39 or newer (read from the finished file). It runs on SteamOS 3.9; an older SteamOS has not been tried;
- the plugin is built with MinGW as a Windows DLL, as the game under Proton loads it, and sits beside the app in the AppImage;
- `make-appimage.sh` bundles `libxkbcommon`, `libxkbcommon-x11` and `libxcb-xkb` and stops if the app links a library nobody has decided about;
- the [AppImage runtime](https://github.com/AppImage/type2-runtime) is pinned by its SHA-256 and does not need libfuse2;
- [`appimagetool`](https://github.com/AppImage/appimagetool), pinned the same way, packs it, writes into it where updates are found (the GitHub releases of this repository) and makes `cabpilot-<version>-linux-x86_64.AppImage.zsync`.

With that `.zsync` file on a release, a tool such as [AppImageUpdate](https://github.com/AppImageCommunity/AppImageUpdate) updates an older AppImage and downloads only the parts that changed. A stable version looks at the latest release and passes over pre-releases; a pre-release looks at both. It reads the releases without an account, so it works only while the repository is public. The names of the files must keep their pattern, as older AppImages search for it.

Only the paths in `Dockerfile.dockerignore` enter the container. `-Check` runs clippy and all tests on Linux, the tests of `telemetry-ipc` and `telemetry-plugin` under Wine, and [`test-proton-link.sh`](../packaging/linux/test-proton-link.sh), in which a Linux program reads what a Windows one publishes under Wine.

The desktop app is not signed, so Windows SmartScreen may warn about the installer, and the Android release is built unsigned unless a keystore is supplied.

### Updates of the apps

Both apps read the GitHub releases of this repository ([the rules](security.md#updates)); the shared cases are in [`releases.json`](protocol/fixtures/releases.json). Older versions in use rely on this, so it must not change:

- the tag is `v<version>`, and the files have the names [below](#releasing);
- a file is never replaced after its release was published, as its SHA-256 is looked up earlier than it is downloaded;
- the installer understands `/S /UPDATE`;
- every Android release is signed with the same key.

A copy updates itself only if it came from the installer (`cabpilot.exe` with `uninstall.exe` beside it), runs as an AppImage, or is a release build of the Android app. Others, such as `cargo run`, `dist/cabpilot-desktop` and debug APKs, never look; the desktop's Settings then shows a link to the download page.

`cargo test -p companion-service --lib update::github -- --ignored` reads the real latest release.

## Releasing

Pushing a tag such as `v0.1.0` starts [`release.yml`](../.github/workflows/release.yml), which publishes a GitHub release with:

- `cabpilot-<version>-windows-x86_64-setup.exe`, the Windows installer;
- `cabpilot-<version>-android-arm64-v8a.apk` for nearly every phone and tablet, and `cabpilot-<version>-android-universal.apk` for any device, both signed;
- `cabpilot-<version>-linux-x86_64.AppImage` for Linux, and its `.zsync` file for [other update tools](#linux).

The tag is the version. `scripts/set-version.ps1` writes it into `Cargo.toml` and `Cargo.lock` of each build (the crates of the plugin [keep theirs](#release-artifacts)), so About shows it in both apps; nothing is committed. The notes are the section of that version in the [changelog](../CHANGELOG.md), taken by `scripts/release-notes.ps1`, which adds a **Full Changelog** link to the commits since the version before it in that file.

A version is `MAJOR.MINOR.PATCH` with 0 to 99 in the last two numbers, or one before it: `0.2.0-alpha.1`, `0.2.0-beta.1` or `0.2.0-rc.1` (1 to 29), which is published as a pre-release. Android's `versionCode` is made from it and rises in that order, so an update installs over an older version.

### Make a release

1. In `CHANGELOG.md` rename `## [Unreleased]` to `## [<version>] - <date>` and add an empty `## [Unreleased]` above it. Without that section the workflow stops before it builds. At the end of the file add the address of the new version and let that of `[Unreleased]` compare with its tag.
2. Commit, push to `main` and wait for CI. The release workflow does not run the tests again, and a change to Markdown alone does not start CI.
3. Push the tag:

   ```text
   git tag v<version>
   git push origin v<version>
   ```

**Run workflow** on the Actions tab, on a branch, is a rehearsal: it builds and signs everything with the version in `Cargo.toml`, keeps the files with the run and publishes nothing.

## Android licenses

Settings, About, Licenses shows the notices of everything in the APK. The Gradle task `LicenseAssets` ([app build file](../apps/android/app/build.gradle.kts)) packs them into every build from [`licenses.json`](../apps/android/app/licenses.json): each entry has a name, a license, the libraries it covers (`group:module`, or a prefix ending in `*`) and its texts, named from the repository root and mostly in [`docs/licenses/texts`](licenses/texts). The versions come from the resolved libraries of that build. A library that no entry covers fails the build, and so does an entry whose libraries are gone.

What a library bundles is not seen by that check and has an entry of its own: LibYuv in CameraX, the Public Suffix List in OkHttp. The text of MapLibre Native holds those of the C++ libraries in it (`LICENSES.core.md` of its release, without the Markdown marks); renew it when `maplibre` changes version.

## Extending the map

A new layer or a style change touches these places, in order:

1. **Data.** Read it from the game files in `scs-map` / `scs-world` (parsers and geometry; byte layouts are documented in [game-formats.md](game-formats.md)) and gather it in `crates/map-build/src/build/` (`collect.rs` for shapes and points, `pictures.rs` for icons, `package.rs` for the tiles). If it is a kind of file that was not read before, add it to `crates/scs-vfs/src/map_data.rs`, or a mod with only that file [does not count as part of the map](map-pipeline.md#mods-that-are-not-part-of-the-map).
2. **Tiles.** Add the layer name constant and the writer in `crates/map-tiles/src/vtiler.rs` (and `mvt.rs` for new geometry encodings). Bump `LAYER_SCHEMA_REVISION` in `vtiler.rs`: it is part of the package identity, so a changed layer builds a new package and old ones are replaced. The reader in `mvt_read.rs` serves the tests.
3. **Style.** Add the layer to `apps/android/app/src/main/assets/styles/light.json` and `dark.json` (the same layer ids in both). `VectorStyleTest` checks the APK styles use local assets. Glyphs come from the APK and map artwork comes from the package; `VectorStyle` rejects sprite declarations.
4. **Desktop preview.** Nothing to add: it draws with the Android styles, compiled into the desktop app. Look at the layer on the Maps page. A new source or glyph range has to be named in `apps/desktop/src/features/maps/preview/resources.rs`, whose tests fail until it is.
5. **Tests and docs.** Add a golden or unit test beside the writer, run `cargo test -p map-tiles`, and update [map-pipeline.md](map-pipeline.md) and [protocol/map-package.md](protocol/map-package.md) in the same change.

When a shared fixture changes (`docs/protocol/fixtures/`), the Rust and Kotlin tests read the same file, so run both suites. `CABPILOT_UPDATE_FIXTURES=1 cargo test -p map-tiles --test pmtiles` rewrites `package.pmtiles` and `package-heights.pmtiles`; `cargo test -p companion-server print_certificate_fixture -- --ignored --nocapture` prints a new certificate fixture.
