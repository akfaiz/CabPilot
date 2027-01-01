# Testing

The automated suites run on synthetic data and shared fixtures, without the game. CabPilot has also been used on a physical Android tablet during an active ETS2 job, and [on a Steam Deck](user-guide.md#cabpilot-on-a-steam-deck). The Windows installer and an Android APK of release 0.1.0 have been installed from the release page and work, on a Windows 11 PC and a phone (2026-12-27). In ATS, the drawn map, coordinates and routes have been checked on a few jobs.

## Run everything

```text
cargo test --workspace
cd apps/android && ./gradlew :core:test :app:testDebugUnitTest
```

A single crate or file: `cargo test -p <package> [--test <file>] [name]`. On Windows PowerShell, run `.\gradlew.bat` from `apps/android`.

- The fake plugin host is Windows-only. `scripts\build-appimage.ps1 -Check` runs the Rust suites on Linux in a container, and the plugin's under Wine.
- The Kotlin tests against the real server need the Rust `serve` example built first ([Working without the game](development.md#working-without-the-game)).
- Ignored tests (`-- --ignored --nocapture`) need something of yours, such as a real package for the preview's timing, or print a new fixture.

## What is covered

| Area | Where | What it holds |
|---|---|---|
| Plugin and FFI | `scs-sdk-sys`, `telemetry-plugin/tests/fake_host.rs` | The transcribed SDK layouts. A fake host plays the game: a full session, refused channels, unsupported versions, repeated init and shutdown. An unavailable value is absent, never zero |
| Shared memory | `telemetry-ipc` | Layout, refused regions, and `concurrent_reads_are_never_torn` (one writer, three readers, 200,000 frames). On Linux the shared file too, and `packaging/linux/test-proton-link.sh` reads a publisher that runs under Wine |
| Button box | `telemetry-ipc` (`input`), `telemetry-plugin/tests/fake_input_host.rs`, `companion-server` (`controls`, `tests/lan_api.rs`), Kotlin `ButtonBoxTest`, `ConnectionManagerTest` | Taps between two frames, letting go when a device, stream or program falls silent, nothing pressed late, the switch, unknown ids. `RustServerTest` presses a button on the real server. How the real game takes the presses is not covered |
| Archives and mounts | `scs-archive`, `scs-vfs` | HashFS and ZIP built in memory and mod folders on disk; limits refused before allocating, lying sizes, path traversal, and sweeps of damaged archives that must not panic. Mount order, and map identity with every reason to refuse it and the mods that are not part of it |
| Parsers | `scs-map` | Sectors and descriptors built byte by byte, with sizes worked out by hand from the layout notes and not by calling the parser. On real files, `map-check sectors <archive>` requires every sector's walk to end at the end of its file |
| Tiles and package | `map-tiles` | Encodings against hand-worked bytes and the MVT specification's own examples; clipping, winding, determinism, damaged directories; no path or user name in the files |
| LAN API | `companion-server/tests/lan_api.rs`, `maps.rs` | Real server and clients over TLS on loopback: pinning, one-use pairing, approval, revocation, credential refresh, stream rate and limits, map downloads |
| Service and map build | `companion-service/tests` | Pairing with an administrator's approval; staged publication, replacement, cancel, and refusal when the inputs changed. Some tests run a real child process |
| Map data and graph | `map-build`, `scs-world` | Geometry, labels, ferry curves and berths, and the road graph made from game data |
| Navigation | `map-route/tests/routing.rs`, `companion-server/tests/navigation.rs`, `companion-server` (`navigation/guidance/tests.rs`), Kotlin `ConnectionManagerTest`, `CueNoticesTest`, `RouteOnMapTest`, `SpokenWordsTest` | Routing on hand-built graphs, choice of destination, progress, maneuvers and spoken cues. [`map-check route-sim`](../tools/map-check/README.md#route-quality-check-route-sim) measures a real graph |
| Android | `:core`, `:app` | See [TESTING.md](../apps/android/TESTING.md). There are no instrumented or Compose UI tests |
| Desktop | `cabpilot-desktop` | Headless GPUI tests of pages, pairing, map actions, the setup checklist and the preview's window and search, and plain tests of the preview, one of which draws a small package. That test prints `SKIPPED` and passes on a machine without Vulkan and OpenGL. The look of the tray icon and its menu needs a display |

## Fixtures

All committed fixtures are synthetic or small derived data. Never commit game archives, mod files, extracted maps, textures, or recordings made from them. Recordings (`*.cabrec`), built packages and graphs, and `local/` are git-ignored.

### Rust and Kotlin fixtures

Both suites read [`docs/protocol/fixtures/`](protocol/fixtures/), which has what both apps must agree on, `releases.json` for [updates](development.md#updates-of-the-apps) included. The Kotlin tests find it through the `cabpilot.fixtures` property in `core/build.gradle.kts`.

| Fixture | What it covers | Rust reader | Kotlin reader |
|---|---|---|---|
| `api-messages.json`, `discovery-records.json`, `pairing-links.json` | Wire, discovery and pairing cases, written by hand | `cabpilot-protocol` | `FixtureTests` |
| `button-box.json` | Every button a client may press, with the game's mix | `companion-server` (`controls`) | `ButtonBoxTest` |
| `server-certificate.json` | Public-key pin for a throwaway certificate; the private key was discarded | `companion-server` identity tests | `FixtureTests` |
| `mercator.json` | Projection and tile coordinates, generated by an independent Python implementation | `map-tiles/tests/mercator.rs` | `VectorMapTest` |
| `heading-convention.csv` | Forward heading from a real drive, comparing reported heading with displacement | `telemetry-replay/tests/heading_fixture.rs`, `companion-server/src/telemetry.rs` | `VectorMapTest` |
| `package.pmtiles` | Metadata, two tiles and small images emitted by the Rust writer; Rust compares the decoded contents, since compressed bytes can vary | `map-tiles/tests/pmtiles.rs` | `PmtilesArchiveTest` |
| `package-heights.pmtiles` | A package with heights after its pictures; the heights are made-up bytes, since both sides hand them on unread | `map-tiles/tests/pmtiles.rs` | `PmtilesArchiveTest` |

See [Extending the map](development.md#extending-the-map) for the fixture regeneration commands. `crates/scs-archive/tests/data/cityhash_vectors.txt` is sampled from the test vectors of an MIT-licensed project ([licenses](licenses/README.md)).

### Real map region

The one fixture that is not committed: [`local/fixtures/real-region`](development.md#building-the-real-map-region) is a part of the game's real map with its route graph, about 17 km of road from Calais to Rotterdam. It is game data, so each machine builds its own. `crates/map-route/tests/real_region.rs` keeps it whole and skips itself when it is absent. `serve --real-map` drives a truck through it, and the `e2e-android` skill (`.claude/skills/e2e-android/SKILL.md`) runs that end to end on an emulator.

## Marker alignment tolerance

Rule: for a recorded drive, at least 99 % of positions at 1 m/s or faster must be within 10 m of a drawn road or prefab line, or inside a prefab outline. The median distance to the nearest line must be at most 3 m. A 2+2 road can put the truck 6.6 m from the center line; 10 m accommodates the wider crossings with slack.

- **On the PC:** `map-check drive <game folder> <recording.cabrec> [--mod <archive>]...` prints the distances to the nearest line and the share within 3, 5, 10 and 20 m. It always exits 0; the rule is applied by reading the numbers.
- **In the renderer:** the debug-only `VectorSpikeActivity` replays a `<name>.drive.csv` on an emulator and, in `verify` mode, asks MapLibre which roads it drew near the marker. It shows that map and marker share one plane; it does not replace the check on the PC. No converter from `.cabrec` to that CSV is in the repository.

Measured on 2026-12-20 on the base game with DLC maps:

| Drive | Median to nearest line | Within 10 m of a line or inside an area | Renderer check |
|---|---:|---:|---:|
| Düsseldorf area | About 2.2 m | 99.8 % | 99.7 % |
| Iceland | About 1.9 m | 99.8 % | 99.4 % |

Larger roundabouts, other road types, map mods and physical devices are not covered, nor is whether the prefab outlines match the game's own map.
