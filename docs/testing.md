# Testing

Run the automated suites with synthetic data and shared fixtures. CabPilot has also been tested on a physical Android tablet during an active ETS2 job. In ATS, the drawn map, coordinates and routes have been checked on a few jobs.

## Run everything

```text
cargo test --workspace
cd apps/android && ./gradlew :core:test :app:testDebugUnitTest
```

A single crate or file: `cargo test -p <package> [--test <file>] [name]`. Package names are the `name` fields in each `Cargo.toml` (for example `map-tiles`, `companion-server`, `cabpilot-desktop`, `telemetry-ipc`). Ignored tests: `cargo test ... -- --ignored --nocapture`.

On Windows PowerShell, run `.\gradlew.bat` from `apps/android`. The fake plugin host is Windows-only. `scripts\build-appimage.ps1 -Check` runs the Rust suites on Linux in a container, and the plugin's under Wine. Build the Rust `serve` example to include the Kotlin integration tests; see [Working without the game](development.md#working-without-the-game). Some ignored tests need local data, such as the real-package timing test.

## Test strategy by area

**Plugin ABI and FFI sizes.** `scs-sdk-sys` asserts the transcribed layouts and constants (including the frame-start struct) and that optional function pointers use the null niche. `telemetry-plugin/tests/fake_host.rs` plays the game's part: it provides the SDK registration functions, records the callbacks the plugin registers, sends events and channel values, and reads the shared memory like the desktop app does. It covers a full session, refused channels, unsupported SDK versions and parameters, repeated init and shutdown, the real exported init symbol with the default mapping name, and a job's places reaching the frame. A value the game reports as unavailable clears its validity bit instead of reporting zero; non-finite values count as absent. Run: `cargo test -p scs-sdk-sys -p telemetry-plugin`.

**IPC seqlock.** `telemetry-ipc` tests the layout (stable, padding-free, region constants), rejects short, misaligned, unwritten or incompatible-major regions, resets sequence on publisher restart, and runs `concurrent_reads_are_never_torn`: one writer publishes 200,000 frames while three readers (each with a 60 s deadline) require every successful read to be a coherent frame belonging to its sequence number, and sequences never to go backwards. Run: `cargo test -p telemetry-ipc`. On Linux it also covers the shared file and what the reader refuses. `packaging/linux/test-proton-link.sh` runs a publisher under Wine and a Linux reader: frames arrive, a second publisher is found, and the file is gone after a normal exit and after a kill. This is Debian's Wine; Proton on a Steam Deck has not been tried.

**Archive and VFS.** `scs-archive` builds small HashFS and ZIP archives in memory (`tests/support/mod.rs`), so no game file is needed. Cases: plain and zlib entries, listings and walks, entry-count, size and file limits refused before allocating, tables past the end of the file, header sizes that lie, flipped bytes failing the checksum, encrypted ZIP entries refused, non-UTF-8 and path-traversal names never exposed, directory listings that name their own parent, and "damaged archives never panic" sweeps. `scs-vfs` covers last-mount-wins, mount order, merged listings, folder views, version-matched workshop packages, and map identity (independent of session, refusing incomplete or ambiguous loads, refusing archives modified after the session began, naming every failure reason).

**Parser walks.** `scs-map` builds sectors byte by byte in memory with expected sizes worked out by hand from the layout notes, not by calling the parser, so a mistake on either side disagrees. It checks every item kind at zero counts, items in sequence, an unknown kind stopping the parse with its position, bytes the walk cannot account for being rejected, counts that do not fit the file being corrupt, older versions refused unless their layout is confirmed, and damaged input never panicking. The same rule on real files is `map-check sectors <archive>`: every sector's walk must end exactly at the end of its file.

**Tiler, MVT and PMTiles.** `map-tiles` encodes a line, a polygon and a point and compares the output to bytes worked out by hand or to the vector tile specification's own example bytes; rings must be closed with the required winding and bad rings are refused. It checks clipping, tile-edge continuation by buffer, simplification keeping ends, determinism (same input gives the same bytes), identical tiles stored once, a tile added twice being an error, damaged directories being errors and never panics, the finished package matching its manifest, nothing appearing at the final name until the build is finished, and that the files hold no path or user name of the machine that built them.

