# telemetry-replay

Records live telemetry from the plugin's shared memory and replays it without the game. The library half reads and writes recordings; `map-check` and the example server use it too.

```text
telemetry-replay record <file.cabrec> [--seconds N] [--name MAPPING]
telemetry-replay synth  <file.cabrec> [--seconds N]
telemetry-replay info   <file.cabrec>
telemetry-replay replay <file.cabrec> [--speed X] [--loop] [--name MAPPING]
```

- `record` samples the latest frame in the plugin's shared memory (`Local\CabPilot.Telemetry.v1` unless `--name` is given). It counts gaps in the sequence; without `--seconds` it stops on Enter. Windows and Linux; the game must be running with the plugin.
- `synth` writes a deterministic synthetic drive (`--seconds` 10 to 3600, default 60). Works without the game and on any OS.
- `info` prints frames, duration, rate, gaps, driving and paused counts, top speed and channel coverage; it warns about a file cut off mid-record.
- `replay` publishes a recording into the mapping as if the game were running (`--speed` default 1.0, `--loop`). It refuses to start when a publisher already exists for that name (use `--name` for a separate mapping). Windows only.
- The file format is [below](#recording-format-cabrec-version-1). Recordings contain driving positions, so `*.cabrec` is git-ignored.

## Recording format (`.cabrec`), version 1

A recording stores sampled telemetry frames and their timing so a drive can be replayed without the game. `telemetry-replay record` polls shared memory, which holds only the latest frame; if it misses a publish, the record sequence shows a gap. `telemetry-replay synth` writes a deterministic drive without the game.

All integers are **little-endian**. Floating-point values are IEEE 754. There is no compression, no padding and no variable-length data.

### Header (40 bytes)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | magic | ASCII `CABREC01` |
| 8 | 4 | format version | `u32`, currently `1`. A reader must reject other values. |
| 12 | 4 | frame size | `u32`, byte size of one `TelemetryFrame` (currently `1056`). A reader must reject a size it does not understand. |
| 16 | 2 | ipc major | `u16`, shared-memory layout the frames came from |
| 18 | 2 | ipc minor | `u16` |
| 20 | 4 | reserved | zero |
| 24 | 8 | capabilities | `u64`, the publisher's channel bitmask (same bits as a frame's `valid`) |
| 32 | 8 | created | `u64`, Unix time in milliseconds when recording started (0 for synthetic files) |

### Records (1072 bytes each, until end of file)

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | elapsed | `u64` microseconds since the first recorded frame, recorder's monotonic clock |
| 8 | 8 | sequence | `u64` publisher frame sequence; a jump larger than 1 means the recorder missed frames |
| 16 | 1056 | frame | the 132 little-endian `u64` words of `TelemetryFrame`, exactly as `telemetry-ipc` defines them |

After the 40-byte header, every complete 1072-byte block is one record. Only frames are recorded: what the truck, trailers and jobs are, and gameplay events ([Registered channels](../../crates/telemetry-plugin/README.md#registered-channels)), are not. If the payload ends partway through a record, readers report the complete records and flag the file as truncated.

### Why this shape

- **Same words as shared memory.** The frame is stored in the layout `telemetry-ipc` already versions, so there is one definition to keep in sync (`frame size` and the ipc version in the header detect drift).
- **Fixed-size records** allow seeking and counting without an index, and a partial last record is unambiguous.
- **No wall-clock dependence for playback.** Replay uses `elapsed`, so timing is reproducible; `created` is informational only.

### Privacy

A recording contains the truck's position and driving data. Treat it like any other game data of yours: do not attach a recording to a public issue unless you are happy to share where you drove. Recordings are git-ignored by default (`*.cabrec`).
