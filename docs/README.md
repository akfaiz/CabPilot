# CabPilot documentation

The docs describe the project as it is now. When behavior, a format or a protocol changes, change the matching document in the same pull request. History and discarded decisions belong in git, not here.

| Start here if you want to | Read |
|---|---|
| Understand the parts and how they talk | [architecture.md](architecture.md) |
| Know what the plugin reads from the game and how it reaches the PC | [telemetry.md](telemetry.md) |
| Work on the desktop app | [desktop-app.md](desktop-app.md) |
| Work on the Android app | [apps/android/README.md](../apps/android/README.md) |
| Understand how a map is built and drawn | [map-pipeline.md](map-pipeline.md) |
| Parse or debug SCS game files | [game-formats.md](game-formats.md) |
| Work on routes and guidance | [navigation.md](navigation.md) |
| Review pairing, TLS and input handling | [security.md](security.md) |
| Build, run and use the developer tools | [development.md](development.md) |
| Know what is tested and what is not | [testing.md](testing.md) |
| Implement a client of the LAN API | [protocol/lan-api-v1.md](protocol/lan-api-v1.md) |
| Read or write a map package | [protocol/map-package.md](protocol/map-package.md) |
| Read or write a telemetry recording | [protocol/recording-format.md](protocol/recording-format.md) |
| Check third-party licenses | [licenses/README.md](licenses/README.md) |

Shared test fixtures that both Rust and Kotlin read live in [protocol/fixtures](protocol/fixtures).

The roadmap is in the [project README](../README.md#roadmap).

## Conventions

- Facts come from the code or from checked evidence. A claim that is not grounded says ASSUMPTION; something not yet run on real hardware says so.
- No personal data (profile names, account ids, user names in paths) and no secrets (tokens, pairing links, keys) in docs, fixtures or logs.