**Pairing and TLS, end to end on loopback.** `companion-server/tests/lan_api.rs` starts the real server and clients over real TLS on loopback:

- **Pinning:** a client pinned to a different key is refused and sends nothing.
- **Pairing:** the QR link carries what a client needs; a pairing secret works once and wrong guesses withdraw the offer; denied or unanswered approvals create no device; pairing survives a server restart with the same identity.
- **Requests:** malformed, oversized or unknown requests get structured errors; credentials in a query string are refused; refreshing rotates the credential and tolerates a lost response.
- **Streams:** a replayed drive arrives at no more than 20 Hz; a stream without a valid credential does not upgrade; revoking closes the stream and blocks reconnecting; the number of open streams is limited; shutdown closes open streams.

`maps.rs` covers map serving (see [security.md](security.md) for the boundaries these protect). `companion-service/tests/service.rs` repeats pairing through the service with an administrator's approval. Run: `cargo test -p companion-server -p companion-service`.

**Map build and service.** `companion-service/tests/map_build.rs` covers staged publication, replacing only matching older packages, progress, cancel, and refusal if source, module, game or profile differs from the build plan. A route sidecar, when present, moves first; the package follows and the manifest is published last. Some tests exercise a real child process. `map-build-core` and `scs-world` cover geometry collection and labelling, ferry curves and berth placement, and construction of a road graph from game data. Run the builder's unit tests with `cargo test -p map-build-core`.

