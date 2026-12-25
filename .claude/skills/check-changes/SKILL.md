---
name: check-changes
description: Run CabPilot's checks for a change, side by side so they finish sooner, the same ones as CI. Use before a commit, push or pull request, before saying a change is done, or when asked to run the tests, the checks or CI locally.
---

# Check a change

## While editing

Run the narrow test for the code in hand: `cargo test -p <package>`, or
`./gradlew :core:test --tests '*NameTest'` from `apps/android`. This does not replace the full run below.

## Before calling it done

See what changed with `git status --short` and `git diff --stat`, then pick:

| Changed | Run |
|---|---|
| Rust only, not named below | Rust |
| `apps/android` only | Android |
| `docs/protocol/fixtures`, `crates/cabpilot-protocol`, `crates/companion-server`, `crates/map-tiles` | both: Kotlin reads the fixtures and runs against the real server |
| `Cargo.toml`, a dependency, `docs/licenses` | both: Android takes its version and its license texts from there |
| `cfg(target_os = "linux")` code, `telemetry-ipc`, `telemetry-plugin`, `packaging/linux` | Rust, then Linux |
| Markdown only | none, but check the links and commands you wrote |

If unsure, run both. When both are due, start them in the same message as two calls: Cargo and Gradle do not wait for
each other. Do not split Cargo's own commands: they share a lock on `target` and would only queue.

**Rust**, from the repository root:

```sh
cargo fmt --all --check; f=$?
cargo deny check; d=$?
cargo clippy --workspace --all-targets -- -D warnings; c=$?
cargo test --workspace --no-fail-fast; t=$?
echo "fmt $f, deny $d, clippy $c, test $t"
```

**Android**. `RustServerTest` skips itself without the example server, so build that first, before the two calls:

```sh
cargo build -p companion-server --example serve
```

```sh
cd apps/android
./gradlew --continue :core:test --rerun :app:testDebugUnitTest :app:lintDebug; t=$?
./gradlew :app:checkLicense --no-configuration-cache; l=$?
echo "tests and lint $t, licenses $l"
```

Keep the `--rerun`: Gradle does not know the Rust server is an input of `:core:test`, so after a change in Rust alone it
would call the old result up to date.

**Linux** needs a container engine and much memory: `scripts\build-appimage.ps1 -Check` in PowerShell, in the
background and after the others, not beside them. A Windows build does not compile the Linux code, so if you leave this
out, say so.

## What the checks do not see

- A changed screen: look at it with `e2e-android` or `e2e-desktop`.
- A changed map layer without a new `LAYER_SCHEMA_REVISION` in `crates/map-tiles/src/vtiler.rs`: old packages stay.
- A protocol or file format whose document was not updated.
- An Android `*CharacterizationTest` edited to fit a refactor: it must stay as it was.

## Report

Give the result of each command, with the output of a failure. Name what was skipped, tests that skipped themselves
included (no game, no real map region). Fix the cause of a failure; do not silence a lint or loosen a test for it.
