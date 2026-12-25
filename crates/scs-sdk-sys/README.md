# scs-sdk-sys

Raw FFI definitions for the SCS Telemetry SDK (its telemetry and input APIs), transcribed by hand from the official headers; only the subset CabPilot uses. The SDK notice in [SDK_LICENSE.txt](SDK_LICENSE.txt) must stay with this crate.

```sh
cargo test -p scs-sdk-sys          # sizes and offsets against those the headers assert
```

## SDK and licensing

| Fact | Value | Source |
|---|---|---|
| SDK | SCS Telemetry SDK 1.17, telemetry API 1.01 (the bindings use the 1.00 init structure, which 1.01 shares), input API 1.00. The plugin accepts any telemetry API version with major 1 and records the negotiated version in each frame. | `crates/scs-sdk-sys/src/lib.rs`, [licenses/README.md](../../docs/licenses/README.md) |
| SDK license | MIT, Copyright (C) 2016 SCS Software | `crates/scs-sdk-sys/SDK_LICENSE.txt` |
| Bindings | Hand-transcribed subset in `scs-sdk-sys`: init parameters, events, channel registration, `scs_value_t`, the channel and configuration names in use, and the input device with its inputs, events and callbacks. No bindgen, no libclang. | crate |
| Crate license | `GPL-3.0-or-later AND MIT`; the SDK notice must stay with files derived from the headers | `Cargo.toml` |
| Layout safety | Tests assert the sizes and offsets the SDK headers check with `scs_check_size` (64-bit column) | `scs-sdk-sys` tests |

The SDK files themselves are not in the repository. Re-check the transcribed layouts whenever the SDK is updated; the layout tests are the safety net. The games are not GPL software; [PLUGIN-EXCEPTION.txt](../../PLUGIN-EXCEPTION.txt) permits loading the plugin, this crate included, into them.
