# Telemetry

How a value gets from the game to a tablet: the in-game plugin, the shared-memory region, the desktop reader and normalizer, the wire model, recordings, and the plugin installer. Overall picture: [architecture.md](architecture.md). Wire contract: [protocol/lan-api-v1.md](protocol/lan-api-v1.md).

## 1. SDK and licensing

| Fact | Value | Source |
|---|---|---|
| SDK | SCS Telemetry SDK 1.17, telemetry API 1.01 (the bindings use the 1.00 init structure, which 1.01 shares). The plugin accepts any telemetry API version with major 1 and records the negotiated version in each frame. | `crates/scs-sdk-sys/src/lib.rs`, [licenses/README.md](licenses/README.md) |
| SDK license | MIT, Copyright (C) 2016 SCS Software | `crates/scs-sdk-sys/SDK_LICENSE.txt` |
| Bindings | Hand-transcribed subset in `scs-sdk-sys`: init parameters, events, channel registration, `scs_value_t`, the channel and configuration names in use. No bindgen, no libclang. | crate |
| Crate license | `GPL-3.0-or-later AND MIT`; the SDK notice must stay with files derived from the headers | `Cargo.toml` |
| Layout safety | Tests assert the sizes and offsets the SDK headers check with `scs_check_size` (64-bit column) | `scs-sdk-sys` tests |

The SDK files themselves are not in the repository. Re-check the transcribed layouts whenever the SDK is updated; the layout tests are the safety net. Open: whether a GPL plugin loaded by a closed-source host needs a license exception is undecided ([architecture.md](architecture.md), License).

## 2. Plugin entry points and FFI rules

`crates/telemetry-plugin` builds `cabpilot_telemetry.dll` (`cdylib` named `cabpilot_telemetry`, plus an `rlib` for tests). The plugin code is Windows only; the shipped build is x64 (the installer targets `bin/win_x64`).

| Rule | Detail |
|---|---|
| Exports | `scs_telemetry_init` and `scs_telemetry_shutdown`, `extern "system"`, `#[unsafe(no_mangle)]`. The export table of the release DLL contained exactly these two when last inspected (not re-checked for this document). |
| No panic across FFI | Every export and every callback runs inside `guarded`, a `catch_unwind` wrapper. A panic becomes `SCS_RESULT_GENERIC_ERROR` (init) or a no-op (callbacks). The workspace sets no `panic = "abort"`, which would defeat it. |
| Version check | Telemetry API major version must be 1, otherwise `SCS_RESULT_UNSUPPORTED`. Null parameters or a missing registration function give `SCS_RESULT_INVALID_PARAMETER`. |
| Repeated init | Init calls `shutdown()` first, because the game may initialize again without unloading the DLL. |
| No game writes | The plugin only reads channel values. It sends nothing back to the game except log lines. |
| Context pointers | The callback context carries a small channel number, never a pointer. |
| Unsafe | Confined to the SDK calls and value decoding in `plugin.rs`, the bindings in `scs-sdk-sys` and the mapping and region code in `telemetry-ipc`; each block carries a `SAFETY` comment. `unsafe_op_in_unsafe_fn` is denied workspace-wide. |
| Work in the game process | Copy a value, set a bit, publish one frame. No I/O, no network, no waiting on the companion, no cross-process lock. The only lock is a process-local mutex around the plugin's own state; a poisoned lock is recovered. ASSUMPTION: the game calls the plugin from one thread, so that mutex is never contended. |

### Init sequence

1. Create the named mapping (`Local\CabPilot.Telemetry.v1`); on failure log an error and return `SCS_RESULT_GENERIC_ERROR`.
2. Register the 138 channels (section 3). A refused channel is logged as a warning and left out of the capabilities; the plugin still starts.
3. Create the writer with a new `generation` (nanoseconds since the Unix epoch) and the capability bitmask.
4. Register the events `frame_start`, `frame_end`, `paused` and `started`. A failure here is fatal: the plugin drops its state and returns `SCS_RESULT_GENERIC_ERROR`.
5. Register the `configuration` and `gameplay` events. A failure is only logged; the channels work without them.
6. Write two lines to the game log: `[CabPilot] session <generation as 16 hex digits>` and `[CabPilot] telemetry plugin ready (N of 138 channels)`. The session line ties the game log to this publisher; the desktop uses it for map identity ([navigation.md](navigation.md), [map-pipeline.md](map-pipeline.md)).

