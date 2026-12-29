# Contributing to CabPilot

Thanks for helping. CabPilot is licensed `GPL-3.0-or-later`; by contributing you agree your work is distributed under that license. Work on the telemetry plugin (`crates/telemetry-plugin`, `crates/telemetry-ipc`, `crates/scs-sdk-sys`) also carries the [plugin's additional permission](PLUGIN-EXCEPTION.txt).

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).

## Report a problem or suggest something

- **A bug or an idea:** [open an issue](https://github.com/akfaiz/CabPilot/issues/new/choose) and pick a form. Search the existing issues and the [known limitations](docs/user-guide.md#known-limitations) first.
- **A security problem:** report it in private, as the [security policy](SECURITY.md) says.
- **A larger change:** open an issue before you write the code, so that we agree on it first.

## Ground rules

- New dependencies must be GPLv3-compatible (MIT, BSD, ISC, Apache-2.0, MPL-2.0, and similar). GPL v2-only code is not compatible. `cargo deny check licenses` must pass, and every dependency that ships goes into [docs/licenses/README.md](docs/licenses/README.md) with its exact version and license.
- Do not commit game archives, mod files, extracted maps, textures, recordings made from them, or secrets. Use synthetic fixtures.
- Do not copy code from another project without recording its source, version and license in [docs/licenses/README.md](docs/licenses/README.md) and keeping its notices. Reading another project's source as a format reference is fine; write the code yourself.
- No memory scanning, injection or game-file modification. Use the official SCS Telemetry SDK only.
- Never log or commit personal data (profile names, account ids, paths with a user name) or secrets (tokens, pairing links, keys).

## Before you open a pull request

Run the checks in [Before a pull request](docs/development.md#before-a-pull-request): formatting, lints, tests and licenses for Rust, and the same for Android when you change the app.

A change that crosses crate boundaries or alters a protocol or file format must update the matching document in the same pull request: the crate's or app's `README.md` for what it alone owns, [docs/](docs/README.md) for what spans several, and [docs/protocol/](docs/protocol/) for the wire and package formats. The docs describe the project as it is; do not add history or superseded decisions. A change that users notice also gets a line under **Unreleased** in the [changelog](CHANGELOG.md).
