# CabPilot documentation

The docs describe the project as it is now. When behavior, a format or a protocol changes, change the matching document in the same pull request. What changed for users goes in the [changelog](../CHANGELOG.md); other history and discarded decisions belong in git, not here.

| Start here if you want to | Read |
|---|---|
| Set up CabPilot and drive with it | [user-guide.md](user-guide.md) |
| Understand the parts and how they talk | [architecture.md](architecture.md) |
| Know what the plugin reads from the game and how it reaches the PC | [telemetry.md](telemetry.md) |
| Work on the desktop app | [apps/desktop/README.md](../apps/desktop/README.md) |
| Work on the Android app | [apps/android/README.md](../apps/android/README.md) |
| Understand how a map is built and drawn | [map-pipeline.md](map-pipeline.md) |
| Parse or debug SCS game files | [game-formats.md](game-formats.md) |
| Work on routes and guidance | [navigation.md](navigation.md) |
| Review pairing, TLS and input handling | [security.md](security.md) |
| Build, run and use the developer tools | [development.md](development.md) |
| Know what is tested and what is not | [testing.md](testing.md) |
| Change or refactor the Android code under its tests | [apps/android/TESTING.md](../apps/android/TESTING.md) |
| Implement a client of the LAN API | [protocol/lan-api-v1.md](protocol/lan-api-v1.md) |
| Read or write a map package | [protocol/map-package.md](protocol/map-package.md) |
| Check third-party licenses | [licenses/README.md](licenses/README.md) |
| Compare companion apps for ETS2 and ATS | [comparison.md](comparison.md) |

## Crates and tools

Each crate and tool has a README with its purpose, its modules and the reference that belongs to it alone. What spans several is in `docs/`.

- [crates/README.md](../crates/README.md): every crate, and a diagram of what depends on what.
- [Developer tools](development.md#developer-tools): `map-build`, `map-check`, `scs-inspect`, `telemetry-replay` and `world-data`.

Shared test fixtures that both Rust and Kotlin read live in [protocol/fixtures](protocol/fixtures).

## Conventions

- Facts come from the code or from checked evidence. A claim that is not grounded says ASSUMPTION; something not yet run on real hardware says so.
- No personal data (profile names, account ids, user names in paths) and no secrets (tokens, pairing links, keys) in docs, fixtures or logs.