Per frame: `frame_start` records render, simulation and paused-simulation time; channel callbacks update the collector; `frame_end` publishes one frame. `started` sets the game state to driving, `paused` to paused. Shutdown publishes one final frame with nothing valid and state unknown, so a connected reader shows "no data" at once.

Game kind comes from the game id: `eut2` is ETS2, `ats` is ATS, anything else unknown.

## 3. Registered channels

All channels are registered with the flag `no_value` only (not `each_frame`), and with index `SCS_U32_NIL` except the indexed `truck.hshifter.select`. With `no_value` the game calls back with a null value when a channel is unavailable, and the plugin clears the channel's valid bit. ASSUMPTION (SDK documentation, not re-read for this document): without `each_frame` the game calls back on change only, which is why the collector keeps the last value.

| SDK channel | SDK type | Frame field | Unit |
|---|---|---|---|
| `truck.world.placement` | dplacement | `position_x/y/z`, `heading_turns`, `pitch_turns`, `roll_turns` | meters; turns |
| `truck.speed` | float | `speed_mps` | m/s, negative in reverse |
| `truck.engine.rpm` | float | `engine_rpm` | rpm |
| `truck.engine.gear` | s32 | `engine_gear` | greater than 0 forward, 0 neutral, less than 0 reverse |
| `truck.effective.steering` | float | `steering` | -1 (left) to 1 (right) |
| `truck.effective.throttle` | float | `throttle` | fraction (range per SDK, not checked here) |
| `truck.effective.brake` | float | `brake` | fraction (as above) |
| `truck.effective.clutch` | float | `clutch` | fraction (as above) |
| `truck.cruise_control` | float | `cruise_control_mps` | m/s, 0 when off |
| `truck.fuel.amount` | float | `fuel_liters` | liters |
| `truck.odometer` | float | `odometer_km` | km (the game's own figure, see section 11) |
| `truck.navigation.distance` | float | `nav_distance_m` | meters, 0 with no route |
| `truck.navigation.time` | float | `nav_time_s` | seconds, 0 with no route |
| `truck.navigation.speed.limit` | float | `nav_speed_limit_mps` | m/s |
| `truck.fuel.warning` | bool | bit 0 of `flags` | lit or not |
| `truck.fuel.range` | float | `fuel_range_km` | km, the game's estimate |
| `rest.stop` | s32 | `rest_stop_minutes` | in-game minutes until the driver has to rest |

`rest.stop` is the time to the next rest (sleep). `mandatory.break`, the time to the next mandatory break, is a separate channel; it has no column here because it is kept in `channels` (see below). The SDK leaves open what `rest.stop` sends with fatigue simulation turned off, and after the time is up. ASSUMPTION until seen in the game: zero or less means the rest is due.

The tank size comes from the `truck` configuration event (`fuel.capacity`, float, liters) and goes to `fuel_capacity_liters`. A configuration without it, or a value that is not positive and finite, marks it absent.

Job places come from the `job` configuration event: `destination.city.id`, `destination.company.id`, `source.city.id`, `source.company.id` (strings, at most 64 bytes each, at most 64 attributes read). Each id is packed into the game's name token (base 38, first character in the lowest digit, alphabet `0-9a-z_`, at most 12 characters); an id that does not fit becomes 0, meaning "no place". The same packing as `scs_map::string_to_token`, duplicated because the plugin must not depend on the map crates.

A value is accepted only if it has the type the channel expects and is finite. Otherwise the channel is marked absent, never stored as a plausible zero.

The table above is what has a field of its own in the frame. The plugin also collects, so that later features need only a newer desktop app:

| What | Where in the region | Source of truth |
|---|---|---|
| Time (`game.time`, `local.scale`, `multiplayer.time.offset`), `mandatory.break`, cargo damage, bus satisfaction | frame, `channels` | `channels.rs`, `tables.rs` |
| Inputs, displayed gear, H-shifter, brakes, fluids and their warnings, AdBlue, battery, engine state, blinkers, lights, wipers, differential lock, lift axles, wear, average consumption | frame, `channels` | `channels.rs`, `tables.rs` |
| Up to 10 trailers: connected, cargo damage, wear, placement (`trailer.0.` to `trailer.9.`) | frame, `trailers` | `channels.rs`, `tables.rs` |
| Truck, trailer, job, car job, bus job, H-shifter and controls configurations | details | `details.rs` of both crates |
| Gameplay events (delivered, cancelled, fined, tollgate, ferry, train), the last of each kind | details | `details.rs` of both crates |

Of these the desktop app reads `mandatory.break`, `game.time`, the fuel's average consumption and the AdBlue amount, warning and consumption, the parking brake and the air, oil, water temperature and battery warnings, the wear of the truck's parts and of the coupled trailers, and the cargo damage; from the truck's configuration its id, `fuel.warning.factor` and `adblue.capacity`; from the cargo job's configuration the cargo's name and mass, the places' names, the pay, the planned distance, the delivery time and whether the cargo is loaded; and of the gameplay events the last fine, toll and delivery of each kind.

Not collected, on purpose: physics (velocities, accelerations, cabin and head offsets, hook and camera positions) and wheel data (`*.wheel.*` channels, wheel attributes and the `substances` configuration).

## 4. Shared-memory IPC (`crates/telemetry-ipc`)

**Region**: 8 header words, a 132-word payload (the frame), then the details block with a seqlock word of its own (`REGION_SIZE`). Every shared word is an `AtomicU64`, so concurrent access from two processes has no data race. No pointers, no Rust-owned types, no padding.

| Word | Header field | Content |
|---|---|---|
| 0 | `magic` | ASCII `CABPILOT` (little endian); written last on init (release), zeroed first on re-init |
| 1 | `layout` | major in bits 48 to 63, minor in bits 32 to 47, byte size in bits 0 to 31; currently 1.0 |
| 2 | `generation` | Changes whenever a publisher (re)initializes the region |
| 3 | `seqlock` | Counter, odd while a publish is in progress |
| 4 | `frame_sequence` | Frames published since initialization |
| 5 | `heartbeat_ms` | Publisher wall clock at the last publish; diagnostics only |
| 6 | `capabilities` | Channel groups registered successfully (same bits as `valid`) |
| 7 | `payload` | payload byte offset in the high 32 bits, word count in the low 32 bits (64 and 132); a reader refuses any other value |

**Payload**: `TelemetryFrame`, `repr(C)`, 1056 bytes, padding-free, SDK units. Offsets are pinned by a test.

| Offset | Field | Offset | Field |
|---|---|---|---|
| 0 | `valid` u64 (bitmask) | 92 | `speed_mps` f32 |
| 8 | `flags` u64 (bit 0: low fuel) | 96 | `engine_rpm` f32 |
| 16 | `game_state` u32 | 100 | `engine_gear` i32 |
| 20 | `game_kind` u32 | 104 | `steering`, `throttle`, `brake`, `clutch` f32 |
| 24 | `game_version` u32 | 120 | `cruise_control_mps` f32 |
| 28 | `telemetry_version` u32 | 124 | `fuel_liters` f32 |
| 32 | `render_time_us` u64 | 128 | `odometer_km` f32 |
| 40 | `simulation_time_us` u64 | 132 | `nav_distance_m` f32 |
| 48 | `paused_simulation_time_us` u64 | 136 | `nav_time_s` f32 |
| 56 | `position_x/y/z` f64 | 140 | `nav_speed_limit_mps` f32 |
| 80 | `heading_turns`, `pitch_turns`, `roll_turns` f32 | 144 | `job[4]` u64 tokens: destination city, destination company, source city, source company |
| 176 | `fuel_capacity_liters` f32 | 180 | `fuel_range_km` f32 |
| 184 | `rest_stop_minutes` i32 | 188 | reserved u32, zero |
| 192 | `channels`: three presence words, the boolean bits, 32 f32 slots, 16 u32 slots | 416 | `trailers[10]`, 64 bytes each |

`valid` bits: 0 pose, 1 speed, 2 rpm, 3 gear, 4 steering, 5 throttle, 6 brake, 7 clutch, 8 cruise control, 9 fuel, 10 odometer, 11 nav distance, 12 nav time, 13 nav speed limit, 14 job, 15 fuel capacity, 16 fuel range, 17 fuel warning (the `flags` bit), 18 rest stop. A clear bit means "absent": the numeric field must be ignored. `game_state`: 0 unknown, 1 driving, 2 paused. `game_kind`: 0 unknown, 1 ETS2, 2 ATS. `game_version` and `telemetry_version` use the SDK's `SCS_MAKE_VERSION` layout.

**Seqlock protocol**:

- The single writer makes the counter odd, stores the payload words, `frame_sequence` and `heartbeat_ms`, then makes the counter even again with release ordering. It never waits for a reader.
- A reader loads the counter (acquire), copies the payload, and accepts the copy only if the counter was even and is unchanged afterwards. It tries up to 128 times per `read`; if it still loses the race it returns `None` and tries again on its next poll. The game is never blocked.
- `read` also returns `None` when the magic is wrong (publisher restarting) or `frame_sequence` is 0 (nothing published yet).
- The latest frame only: shared memory holds no history. A reader that polls slower than the publisher skips frames; that is by design.

**Compatibility**: `FrameReader::open` requires the magic, major version 1, a byte size of at least the whole region, and the exact payload description. A different payload size is refused (`UnsupportedPayload`) whatever the minor version says. The mapping name carries a version (`...Telemetry.v1`); a plugin and a desktop app of different versions do not see each other.

**Restart and generation**: on (re)initialization the writer zeroes the magic, rewrites the header with a new `generation`, zeroes the payload, then sets the magic. A reader that sees a different generation treats it as a new session. If the companion still holds the mapping when the game restarts, the new plugin opens the same object (`created == false`) and re-initializes it. The generation is also the session id on the wire (16 hex digits) and the value written to the game log.

**Heartbeat**: `heartbeat_ms` is for diagnostics. Staleness is decided by the reader from the arrival of new `frame_sequence` values on its own clock (section 8). The game's timestamps are never trusted for liveness.

**Windows mapping** (`mapping.rs`): a named file mapping in the `Local\` namespace (the user's session, where the game and the companion both run), name `Local\CabPilot.Telemetry.v1` (`DEFAULT_MAPPING_NAME`).

| Party | Access |
|---|---|
| Plugin | Creates the mapping `PAGE_READWRITE` and maps it with all access. It is the only writer. |
| Companion and tools | `OpenFileMappingW` with `FILE_MAP_READ` and map read-only, so the OS, not just convention, stops a reader from altering what the game publishes. A reader that cannot open the mapping retries (every second in the desktop). |
| Security | Default security descriptor (the creating user, administrators and the system). Game and companion are assumed to run as the same user. Mixed elevation (one elevated, one not) is untested. |

Tests: a 1-writer, 3-reader stress test (200,000 publishes) proves no torn read and a monotonic sequence; layout tests pin every offset; named-mapping tests cover read-only open, re-initialization by a second publisher and validation of a never-initialized region.

## 5. Reader and normalizer (`crates/companion-server/src/telemetry.rs`)

| Piece | Behavior |
|---|---|
| `spawn_source` | A plain thread, `telemetry-source`. Polls every 50 ms (20 Hz). While not attached, retries opening the mapping once per second. Stops when its handle is dropped. |
| `Tracker` | Decides per poll what to publish. A frame is new if its generation or sequence differs from the last one; repeats are ignored. A new generation is a new session. After more than `STALE_AFTER_MS` (1,000 ms) without a new frame it publishes the last state once with status `stale`, keeping the old sequence and position, and publishes again when frames resume. |
| `snapshot_from_frame` | The one normalizer: SDK units to the wire contract, absent channels to `null`, negative zero to zero, non-finite numbers to `null`. |
| `TelemetryHub` | A `tokio::sync::watch` holder of the newest `Arc<TelemetrySnapshot>`. Always holds one (initially `disconnected`). Readers see the latest value, never a backlog. |

The plugin publishes at the game's frame rate (about 60 per second, measured); the reader decimates to 20 Hz, and each WebSocket sends at most 20 snapshots per second. Downstream stages (map identity, route) wrap the same snapshot; see [architecture.md](architecture.md), section 3.

## 6. Normalized data model

`TelemetrySnapshot` (`crates/cabpilot-protocol/src/messages.rs`, JSON camelCase): `schemaVersion`, `sessionId`, `sequence`, `timestampMs` (server wall clock, never for staleness), `gameStatus`, `game`, optional `sourceMapId` and `profile` (added by the identity stage), `vehicle`, `position`, `navigation`, optional `gameTimeMinutes` (the game's clock in game minutes), `job`, `route`, `damage` and `events`.

| Group | Fields | Notes |
|---|---|---|
| `vehicle` | `electric`, `speedMps`, `engineRpm`, `gear`, `fuelLiters`, `fuelCapacityLiters`, `fuelRangeKm`, `fuelWarning`, `fuelConsumptionLitersPerKm`, `fuelWarningFactor`, `adblueLiters`, `adblueCapacityLiters`, `adblueWarning`, `adblueConsumptionLitersPerKm`, `parkingBrake`, `airPressureWarning`, `airPressureEmergency`, `oilPressureWarning`, `waterTemperatureWarning`, `batteryVoltageWarning`, `restStopMinutes`, `mandatoryBreakMinutes`, `odometerKm`, `steering`, `throttle`, `brake`, `clutch`, `cruiseControlMps` | Each `null` when its channel is absent. `fuelWarningFactor` (the share of the tank below which the game warns) and `adblueCapacityLiters` come from the truck's configuration and are `null` when it does not give a usable value. `electric` says whether the truck's id is one of the game's electric trucks (`vehicle.daf.xf_electric`, `vehicle.renault.etech_t`, `vehicle.scania.s_2024e`: the ones whose engine definition has `type: electric`), because the SDK has no channel for it (`truck.electric.enabled` is the ignition); an electric truck of a mod reads `false`. For an electric truck the game sends its battery through the fuel channels, so the `fuel` figures are kWh and kWh per km where their names say liters (seen in the game: 624 for the Scania with its 624 kWh battery) |
| `position` | `x`, `y`, `z` meters; `headingRad`, `pitchRad`, `rollRad` radians | `null` when the game gives no pose (menus). Heading in `[0, 2pi)`. |
| `navigation` | `remainingDistanceM`, `remainingTimeS`, `speedLimitMps` | The game's own figures; `null` without a route. The SDK does not expose the in-game route line. |
| `damage` | `engine`, `transmission`, `cabin`, `chassis`, `wheels`, `trailer`, `cargo` | Shares from 0 (whole) to 1. `trailer` is the worst body, chassis or wheel wear of any coupled trailer. A part is `null` when the game does not tell of it, and `damage` is absent when it tells of none |
| `events` | a list of `{sequence, kind, amount?, offence?, earnedXp?}` | The last of each kind since the game started, oldest first; absent when there is none. `kind` is `fined`, `tollgate_paid` or `job_delivered` (cargo, car and bus jobs); `amount` is in the game's currency (euros in ETS2, US dollars in ATS); `offence` is the game's id. A receiver tells a new one by a `sequence` greater than any it has seen in that `sessionId` |
| `job` | `destinationCity`, `destinationCompany`, `sourceCity`, `sourceCompany`, `deliveryTimeMinutes`, `cargoLoaded`, `cargo`, `cargoMassKg`, `income`, `plannedDistanceKm`, `destinationCityName`, `destinationCompanyName`, `sourceCityName`, `sourceCompanyName` | `cargo` and the `...Name` fields are in the game's language; `income` is in the game's currency. The four places are the game's ids (for example `lyon`), decoded from tokens. Absent while the game has not sent its configuration; present and empty when there is no job. `deliveryTimeMinutes` is on the same clock as `gameTimeMinutes`; absent for a job with no deadline. |
| `route`, `sourceMapId`, `profile` | | Added downstream; see [navigation.md](navigation.md) |

Rules: SI units everywhere (the UI converts to km/h or mph); absent is `null`, never `0`; a stopped engine is not a disconnected game; clients ignore unknown fields. Pitch and roll are converted from turns to radians by multiplying by 2 pi, without wrapping.

## 7. Heading and axis convention

This rule is fixed by a recorded drive and a shared fixture. It must not be re-derived on either side.

- World space: X east, Y up, Z south, meters.
- SDK heading is in turns, `0..1`, measured counterclockwise from north seen from above: 0 north, 0.25 west, 0.5 south, 0.75 east. Pitch is `-0.25..0.25` (positive up), roll `-0.5..0.5`.
- IPC stores the raw SDK value (`heading_turns`). The normalizer converts once: `headingRad = (turns * 2 pi) mod 2 pi`, same direction, new unit.
- Direction of travel in world axes: `(east, south) = (-sin(h), -cos(h))`. Kotlin turns it into a compass bearing (clockwise from north) in `Display.compassBearingDegrees` and passes it to MapLibre.

The [shared heading fixture](protocol/fixtures/heading-convention.csv) checks the convention in Rust and Kotlin. It contains samples of forward motion; see [test coverage](testing.md#rust-and-kotlin-fixtures) for what is still missing.

## 8. Link states: stale, paused, disconnected

| `gameStatus` | Meaning | Produced when |
|---|---|---|
| `disconnected` | No plugin seen | Before the first frame of a publisher was read by this desktop process (session id `none`) |
| `unknown` | Frames arrive but the game has not said driving or paused | State 0 in the frame; also the final cleared frame a plugin publishes on shutdown |
| `driving` | Frames arrive, player driving | `started` event seen |
| `paused` | Frames arrive, game paused or in a menu | `paused` event seen. The plugin keeps publishing; position stays fixed and the sequence keeps counting. |
| `stale` | The plugin link went quiet | No new frame for more than 1,000 ms on the desktop's clock. The last state is repeated once with this status. |

- Absent channels are `null` in every state; a paused game is never reported as disconnected, and a pause freeze is a different condition from an IPC failure.
- On the tablet the same threshold applies on the tablet's own monotonic clock (`TelemetryTracker`, 1,000 ms): the last real values stay on screen, marked stale; the truck is never extrapolated.
- `AdminStatus` (desktop UI) collapses these to `Disconnected`, `Stale` or `Connected`; `unknown`, `paused` and `driving` all show as connected.
- While the status is `stale` the reader closes its handle and opens the mapping again every second. A game that is only quiet still holds the mapping, so the status stays `stale`; after the game exits nothing else holds it, the open fails and the status returns to `disconnected`. ASSUMPTION: tested with an in-memory region, not yet with the real mapping and game.
- If the mapping does not exist yet (game not started, or plugin not installed), the desktop keeps retrying every second and reports `disconnected`.

## 9. Plugin installer (`crates/companion-service/src/plugin_install.rs`)

The desktop app ships `cabpilot_telemetry.dll` beside its own executable (`scripts/build-desktop.ps1` puts it there; the name must not change). The app never downloads a plugin. The Overview page shows the state and a button; nothing is written until the administrator presses it.

**State** (read only; a look at the disk is reused for 3 seconds):

| State | Meaning |
|---|---|
| Unknown | Not looked at yet |
| Bundle missing | The DLL beside the app is missing (reinstall CabPilot) |
| Game not found | No ETS2 folder found |
| Not installed | The game's `plugins` folder has no CabPilot plugin |
| Outdated | A file with the plugin's name exists but its SHA-256 differs from the shipped one (an older build or a damaged file) |
| Current | Same SHA-256 as the shipped plugin |

**Finding the game** (no registry access): the folder chosen in Settings, or the Steam folders under `%ProgramFiles(x86)%` and `%ProgramFiles%` and every library listed in `libraryfolders.vdf`. A folder counts only if it contains `bin/win_x64/eurotrucks2.exe` and `base.scs`. Target: `<game>/bin/win_x64/plugins/cabpilot_telemetry.dll`. ETS2 only.

**Install or update** (the same action repairs an outdated or damaged file):

1. Refuse if the game connection is not `disconnected` (see section 8). Windows also refuses if the game holds the file open (sharing violation).
2. Copy the bundled file to `cabpilot_telemetry.dll.new` and compare SHA-256; on mismatch delete the copy and stop.
3. Rename an existing plugin to `cabpilot_telemetry.dll.bak`, rename the `.new` file into place, and compare SHA-256 again.
4. Only after that check passes delete the `.bak`. A failed step puts the old plugin back and removes the staged file. A successful install leaves nothing but the plugin in the folder.

Plugin files are capped at 16 MiB when hashed and must be regular files (symlinks are not followed). Errors name the folder and what to do (close the game, or copy the file by hand when the folder needs administrator rights).

**What it never touches**: any other file in the `plugins` folder (other vendors' telemetry plugins coexist, since the game calls all plugins), the game archives, saves, the mod load order, the registry. There is no uninstall button; removing the plugin means deleting the file by hand. ASSUMPTION: the game may ask the user to confirm a plugin the first time it loads; this has not been observed or documented here.

Tests: the states, an install that is re-checked and leaves no backup, refusal while the game runs or the bundle is missing, rollback after a failed swap, a file held open with no sharing, discovery through Steam libraries without a game log, and the Overview card in a headless window. The install button itself has not been tried on a real game folder.

## 10. Recordings and replay (`tools/telemetry-replay`)

The recorder polls the shared-memory link read-only. The region holds only the newest frame, so the recorder can miss frames and counts the gaps. The replay publishes into the same kind of mapping, which lets the service and Android app receive telemetry without the game. `map-check drive` and `map-check route` also read recordings directly.

See the [.cabrec specification](protocol/recording-format.md) and [telemetry-replay commands](development.md#telemetry-replay).

## 11. Verified on the real game, and what is open

Verified on the real game (ETS2 on Windows, other vendors' telemetry plugins loaded at the same time):

- The game loads `cabpilot_telemetry.dll`; the log shows `telemetry plugin ready (14 of 14 channels)`.
- Before a truck exists, frames carry state unknown and every channel absent; absent channels are not shown as zero. After a profile loads, state becomes driving with speed, RPM, gear, position and heading. In the pause menu state becomes paused, the pose stays fixed and the sequence keeps counting.
- Publish rate is the game's frame rate: about 60 per second (7,189 frames published in a 120 s drive).
- One 120 s recorded drive (6,506 frames recorded, 54.2 per second, 683 isolated single-frame drops by a debug-build recorder, 1,285 paused frames): all 14 channels carried values; navigation distance and time were 0 throughout (no route active); the speed limit ranged 0 to 13.9 m/s.
- The heading convention held on real motion (section 7). Speed is meters per second and positions are meters: distance traveled divided by speed times elapsed time had a median of 1.0003 (5th percentile 0.972). Pitch ranged -0.013 to 0.005 turns and roll -0.004 to 0.006, both small and in turns.
- The game's odometer does not match driven distance: it rose 2.95 km while positions and integrated speed give about 1.0 to 1.1 km (in other observations 2.7 to 3 times larger). The cause is unverified. Treat `odometerKm` as the game's own displayed number; do not derive distance from it.
- `speed` can read `-0.0`; the normalizer maps negative zero to zero.
- The live match of the game log session line with the IPC generation worked on a modded profile (map identity), see [map-pipeline.md](map-pipeline.md).

The measured publish rate describes the game session; it does not establish the plugin's effect on frame time.
