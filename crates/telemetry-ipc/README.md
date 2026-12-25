# telemetry-ipc

The versioned shared-memory layouts between the plugin in the game and the programs on the PC: the telemetry it publishes, and the buttons it presses for them. Nothing here holds a lock the game could wait on, allocates in the publish path or stores a pointer in shared memory.

| Module | What |
|---|---|
| `frame`, `channels` | The payload published every frame, and its channels without a field of their own |
| `details` | Configurations and gameplay events, written when they change |
| `region` | The header, the seqlock, `FrameWriter` and `FrameReader` |
| `input` | The way back: the buttons a companion holds down, `InputSender` and `InputReceiver` |
| `mapping` | The named file mapping (Windows), and the file behind it when the game runs under Wine (Linux) |

```sh
cargo test -p telemetry-ipc
cargo run -p telemetry-ipc --example watch    # print what the plugin publishes, read-only
cargo run -p telemetry-ipc --example publish  # stand in for the plugin: a truck at 90 km/h (Windows)
cargo run -p telemetry-ipc --example press    # press a button of the running game; lists them without arguments
```

## The shared region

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

**Heartbeat**: `heartbeat_ms` is for diagnostics. Staleness is decided by the reader from the arrival of new `frame_sequence` values on its own clock ([Link states: stale, paused, disconnected](../../docs/telemetry.md#link-states-stale-paused-disconnected)). The game's timestamps are never trusted for liveness.

**Windows mapping** (`mapping.rs`): a named file mapping in the `Local\` namespace (the user's session, where the game and the companion both run), name `Local\CabPilot.Telemetry.v1` (`DEFAULT_MAPPING_NAME`).

| Party | Access |
|---|---|
| Plugin | Creates the mapping `PAGE_READWRITE` and maps it with all access. It is the only writer. |
| Companion and tools | `OpenFileMappingW` with `FILE_MAP_READ` and map read-only, so the OS, not just convention, stops a reader from altering what the game publishes. A reader that cannot open the mapping retries (every second in the desktop). |
| Security | Default security descriptor (the creating user, administrators and the system). Game and companion are assumed to run as the same user. Mixed elevation (one elevated, one not) is untested. |

**Wine and Linux** (`mapping.rs` on the publisher's side, `mapping_linux.rs` on the reader's): a named mapping exists only inside Wine, where a Linux program cannot open it. When the plugin finds itself under Wine (`ntdll` exports `wine_get_version`), it backs the same named mapping with the file `/dev/shm/CabPilot.Telemetry.v1`, opened as `Z:/dev/shm/...`. The layout and the protocol are the same, and the file is memory (tmpfs), never on the disk.

| Point | Behaviour |
|---|---|
| Lifetime | The file is opened with `FILE_FLAG_DELETE_ON_CLOSE`: Wine removes it when the game's last handle closes, also after a crash. A restarted game makes a new file, which the reader finds when it opens the mapping again. If Wine's own server is killed the file stays until the next start of the game or of the PC, and the link shows as `stale`. |
| Reader | Maps the file read-only. It refuses a symlink, anything but a regular file, a file of another user and a file smaller than the region. |
| Without the file | If it cannot be made, the plugin writes a warning to the game log and uses the mapping without it, which only programs in the same Wine prefix see. |
| Checked | Between Debian's Wine 10 and a Linux reader, including a killed publisher (`packaging/linux/test-proton-link.sh`). On a Steam Deck (SteamOS 3.9) with Euro Truck Simulator 2 under Proton 11, whose container shares the host's `/dev/shm`. |

## The input region

A second mapping, `Local\CabPilot.Input.v1` (`DEFAULT_INPUT_MAPPING_NAME`), so that the telemetry stays read-only to the companion. The plugin creates it, the companion opens it for writing; under Wine it is a file like the other one. 136 words, each an `AtomicU64`:

| Word | Field | Written by | Content |
|---|---|---|---|
| 0 | magic | plugin | ASCII `CABINPUT`; written last on init, zeroed first on re-init and when the plugin stops |
| 1 | layout | plugin | major (2) in bits 48 to 63, byte size in bits 0 to 31; the companion refuses any other value |
| 2 | generation | plugin | Changes whenever the region is initialized |
| 3 | buttons | plugin | How many buttons this plugin knows |
| 4 | active | plugin | 1 while the game takes the device's events |
| 5 | heartbeat | companion | Changes on every press and while a button is held |
| 6, 7 | reserved | | Zero |
| 8 to 135 | counters | companion | One per button, in the order of `Button::ALL`: odd while it is down |

`Button` is the fixed list of what can be pressed: the id on the LAN API, the game's mix and a name. A button's place in the list is its place in the region, so new ones go at the end; where a place changes, the layout's major does too, or a companion would press another button of an older plugin.

- **Short taps**: the plugin follows a counter by one step per frame. A press and a release between two frames become events in two frames. Of a longer row only the last steps are played.
- **Nothing stays down**: a held button needs a heartbeat more often than every 500 ms (`LEASE`), or the plugin lets go of it. A companion that opens the region starts with every button up.
- **Nothing comes late**: what was pressed while the game did not ask for events (device off, loading) is dropped.
- **One sender**: the counters expect a single companion. Two at once can lose a press, never leave a button down.

Tests: a 1-writer, 3-reader stress test (200,000 publishes) proves no torn read and a monotonic sequence; layout tests pin every offset; named-mapping tests cover read-only open, re-initialization by a second publisher and validation of a never-initialized region.
