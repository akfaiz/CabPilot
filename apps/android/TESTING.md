# Android tests

Characterization, unit and integration tests for `:core` and `:app`. They lock in what the Android code does today,
quirks included, and assert what IS, not what should be. If one fails after a refactor step, the step changed
behaviour: undo it, or make the change on purpose in its own commit and update the test.

## Run

```sh
cd apps/android
sh ./gradlew :core:test :app:testDebugUnitTest          # everything (add --no-build-cache --rerun to force a real run)
sh ./gradlew :core:test --tests '*CharacterizationTest'  # only this suite, core
sh ./gradlew :app:testDebugUnitTest --tests '*CharacterizationTest'
```

The app module needs the network for its first dependency resolution. Nothing needs a device or an emulator.

## Layout

Everything is in the modules' own test folders, so there is one test task per module and no extra runner.

| Where | Level | What |
|---|---|---|
| `core/src/test/.../core/` | unit | `PairingLink`, `PinnedTrust`, `Protocol` (decoder, enums, redaction), `LanClient` value types, `ConnectionManager` on virtual time, `PairedSession`, and the rest of the core rules |
| `core/src/test/.../core/LanClientCharacterizationTest` | integration | `LanClient` against a local HTTPS/WebSocket server with a pinned throwaway certificate |
| `core/src/test/.../core/LayeringTest` | architecture | `domain` / `data` / `presentation` depend inward only; no Android imports in `:core` |
| `app/src/test/.../cabpilot/` | unit | `SettingsRepository`, `SettingsViewModel`, `UiText`, `PairedServer`, `VectorPackage`, `CredentialStore` (without the Keystore), `UpdateViewModelTest` (when the app looks for a newer version), `MapUpdateTest` (a map built again on the PC is offered and replaces the saved one), `LicensesTest` (the license texts as shown) |
| `app/src/test/.../cabpilot/*ViewModelCharacterizationTest` | integration | `ConnectionViewModel`, `MapsViewModel` against the same local server and a real `MapLibrary`; fakes in `FakeAndroid.kt` and `FakeCredentials.kt` |
| `app/src/test/.../cabpilot/ui/` | unit | what the screens work out without drawing: `MapRoomTest` (how the map screen shares its room), `ReadingsTest`, `SpokenWordsTest`, `SpokenVoiceTest`, `LeatherGrainTest`, `CockpitTapesTest`, `LcdReadingsTest`, `ButtonGridTest` (where a dragged button lands) |
| `app/src/test/.../cabpilot/UiLayerTest` | architecture | screens import no credential and no network type |
| `app/src/test/.../cabpilot/StringsTest` | architecture | every word is in `strings.xml`, and each translation has the same names and arguments |
| `core/src/testFixtures/` | support | `PinnedTestServer`, `RoutedDispatcher`, `PackageDispatcher`, `MapFixtures`; `:app` uses them through `testFixtures(project(":core"))` |

No `e2e/` tests: nothing here needs a device or an emulator.

## Quirks recorded on purpose (do not fix during a behaviour-preserving refactor)

- `decodeStreamEvent`: a `type` that is a JSON object escapes as `IllegalArgumentException`, not `ProtocolException`, so
  `LanClient.stream` would not catch it in its listener. A bare word such as `nope` is "not an object", not "not JSON".
- `PairingLink.parse`: a malformed port is reported before a missing `fp` or `s`; leading zeros in the port are accepted;
  the host check is a character set only.
- `LanClient`: a pin mismatch on one address followed by connection refused on another address of the same name is
  reported as `Unreachable` (the mismatch sits in a suppressed exception). Real links carry address literals.
- `ConnectionViewModel`: withdrawing the network permission stops the connection but leaves the last link state showing.
- `MapsViewModel`: `delete` does not close a map that is open; `follow` uses its own saved list, which only an open, a
  download or `start` refreshes.

## Not covered, and why

| Area | Reason | What it needs |
|---|---|---|
| `CredentialStore` encrypt and decrypt | Android Keystore does not exist on the JVM | instrumented test (the view model is tested through `CredentialRepository` with `FakeCredentials`) |
| `NsdServerFinder` | needs `NsdManager` | instrumented test |
| `MainActivity`, every Compose screen, `QrScanner`, `Speech`, `VectorMapView` | need Android, Compose and MapLibre | Compose UI tests on a device or emulator (`androidTest` does not exist yet) |
| `UiText.Res.resolve` | `Context.getString` is final and reads real resources | instrumented test |
| `RustServerTest` | skipped when the Rust `serve` example (`target/debug/examples/serve`, with `.exe` on Windows) has not been built | `cargo build -p companion-server --example serve`; the CI does it |
| Mid-flight download cancel, stream backpressure, connection timeouts | timing-dependent, would be flaky | controlled-clock tests after the refactor |

Test setup caveats: `testOptions.unitTests.isReturnDefaultValues = true` was added to the app module so the real view
models can be constructed on the JVM (their constructors ask Android for services; the calls return null). The
`ConnectionViewModel` tests put the paired PC in through `FakeCredentials` and build a new view model, as the app does at start.

All values in these tests are made up. The certificate is generated for each test, and the tokens and secrets are
placeholders, not credentials. Nothing here touches a real PC or a real device.
