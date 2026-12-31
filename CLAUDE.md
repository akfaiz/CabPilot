# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

CabPilot is a local-first companion for Euro Truck Simulator 2 and American Truck Simulator: an in-game telemetry plugin (Rust DLL), a Windows and Linux desktop app (Rust, GPUI) that serves telemetry and builds maps, and an Android client (Kotlin, Compose, MapLibre). CI ([ci.yml](.github/workflows/ci.yml)) runs the checks below on every push to `main` and pull request to it, unless only Markdown changed; run them locally first.

## Commands

Rust, from the repository root:

```sh
cargo build --workspace
cargo run -p cabpilot-desktop                        # binary name: cabpilot

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check

cargo test -p <package> --test <file> <name>         # one test, e.g. -p companion-server --test lan_api
```

Package names are those of their folders, except `apps/desktop`, which is `cabpilot-desktop`. `crates/map-build` holds both the library and the `map-build` command line.

Android, from `apps/android` (`.\gradlew.bat` in PowerShell):

```sh
./gradlew :core:test :app:testDebugUnitTest :app:lintDebug
./gradlew :app:checkLicense --no-configuration-cache
./gradlew :core:test --tests '*RouteOnMapTest'       # one test class; add --rerun to force a real run
```

Distribution builds go to `dist/`: `scripts\build-desktop.ps1` (refuses to run while a copy from `dist` is open), `scripts\build-installer.ps1` (the same build packed with NSIS), `scripts\build-appimage.ps1` (Linux AppImage, built in a container; `-Check` runs clippy and the tests on Linux and the plugin's tests under Wine) and `scripts\build-android.ps1 -Target arm64-v8a`.

The version of every part, Android included, is the one in the root `Cargo.toml`, except `telemetry-plugin`, `telemetry-ipc` and `scs-sdk-sys`, which stay at `0.0.0` so that an unchanged plugin is the same file in every release ([Release artifacts](docs/development.md#release-artifacts)). A pushed `v*` tag sets it for its build and publishes a GitHub release ([Releasing](docs/development.md#releasing)).

To exercise the Android app without the game, run the LAN server with a synthetic drive and map (it prints a pairing link; on an emulator replace the host with `10.0.2.2`):

```sh
cargo run -p companion-server --example serve -- --loopback --synthetic-drive --synthetic-map --print-link --auto-approve-for-testing
```

`RustServerTest` (Kotlin against the real Rust server) is skipped unless `cargo build -p companion-server --example serve` has run first.

Developer tools (`map-build`, `map-check`, `scs-inspect`, `telemetry-replay`, `world-data`) are documented in [docs/development.md](docs/development.md#developer-tools).

## Architecture

Live path: game → `telemetry-plugin` → shared memory (`telemetry-ipc`, seqlock) → 20 Hz source thread → map identity stage (from `game.log.txt`) → route stage → `TelemetryHub` (latest value only) → `companion-server` (HTTPS/WSS, pinned TLS) → Android.

Way back (button box): Android → `controls.input` on the stream → `companion-server` (`controls`) → second shared region (`telemetry-ipc::input`) → `telemetry-plugin` → the game's input API.

Map path: `companion-service` starts the desktop executable again with `--map-build`. Run with `profiles`, that child reads the game profiles for the Maps page. Run with `build`, it reads archives (`scs-archive`, `scs-vfs`), parses and assembles them (`scs-map`, `scs-world`), and writes a PMTiles package (`map-tiles`) plus a route graph (`map-route`). The package goes to Android; the graph stays on the PC.

Boundaries to keep:

- `scs-*`, `map-tiles`, `map-route`, `telemetry-ipc` and `cabpilot-protocol` never depend on the server, service or UI. `companion-service` never depends on GPUI.
- `telemetry-plugin` depends only on `scs-sdk-sys` and `telemetry-ipc`. Its per-frame path does no I/O, locking or allocation, and no panic may cross the FFI boundary.
- Game and mod files are untrusted. Profiles and archives are parsed only in the map-build child, never in the desktop process or the server. The one exception is map identity: the service reads the game log and Workshop `versions.sii` files, both as size-capped text. Check every size, count and offset before it drives an allocation or loop.
- The desktop UI reaches the service only through `AdminApi` (synchronous, quick, safe on the UI thread; polled every 250 ms). Pairing approval, plugin install, map build and revocation exist there and not on the LAN API.
- Android `:core` is pure Kotlin/JVM with `domain`, `data` and `presentation` depending inward only (`LayeringTest`). Screens in `:app` never see credentials or network types (`UiLayerTest`).

Cross-language rules:

- Conventions Rust and Kotlin both rely on (heading, projection, pairing link, discovery records, message shapes, button ids) live in [docs/protocol/fixtures](docs/protocol/fixtures). Changing one means running both test suites.
- Wire values are SI units and an absent value is `null`, never `0`. Positions and distances are game meters (x east, y up, z south); Mercator is for drawing only.
- Staleness is judged by the receiver on its own monotonic clock.

Adding or changing a map layer touches `map-build`, `map-tiles/src/vtiler.rs` (bump `LAYER_SCHEMA_REVISION`, or old packages are not replaced), and both `light.json` and `dark.json` Android styles, which the desktop preview draws with too. See [Extending the map](docs/development.md#extending-the-map).

## Constraints

- Official SCS SDK only (its telemetry and input APIs): no memory scanning or injection, no input to the game but the fixed list of `Button` in `telemetry-ipc`, and never modify game files, saves or mod order (installing CabPilot's own plugin is the one exception).
- Never commit game archives, mod files, extracted maps, textures, recordings or secrets; fixtures are synthetic. No personal data (profile names, account ids, user names in paths) or pairing links and tokens in code, tests, docs or logs.
- New dependencies must be GPLv3-compatible and, if shipped, listed with exact version and license in [docs/licenses/README.md](docs/licenses/README.md). `gpui-kit` stays pinned exactly; no git dependencies.
- On Linux the game is the Windows build under Proton: the plugin stays a Windows DLL and shares memory through a file in `/dev/shm`. Check Linux-only code (`cfg(target_os = "linux")`) with `build-appimage.ps1 -Check`; a Windows build does not compile it.
- User-visible text goes in the catalogs: `apps/desktop/locales` (`en.json`, `id.json`, `de.json`, `pt-BR.json`) and Android `strings.xml`, all in English, Indonesian, German and Brazilian Portuguese (on Android `StringsTest` rejects literals and drift).
- Android `*CharacterizationTest` files record current behaviour, quirks included ([TESTING.md](apps/android/TESTING.md)). A refactor must not change them; change behaviour and test together on purpose.
- Lint warnings are errors on Android, as are Kotlin warnings in `:core`.

## Documentation

A change that crosses crate boundaries or alters a protocol or file format updates the matching document in the same change: the crate's or app's `README.md` for what it alone owns, [docs/](docs/README.md) for what spans several. Docs describe the present state only (no history), and mark ungrounded claims with `ASSUMPTION`. Commit subjects follow `type(scope): summary`.