**Navigation.** `map-route/tests/routing.rs` uses hand-built graphs. `companion-server/tests/navigation.rs` covers destination selection, route progress, missing routes, loading a graph by source map identity, and stretch indices. Kotlin covers guidance, the map overlay and spoken cues with `GuidanceTest`, `RouteOnMapTest` and `SpokenWordsTest`. Use [`map-check route-sim`](../tools/map-check/README.md#route-quality-check-route-sim) for a repeatable measurement on a real graph.

**Android.** `:core` covers protocol and link state, map storage and choice, local-only styles, guidance and the real Rust server on loopback (`RustServerTest`). `:app` also tests string-resource consistency and spoken phrases. There are no instrumented or Compose UI tests.

**Desktop.** Headless GPUI tests cover pages, pairing, map actions and the setup checklist. Plain-data tests cover the preview viewport, scene, style and frame building. Single-instance activation and tray command handling have unit tests; icon and menu appearance need a display.

## Fixtures

All committed fixtures are synthetic or small derived data. Never commit game archives, mod files, extracted maps, textures, or recordings made from them.

### Rust and Kotlin fixtures

Both suites read [`docs/protocol/fixtures/`](protocol/fixtures/). The Kotlin tests find it through the `cabpilot.fixtures` property in `core/build.gradle.kts`.

| Fixture | What it covers | Rust reader | Kotlin reader |
|---|---|---|---|
| `api-messages.json`, `discovery-records.json`, `pairing-links.json` | Wire, discovery and pairing cases, written by hand | `cabpilot-protocol` | `FixtureTests` |
| `server-certificate.json` | Public-key pin for a throwaway certificate; the private key was discarded | `companion-server` identity tests | `FixtureTests` |
| `mercator.json` | Projection and tile coordinates, generated by an independent Python implementation | `map-tiles/tests/mercator.rs` | `VectorMapTest` |
| `heading-convention.csv` | Forward heading from a real drive, comparing reported heading with displacement | `telemetry-replay/tests/heading_fixture.rs`, `companion-server/src/telemetry.rs` | `VectorMapTest` |
| `package.pmtiles` | Metadata, two tiles and small images emitted by the Rust writer; Rust compares the decoded contents, since compressed bytes can vary | `map-tiles/tests/pmtiles.rs` | `PmtilesArchiveTest` |

See [Extending the map](development.md#extending-the-map) for the fixture regeneration commands.

### Real map region

The one fixture that is not committed: [`local/fixtures/real-region`](development.md#building-the-real-map-region) is a part of the game's real map (a package for the tablet, its manifest, and a route graph clipped to the same box), about 17 km of real road from Calais to Rotterdam across three countries, with 169 stops and the cities and junctions between. It is game data, so each machine builds its own (the section says how) and `local/` is ignored by git. `crates/map-route/tests/real_region.rs` keeps it whole and skips itself when it is absent. `serve --real-map` drives a truck through it for the Android app, and the `e2e-android` skill (`.claude/skills/e2e-android/SKILL.md`) runs that end to end on an emulator.

### Other fixtures

| Location | What it is | Origin |
|---|---|---|
| `crates/scs-archive/tests/data/cityhash_vectors.txt` | Input and hash pairs, including inputs over 128 bytes | Sampled from the test vectors of an MIT-licensed project that used a C implementation of CityHash |
| `crates/scs-archive/tests/support/mod.rs` | Builder of in-memory HashFS and ZIP archives | Test code |
| `crates/companion-server/tests/support/` | Test server and client helpers | Test code |
| Sectors, descriptors, graphs, recordings in tests | Built in memory by the tests | Test code; `telemetry-replay synth` makes a deterministic drive |

Real recordings (`*.cabrec`), the contents of `local/`, built packages and graphs are git-ignored. Hash values in `cityhash.rs` were looked up in the real game archives once; the test needs no game file.

## Independent checks

These compared CabPilot's output with something that does not share its code. The first group lives in the repository as fixtures or tests; the second was done once with tools that are not in the repository (so it can be repeated only by rewriting them).

In the repository:

- Mercator cases computed by a separate Python implementation (`mercator.json`).
- CityHash64 against hashes stored in the game's own archives and against C-implementation vectors.
- Prefab descriptors and sectors built byte by byte in tests from the documented layout, with sizes worked out by hand.
- MVT line, polygon and point encodings against hand-worked bytes and the specification's own example.
- Rust and Kotlin readers of the same fixtures (they share no code).

Done once, tool not in the repository (as recorded in earlier evidence; not repeated for this document):

- An independent Python decoder checked layers, attributes and polygon rings and compared tile geometry with recorded drives; see [marker alignment](#marker-alignment-tolerance).
- The mDNS announcement was resolved by an independent implementation (Python `zeroconf`) and the pairing QR code decoded by OpenCV, both outside the repository.
- A loopback connection was checked independently with `curl --pinnedpubkey`.

## Marker alignment tolerance

Rule: for a recorded drive, at least 99 % of positions at 1 m/s or faster must be within 10 m of a drawn road or prefab line, or inside a prefab outline. The median distance to the nearest line must be at most 3 m. A 2+2 road can put the truck 6.6 m from the center line; 10 m accommodates the wider crossings with slack.

How it is run:

1. Desktop side, on real files: `map-check drive <game folder> <recording.cabrec> [--mod <archive>]...`. It prints the nearest-line distance (median, 90 %, 99 %, maximum) and the share within 3, 5, 10 and 20 m, first with road curves alone, then with prefab shapes added. The tool prints numbers and exits 0; the rule is applied by reading them.
2. Renderer side, on an emulator: the debug-only activity `VectorSpikeActivity` (in `app/src/debug`) reads a package and a `<name>.drive.csv` pushed to the app's external files folder, replays the drive and, in `verify` mode, asks MapLibre which road features it drew within 3 m and 10 m of the marker. It shows the renderer and the marker share one plane (no flip, offset or scale error); it is not a replacement for step 1. No converter from `.cabrec` to that CSV is in the repository (unverified).

Recorded results (2026-12-20, base game with DLC maps; not rerun):

| Drive | Median to nearest line | Within 10 m of a line or inside an area (desktop) | Renderer check (emulator) |
|---|---:|---:|---:|
| Düsseldorf area | About 2.2 m | 99.8 % | 99.7 % |
| Iceland | About 1.9 m | 99.8 % | 99.4 % |

On the Iceland drive, only 84.5 % were within 10 m of a line, but most of the other samples fell inside a depot or service area. About two remain unexplained. These checks show that the renderer and marker use the same plane and that both drives meet the desktop threshold. They do not establish accuracy for larger roundabouts, other road types, mod maps, or physical tablets, nor that the prefab outlines match the game's own map.
