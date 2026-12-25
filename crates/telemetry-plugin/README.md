# telemetry-plugin

The plugin the game loads, built as `cabpilot_telemetry.dll`. It copies the game's channels, configurations and gameplay events into the shared region of [telemetry-ipc](../telemetry-ipc/README.md), and presses the buttons a companion asks for through the SDK's input API. It does nothing else in the game process. It depends only on `scs-sdk-sys` and `telemetry-ipc`.

| Module | What |
|---|---|
| `plugin` | The FFI shell: entry points, callback registration and publishing |
| `collector` | Assembles one coherent frame from the callbacks |
| `tables` | Which SDK channel fills which place in the frame |
| `details` | The configurations and gameplay events |
| `input` | The input device: entry points and the events of its buttons |

```sh
cargo build -p telemetry-plugin --release     # target/release/cabpilot_telemetry.dll
cargo test -p telemetry-plugin                # a fake host plays the game's part (Windows)
```

The desktop app [installs it](../companion-service/README.md#plugin-installer). What happens to a value next is in [Telemetry](../../docs/telemetry.md).

## Plugin entry points and FFI rules

`crates/telemetry-plugin` builds `cabpilot_telemetry.dll` (`cdylib` named `cabpilot_telemetry`, plus an `rlib` for tests). The plugin code is Windows only; the shipped build is x64 (the installer targets `bin/win_x64`). The Linux package ships the same DLL, built with MinGW, for the game under Proton. Rust's standard library imports `bcryptprimitives.dll`, which Wine 8.0 does not have, so the plugin does not load there. It loads under Proton 11. ASSUMPTION: Proton 9 and 10 have it too.

| Rule | Detail |
|---|---|
| Exports | `scs_telemetry_init`, `scs_telemetry_shutdown`, `scs_input_init` and `scs_input_shutdown`, `extern "system"`, `#[unsafe(no_mangle)]`. |
| No panic across FFI | Every export and every callback runs inside `guarded`, a `catch_unwind` wrapper. A panic becomes `SCS_RESULT_GENERIC_ERROR` (init), a no-op (telemetry callbacks) or `SCS_RESULT_NOT_FOUND` (input events, where any other error would disconnect the device). The workspace sets no `panic = "abort"`, which would defeat it. |
| Version check | Telemetry API major version must be 1, otherwise `SCS_RESULT_UNSUPPORTED`. Null parameters or a missing registration function give `SCS_RESULT_INVALID_PARAMETER`. |
| Repeated init | Init calls `shutdown()` first, because the game may initialize again without unloading the DLL. |
| What goes back to the game | Log lines, and presses of the buttons in `Button`, a fixed list, as events of the SDK's input API. Nothing else is written to the game. |
| Context pointers | The callback context carries a small channel number, never a pointer. |
| Unsafe | Confined to the SDK calls and value decoding in `plugin.rs`, the device and its callbacks in `input.rs`, the bindings in `scs-sdk-sys` and the mapping and region code in `telemetry-ipc`; each block carries a `SAFETY` comment. `unsafe_op_in_unsafe_fn` is denied workspace-wide. |
| Work in the game process | Copy a value, set a bit, publish one frame. No I/O, no network, no waiting on the companion, no cross-process lock. The only lock is a process-local mutex around the plugin's own state; a poisoned lock is recovered. ASSUMPTION: the game calls the plugin from one thread, so that mutex is never contended. |

### Init sequence

1. Create the named mapping (`Local\CabPilot.Telemetry.v1`); on failure log an error and return `SCS_RESULT_GENERIC_ERROR`. Under Wine the mapping is also a file for Linux programs ([Wine and Linux](../telemetry-ipc/README.md#the-shared-region)); without it, log a warning and go on.
2. Register the 138 channels ([Registered channels](#registered-channels)). A refused channel is logged as a warning and left out of the capabilities; the plugin still starts.
3. Create the writer with a new `generation` (nanoseconds since the Unix epoch) and the capability bitmask.
4. Register the events `frame_start`, `frame_end`, `paused` and `started`. A failure here is fatal: the plugin drops its state and returns `SCS_RESULT_GENERIC_ERROR`.
5. Register the `configuration` and `gameplay` events. A failure is only logged; the channels work without them.
6. Write two lines to the game log: `[CabPilot] session <generation as 16 hex digits>` and `[CabPilot] telemetry plugin ready (N of 138 channels)`. The session line ties the game log to this publisher; the desktop uses it for map identity ([navigation.md](../../docs/navigation.md), [map-pipeline.md](../../docs/map-pipeline.md)).

Per frame: `frame_start` records render, simulation and paused-simulation time; channel callbacks update the collector; `frame_end` publishes one frame. `started` sets the game state to driving, `paused` to paused. Shutdown publishes one final frame with nothing valid and state unknown, so a connected reader shows "no data" at once.

Game kind comes from the game id: `eut2` is ETS2, `ats` is ATS, anything else unknown.

## Button box

`scs_input_init` creates the [input region](../telemetry-ipc/README.md#the-input-region) and registers one device, `cabpilot`, with a boolean input per `Button`. Its type is *semantical*: an input works the game's mix of the same name, so the player binds nothing. The SDK supports this only for the mixes that `controls.sii` marks `semantical.<name>?0`; every mix in the list is there in game version 1.62 of both games. Three mixes are left out on purpose, because the game counts them as assigned as soon as a device has them, and then works differently for the player's own keys too. Its help on the controls says so: with `engineelect` the electrics must be on before the engine starts, with `wipersback` the wipers no longer go off after the fastest speed, and with `slideaxleman` trailer axles no longer slide by themselves. The input and telemetry APIs start and stop independently, in either order, and a failure of one leaves the other working.

Each frame the game asks for events until there are none. The answer comes from the region: at most one change per button and frame. When the game stops the device or the companion goes quiet, everything held is let go.

The SDK reports no state back through this API. Whether a light is on comes from the telemetry channels, for the functions that have one.

## Registered channels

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
| `truck.odometer` | float | `odometer_km` | km (the game's own figure, see [Verified on the real game, and what is open](../../docs/telemetry.md#verified-on-the-real-game-and-what-is-open)) |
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

Of these the desktop app reads `mandatory.break`, `game.time`, the fuel's average consumption and the AdBlue amount, warning and consumption, the parking brake and the air, oil, water temperature and battery warnings, the water temperature, the blinkers, the hazard lights and the high beam, the engine brake and the retarder, the wear of the truck's parts and of the coupled trailers, and the cargo damage; from the truck's configuration its id, `fuel.warning.factor` and `adblue.capacity`; from the cargo job's configuration the cargo's name and mass, the places' names, the pay, the planned distance, the delivery time and whether the cargo is loaded; and of the gameplay events the last fine, toll and delivery of each kind.

Not collected, on purpose: physics (velocities, accelerations, cabin and head offsets, hook and camera positions) and wheel data (`*.wheel.*` channels, wheel attributes and the `substances` configuration).
