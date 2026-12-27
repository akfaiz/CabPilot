# Telemetry

How a value gets from the game to an Android device. Overall picture: [architecture.md](architecture.md). Wire contract: [protocol/lan-api-v1.md](protocol/lan-api-v1.md).

| Step | Documented in |
|---|---|
| The SDK bindings and their license | [scs-sdk-sys](../crates/scs-sdk-sys/README.md) |
| The plugin in the game: entry points and channels | [telemetry-plugin](../crates/telemetry-plugin/README.md) |
| The shared-memory region | [telemetry-ipc](../crates/telemetry-ipc/README.md) |
| The desktop reader, the wire model, the heading rule and the link states | this page |
| Installing the plugin into the game | [companion-service](../crates/companion-service/README.md#plugin-installer) |
| The way back: pressing the game's buttons | [LAN API](protocol/lan-api-v1.md#53-buttons-of-the-game), [the plugin](../crates/telemetry-plugin/README.md#button-box), [the rules](security.md#the-button-box) |
| Recording and replaying | [telemetry-replay](../tools/telemetry-replay/README.md) |

## Reader and normalizer (`crates/companion-server/src/telemetry.rs`)

| Piece | Behavior |
|---|---|
| `spawn_source` | A plain thread, `telemetry-source`. Polls every 50 ms (20 Hz). While not attached, retries opening the mapping once per second. Stops when its handle is dropped. |
| `Tracker` | Decides per poll what to publish. A frame is new if its generation or sequence differs from the last one; repeats are ignored. A new generation is a new session. After more than `STALE_AFTER_MS` (1,000 ms) without a new frame it publishes the last state once with status `stale`, keeping the old sequence and position, and publishes again when frames resume. |
| `snapshot_from_frame` | The one normalizer: SDK units to the wire contract, absent channels to `null`, negative zero to zero, non-finite numbers to `null`. |
| `TelemetryHub` | A `tokio::sync::watch` holder of the newest `Arc<TelemetrySnapshot>`. Always holds one (initially `disconnected`). Readers see the latest value, never a backlog. |

The plugin publishes at the game's frame rate (about 60 per second, measured); the reader decimates to 20 Hz, and each WebSocket sends at most 20 snapshots per second. Downstream stages (map identity, route) wrap the same snapshot; see [architecture.md](architecture.md), section 3.

## Normalized data model

`TelemetrySnapshot` (`crates/cabpilot-protocol/src/messages.rs`, JSON camelCase): `schemaVersion`, `sessionId`, `sequence`, `timestampMs` (server wall clock, never for staleness), `gameStatus`, `game`, optional `sourceMapId` and `profile` (added by the identity stage), `vehicle`, `position`, `navigation`, optional `gameTimeMinutes` (the game's clock in game minutes), `job`, `passengerSatisfaction`, `route`, `guidance`, `tripWarnings`, `damage` and `events`.

| Group | Fields | Notes |
|---|---|---|
| `vehicle` | `electric`, `speedMps`, `engineRpm`, `gear`, `fuelLiters`, `fuelCapacityLiters`, `fuelRangeKm`, `fuelWarning`, `fuelConsumptionLitersPerKm`, `fuelWarningFactor`, `adblueLiters`, `adblueCapacityLiters`, `adblueWarning`, `adblueConsumptionLitersPerKm`, `parkingBrake`, `airPressureWarning`, `airPressureEmergency`, `oilPressureWarning`, `waterTemperatureWarning`, `batteryVoltageWarning`, `waterTemperatureC`, `waterTemperatureWarningC`, `airPressureKpa`, `airPressureWarningKpa`, `oilPressureKpa`, `oilPressureWarningKpa`, `batteryVolts`, `batteryWarningVolts`, `leftBlinker`, `rightBlinker`, `hazardLights`, `leftBlinkerLit`, `rightBlinkerLit`, `highBeam`, `parkingLights`, `lowBeam`, `beacon`, `differentialLock`, `liftAxleIndicator`, `liftAxle`, `trailerLiftAxle`, `trailerConnected`, `engineOn`, `wipers`, `engineBrake`, `retarderLevel`, `restStopMinutes`, `mandatoryBreakMinutes`, `odometerKm`, `cruiseControlMps` | Each `null` when its channel is absent. `leftBlinker` and `rightBlinker` stay true between the flashes and do not follow the hazard lights; the two `...Lit` fields are the lamps themselves, true only while lit. `retarderLevel` is the step the retarder is at, `0` when it is off. `waterTemperatureC` is in degrees Celsius; the pressures, of the brakes' air and the engine's oil, are in kilopascals (the SDK tells pounds per square inch). `liftAxleIndicator` is the lamp of the truck's lift axle, not whether the axle is up; `liftAxle` and `trailerLiftAxle` say that the control is set to lift. `trailerConnected` is true while any trailer is coupled. `fuelWarningFactor` (the share of the tank below which the game warns), `adblueCapacityLiters`, `waterTemperatureWarningC`, `airPressureWarningKpa`, `oilPressureWarningKpa` and `batteryWarningVolts` (the levels the game warns at) come from the truck's configuration and are `null` when it does not give a usable value. `electric` says whether the truck's id is one of the games' electric trucks (`vehicle.daf.xf_electric`, `vehicle.renault.etech_t` and `vehicle.scania.s_2024e` in ETS2, `vehicle.volvo.vnr_e` in ATS: the ones whose engine definition has `type: electric`), because the SDK has no channel for it (`truck.electric.enabled` is the ignition); an electric truck of a mod reads `false`. For an electric truck the game sends its battery through the fuel channels, so the `fuel` figures are kWh and kWh per km where their names say liters (seen in the game: 624 for the Scania with its 624 kWh battery) |
| `position` | `x`, `y`, `z` meters; `headingRad` radians | `null` when the game gives no pose (menus). Heading in `[0, 2pi)`. |
| `navigation` | `remainingDistanceM`, `remainingTimeS`, `speedLimitMps` | The game's own figures; `null` without a route. The SDK does not expose the in-game route line. |
| `damage` | `engine`, `transmission`, `cabin`, `chassis`, `wheels`, `trailer`, `cargo` | Shares from 0 (whole) to 1. `trailer` is the worst body, chassis or wheel wear of any coupled trailer. A part is `null` when the game does not tell of it, and `damage` is absent when it tells of none |
| `events` | a list of `{sequence, kind, amount?, offence?, from?, to?, earnedXp?}` | The last of each kind since the game started, oldest first; absent when there is none. `kind` is `fined`, `tollgate_paid`, `ferry`, `train` or `job_delivered` (cargo, car and bus jobs); `amount` is in the game's currency (euros in ETS2, US dollars in ATS); `offence` is the game's id; `from` and `to` are the places a ferry or train joins, in the game's language. ASSUMPTION: when the game sends these two, on boarding or on arrival, was not seen in the running game. A receiver tells a new one by a `sequence` greater than any it has seen in that `sessionId` |
| `job` | `destinationCity`, `destinationCompany`, `sourceCity`, `sourceCompany`, `deliveryTimeMinutes`, `cargoLoaded`, `cargo`, `cargoMassKg`, `income`, `plannedDistanceKm`, `destinationCityName`, `destinationCompanyName`, `sourceCityName`, `sourceCompanyName`, `coach` | `cargo` and the `...Name` fields are in the game's language; `income` is in the game's currency. The four places are the game's ids (for example `lyon`), decoded from tokens. Absent while the game has not sent its configuration; present and empty when there is no job. `deliveryTimeMinutes` is on the same clock as `gameTimeMinutes`; absent for a job with no deadline. For a coach job see [below](#coach-jobs), for a car job [there](#car-jobs). |
| `passengerSatisfaction` | | A share from 0 to 1; only during a coach job |
| `route`, `guidance`, `tripWarnings`, `sourceMapId`, `profile` | | Added downstream; see [navigation.md](navigation.md) |

### Coach jobs

The SDK describes a coach job by its stages, each from one stop to the next (`bus_job` configuration, at most 8 kept). The plugin publishes them as they are; `coach_job` in `companion-server` turns them into a `job` with a `coach` part:

- `coach.stops`: every stop in order, one more than there are stages, each with `kind`, `id`, `name`, `arrivedMinutes`, `departurePlannedMinutes`, `boarding` and `leaving`, all optional. A figure the game sends as 0 is absent. `kind` is `city` for a city's coach station, whose `id` is the city's.
- `coach.next`: the index of the stop being driven to. It is 0 until the coach has left the first stop, then the end of the current stage.
- The other fields are about the current stage: `sourceCity`, `destinationCity` and their names, `deliveryTimeMinutes` (when the coach is due at its end), and `cargoLoaded` (false until the coach has left the first stop). `income` and `plannedDistanceKm` are the whole job's. A stop that is not a city's gives a name and no city id.

ASSUMPTION: a stage begins at the stop the one before it ended at, and the game's stage index moves on when the coach is done at a stop. A coach job of one stage between two cities was seen in the running game; one of several stages, or with a tourist stop, was not.

A cargo job wins when the game reports both.

### Car jobs

The game's `cargo.loaded` is true for a company's trailer that still stands in the source's yard (seen in the running game: an `external_contracts` job, `cargo.loaded` true and `trailer.0.connected` false), so `cargoLoaded` of a cargo job is also false until a trailer has been coupled during that job (`Pickup` in `companion-server`). Unhitching later does not change it back. The server keeps this in memory only: started anew while the trailer is left somewhere on the way, it reads false until the trailer is coupled again. A cargo job whose trailer the game never reports as `connected` stays not loaded.

A job without a deadline has no `deliveryTimeMinutes`: the game's `delivery.time` is then 0, or 4294967295 for an external contract (seen in the running game).

A delivery driven with a car (`car_job` configuration) has the same attributes as a cargo job. The frame carries the places of a cargo job only, so `car_job` in `companion-server` makes the whole `job` from the configuration. It has no `coach` part and nothing else that tells it from a cargo job. A cargo job wins over it. Seen in the running game (ATS): the job has no `cargo.loaded` and no `cargo.mass`, so `cargoLoaded` and `cargoMassKg` are absent, and it can lead from one company to another in the same city.

Rules: SI units everywhere (the UI converts to km/h or mph); absent is `null`, never `0`; a stopped engine is not a disconnected game; clients ignore unknown fields.

## Heading and axis convention

This rule is fixed by a recorded drive and a shared fixture. It must not be re-derived on either side.

- World space: X east, Y up, Z south, meters.
- SDK heading is in turns, `0..1`, measured counterclockwise from north seen from above: 0 north, 0.25 west, 0.5 south, 0.75 east.
- IPC stores the raw SDK value (`heading_turns`). The normalizer converts once: `headingRad = (turns * 2 pi) mod 2 pi`, same direction, new unit.
- Direction of travel in world axes: `(east, south) = (-sin(h), -cos(h))`. Kotlin turns it into a compass bearing (clockwise from north) in `Display.compassBearingDegrees` and passes it to MapLibre.

The [shared heading fixture](protocol/fixtures/heading-convention.csv) checks the convention in Rust and Kotlin. It contains samples of forward motion; see [test coverage](testing.md#rust-and-kotlin-fixtures) for what is still missing.

## Link states: stale, paused, disconnected

| `gameStatus` | Meaning | Produced when |
|---|---|---|
| `disconnected` | No plugin seen | Before the first frame of a publisher was read by this desktop process (session id `none`) |
| `unknown` | Frames arrive but the game has not said driving or paused | State 0 in the frame; also the final cleared frame a plugin publishes on shutdown |
| `driving` | Frames arrive, player driving | `started` event seen |
| `paused` | Frames arrive, game paused or in a menu | `paused` event seen. The plugin keeps publishing; position stays fixed and the sequence keeps counting. |
| `stale` | The plugin link went quiet | No new frame for more than 1,000 ms on the desktop's clock. The last state is repeated once with this status. |

- Absent channels are `null` in every state; a paused game is never reported as disconnected, and a pause freeze is a different condition from an IPC failure.
- On the Android device the same threshold applies on that device's own monotonic clock (`TelemetryTracker`, 1,000 ms): the last real values stay on screen, marked stale; the truck is never extrapolated.
- `AdminStatus` (desktop UI) collapses these to `Disconnected`, `Stale` or `Connected`; `unknown`, `paused` and `driving` all show as connected.
- While the status is `stale` the reader closes its handle and opens the mapping again every second. A game that is only quiet still holds the mapping, so the status stays `stale`; after the game exits nothing else holds it, the open fails and the status returns to `disconnected`.
- On Linux the mapping is a file that the plugin makes under Wine and Wine removes with the game ([Wine and Linux](../crates/telemetry-ipc/README.md#the-shared-region)); the states are the same.
- If the mapping does not exist yet (game not started, or plugin not installed), the desktop keeps retrying every second and reports `disconnected`.

## Recordings and replay (`tools/telemetry-replay`)

The recorder polls the shared-memory link read-only. The region holds only the newest frame, so the recorder can miss frames and counts the gaps. The replay needs Windows and publishes into the same kind of mapping, which lets the service and Android app receive telemetry without the game. `map-check drive` and `map-check route` also read recordings directly.

See the [.cabrec specification](../tools/telemetry-replay/README.md#recording-format-cabrec-version-1) and [telemetry-replay commands](../tools/telemetry-replay/README.md).

## Verified on the real game, and what is open

Verified on the real game (ETS2 on Windows, other vendors' telemetry plugins loaded at the same time). These checks were made with a plugin that registered 14 channels; the current one registers 94, and the same check with all of them is not recorded here.

- The game loads `cabpilot_telemetry.dll`; the log showed `telemetry plugin ready (14 of 14 channels)`.
- Before a truck exists, frames carry state unknown and every channel absent; absent channels are not shown as zero. After a profile loads, state becomes driving with speed, RPM, gear, position and heading. In the pause menu state becomes paused, the pose stays fixed and the sequence keeps counting.
- Publish rate is the game's frame rate, about 60 per second. This does not establish the plugin's effect on frame time.
- The heading convention held on real motion ([Heading and axis convention](#heading-and-axis-convention)). Speed is meters per second and positions are meters: distance traveled matched speed times elapsed time (median ratio 1.0003). Pitch and roll are in turns.
- The game's odometer does not match driven distance: it rises about 2.7 to 3 times faster. The cause is unverified. Treat `odometerKm` as the game's own displayed number; do not derive distance from it.
- `speed` can read `-0.0`; the normalizer maps negative zero to zero.
- The live match of the game log session line with the IPC generation worked on a modded profile (map identity), see [map-pipeline.md](map-pipeline.md).
- In play with the current plugin, the readings on the app and the button box behave as the truck does, and after the game exits the app's status leaves stale for disconnected (seen in use, not measured).
