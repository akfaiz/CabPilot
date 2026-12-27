# companion-server

The LAN API: a pinned-TLS HTTPS and WebSocket server that gives paired devices live telemetry, routes and map packages. `companion-service` runs it; it knows nothing of the UI.

| Module | What |
|---|---|
| `api`, `tls` | The HTTP routes, and the listener: TLS on every connection, private-network peers only |
| `identity`, `protect` | The server's long-lived id, key and certificate, and protecting the key at rest |
| `pairing`, `devices` | One-use pairing secrets and approval; paired devices and their credentials |
| `discovery` | The mDNS announcement |
| `telemetry` | From shared-memory frames to wire snapshots |
| `navigation` | The CabPilot route to the job's destination or a chosen point, the stops on the way, turn-by-turn guidance along it, and the warnings of what does not last to the job's destination |
| `controls` | The button box: which of the game's buttons the devices hold down, and the switch for it |
| `maps` | The map packages a device may download |

- [LAN API v1](../../docs/protocol/lan-api-v1.md): endpoints, messages and limits.
- [Security](../../docs/security.md): trust boundaries, pairing, input limits and [the button box](../../docs/security.md#the-button-box).
- [Telemetry](../../docs/telemetry.md) and [Navigation](../../docs/navigation.md): what the `telemetry` and `navigation` modules do.

## Run and test

```sh
cargo test -p companion-server --test lan_api
cargo run -p companion-server --example serve -- --loopback --synthetic-drive --synthetic-map --print-link --auto-approve-for-testing
cargo run -p companion-server --example announce -- [--name NAME] [--id ID] [--port N] [--seconds N]
```

`serve` runs the server without the game or the desktop app; its options are in [Working without the game](../../docs/development.md#working-without-the-game). `announce` announces a server with mDNS for a while.
