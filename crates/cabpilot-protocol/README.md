# cabpilot-protocol

The wire contract between the desktop and its clients: message types, protocol versions and the pairing link. It depends on no other CabPilot crate.

| Module | What |
|---|---|
| `messages` | JSON messages of the LAN API v1, camelCase on the wire |
| `pairing_uri` | The pairing link carried in the QR code |
| `discovery` | How a PC announces itself on the local network (DNS-SD over mDNS) |
| `builder` | What the companion service and its `map-build` child process say to each other. Only on the PC, not part of the LAN API |

The contract is [LAN API v1](../../docs/protocol/lan-api-v1.md). The fixtures in [docs/protocol/fixtures](../../docs/protocol/fixtures) are read by the Rust and the Kotlin tests, so a change here means running both suites:

```sh
cargo test -p cabpilot-protocol
cd apps/android && ./gradlew :core:test
```

Secrets and tokens are redacted from `Debug` output; keep it so for new types.
