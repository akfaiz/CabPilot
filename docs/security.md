# Security

CabPilot serves live truck data from the player's PC to the player's own tablet over a private network. This page states what the code does to keep that safe, what it deliberately never does, and what is still unverified. Sources are the crates `companion-server`, `companion-service`, `scs-archive`, `scs-vfs`, `telemetry-ipc` and the Android modules `core` and `app`. Wire details: [protocol/lan-api-v1.md](protocol/lan-api-v1.md). Map package details: [protocol/map-package.md](protocol/map-package.md).

Summary: no account, no cloud, no analytics. The PC listens only on private-network addresses, over TLS, with a self-signed certificate that the tablet pins at pairing time. A device gets a credential only after a one-time QR secret and a click on the PC.

## 1. Threat model

| Threat | Risk area | What bounds it |
|---|---|---|
| Another device on the LAN calls the API | Access control | Only `server/info` and `pair` are unauthenticated. Everything else needs a per-device bearer token (section 4). |
| Another device guesses the pairing secret | Authentication | A random secret that is short-lived, single-use and limited in attempts, plus approval on the PC (section 3). |
| A fake server impersonates the PC | Transport security | The tablet accepts one public key only (pinned SPKI hash from the QR). A different key is a hard stop, not a retry (section 5). |
| Stolen pairing secret (photo of the QR) | Authentication | The same limits; the PC still asks the user to allow the device (section 3). |
| Stolen device token | Access control | Revoke on the PC closes the device's streams at once and its token stops working. Only a SHA-256 verifier is stored on the PC. |
| Traffic from outside the private network | Network exposure | The server listens on and accepts private-network addresses only (section 4). No port forwarding, relay or WAN path exists. |
| Malformed or oversized request, WebSocket frame, manifest | Input validation | Hard size, count and time limits (section 6). |
| Malformed or hostile game archive, `profile.sii`, log | Input validation | Reader limits, read-only, no entry name is used as a path (section 6). |
| Malicious or corrupt map package on the PC or in transit | Integrity | Manifest, size and SHA-256 are checked on the tablet before use; metadata is cross-checked against the manifest (section 7). |
| Path disclosure through the API | Information disclosure | A map id only selects among catalog entries; it is never joined to a path. Internal errors never expose their cause. |
| Credential leaking from the tablet (backup, logs) | Secrets management | Sealed storage, no backup, no token in logs or URLs (section 5). |

Out of scope (ASSUMPTION: accepted for a single-user home setup): malware running as the same user of the PC (it can read the PC data folder and, on Windows, call DPAPI as that user), a rooted tablet, and an attacker who is already on the PC.

## 2. What CabPilot never does

| Rule | Reason |
|---|---|
| No memory scanning, no injection into the game process. Telemetry comes only from the official SCS Telemetry SDK plugin. | Anti-cheat and stability; the plugin is the supported interface. |
| No modification of game archives, saves, profiles or load order. `profile.sii` is opened read-only and only the profile name, map module and active mod list are taken from it. | The game's data is the player's. |
| No writes outside CabPilot's own data folder, except the explicit, user-triggered install and removal of its plugin in the game's `bin/win_x64/plugins` folder. | Least privilege; the install is visible and reversible (section 8). |
| The companion opens the telemetry shared memory read-only (`FILE_MAP_READ`; on Linux a read-only `mmap`). | The PC app cannot corrupt what the game publishes. |
| No analytics, ads, accounts or cloud calls. The Android app has no endpoint other than the paired PC. | Privacy; nothing leaves the home network. |
| Secrets never appear in logs or URLs. Tokens travel in the `Authorization` header only; the pairing link is never logged and is held in memory only. | Secrets management. |
| No admin endpoint exists on the LAN server. Pairing approval, revoke and plugin install are in-process calls from the desktop UI. | A tablet can never change what the PC trusts. |

The server emits only a few `tracing` events (a refused connection, a failed device-store write or token rotation, a map package that could not be opened), with no pairing link or token in them. No log subscriber is installed, so they are not written anywhere.

## 3. Pairing flow (as implemented)

1. On the PC the user opens Devices, then Add device. The PC picks a private IPv4 address (the user's choice when several exist) and creates an offer: 32 random bytes as a 43-character base64url secret. Only the SHA-256 verifier is kept in memory. A new offer invalidates any earlier one; only one offer exists at a time.
2. The QR holds `cabpilot://pair?v=1&id=<server id>&host=<address>&port=<port>&fp=<key pin>&s=<secret>`. The offer lives 120 s (`OFFER_LIFETIME`). The secret is redacted in debug output on both sides. **Copy pairing link** puts the same link on the clipboard, only when pressed, for a device without a camera. Clipboard history or another program may keep it, but it works once, for the same 120 s, and still needs the approval of step 6.
3. The tablet parses the link with the same strict rules as the PC ([the link](protocol/lan-api-v1.md#2-pairing), with shared fixtures).
4. The tablet shows the PC name and address and waits for the user to press Pair. A link opened from outside the app is kept in memory and acted on only after the local-network permission and this confirmation.
5. The tablet connects with the pin from the QR as the only trusted key and POSTs `pair` with the secret and its device name. Rate limiting: a correct secret is consumed immediately; 5 wrong secrets (`MAX_WRONG_ATTEMPTS`) withdraw the offer, and one address may send only 3 (section 4). The secret is compared in constant time against the verifier.
6. The PC asks the user: "Allow <device name> to pair?" with Deny and Allow. One prompt at a time; a second device is denied. No answer for 60 s (`approval_timeout`) means denied. When the tablet gives up (Cancel or Back while it waits), its connection closes and the prompt goes away with it. Closing the dialog denies the waiting device. Because the secret is consumed at step 5, a denied or timed-out device must start over with a new QR.
7. On Allow the PC creates a token `cpt_` plus 256 random bits (base64url) and stores only its SHA-256 hex verifier in `devices.json`. The token is returned once, in the pair response. The tablet seals it with an Android Keystore key and stores it with the server id, key pin and addresses.
8. Limits: 16 paired devices (`MAX_DEVICES`), device name at most 48 characters with control characters stripped (the request allows up to 64 before trimming; empty becomes "Unnamed device"), request body at most 4096 bytes.

Reconnect: the tablet reconnects with the stored token and pin, trying a discovered address first and the stored address second. A new address is stored only after a pinned connection works. A `401` stops retrying and shows "removed on the PC, pair again". A pin mismatch on every answering address stops retrying and shows "identity changed, pair again"; there is no silent retry and no trust-on-first-use fallback.

Revoke: Devices page, Remove, confirm. The registry drops the verifier, a broadcast closes that device's streams with reason `revoked`, and its next request gets `401`.

Forget (tablet side): Settings, forget this PC, clears the stored credential. The PC keeps listing the device until the user removes it there.

Token rotation: the first time the app reaches the PC after it starts, it calls `POST session/refresh`, stores the new token and only then uses it. The PC keeps the previous verifier valid until the new token is used once, so a lost answer or a failed write leaves the device paired. A token the tablet could not store is not used.

Key reset: there is no in-app action. If the identity folder is damaged the service refuses to start and tells the user to remove the `identity` folder in CabPilot's data folder and pair devices again; the same applies to a damaged `devices.json`. The server never regenerates a key silently, and never starts with an empty device list when the file is corrupt.

## 4. Network exposure and access control

| Item | Behaviour |
|---|---|
| Bind addresses | Private IPv4 interfaces only (10/8, 172.16/12, 192.168/16), re-evaluated every 5 s; on change the server restarts on the new set and re-announces. Loopback only in development builds. An empty set is an error ("no private network interface"). |
| Peer filter | Accepts loopback, private, link-local (169.254/16), IPv6 loopback, unique-local (fc00::/7) and link-local (fe80::/10); IPv4-mapped addresses are unwrapped first. Others are refused and logged. |
| Connection limits | 64 connections, 8 live streams, 4 simultaneous map downloads. Over the connection limit a socket is dropped. |
| Timeouts | TLS handshake 10 s, request header 10 s, stream idle 30 s, send 5 s, ping every 10 s. |
| Authentication | `Authorization: Bearer cpt_...`, scheme case-insensitive, constant-time verifier comparison. `401` carries `WWW-Authenticate: Bearer`. |
| Caching | `Cache-Control: no-store` on every response. |
| Unauthenticated routes | `server/info` and `pair` only. |
| Discovery | mDNS `_cabpilot._tcp.local.` with TXT `v=1` and `id=<server id>`, announced on the server's own interfaces only. The announcement is a hint: the tablet accepts only a private IPv4 and the paired server id, and the pin is checked on every connect. |
| Limits per address | Without a credential: 30 requests a minute to `server/info` and `pair` together, and 3 wrong pairing secrets in 120 s, so one address cannot withdraw an offer (two can). Over a limit the answer is `429`. Requests with a credential are not counted. At most 1024 addresses are remembered; when all of them are inside their window, a new one is refused. |

Windows Firewall: the first run may show Windows' prompt. The desktop app tells the user to allow CabPilot on private networks. Virtual adapters are eligible if they use private addresses.

Telemetry on Linux: the game's shared memory is a file in `/dev/shm`, which is open to every account of the PC. CabPilot takes only a regular file that belongs to its own user. Wine makes the file with the user's default permissions (0644 in the test container), so other accounts on the same PC can read the truck's position and speed while the game runs. A Steam Deck has one account.

Linux firewall: CabPilot opens no port in one. On SteamOS 3.9 a tablet finds the Deck and connects without any setting; elsewhere allow TCP on the port and mDNS (UDP 5353) in the home network.

## 5. Transport security and credentials

| Item | Value |
|---|---|
| TLS versions | 1.2 and 1.3 (rustls 0.23 with the `ring` provider). 1.2 stays enabled because Android 8 and 9 (minSdk 26) have no TLS 1.3. ALPN `http/1.1` only. No client certificates. |
| Server certificate | Self-signed, ECDSA P-256 with SHA-256, SAN `cabpilot.local`, not a CA, key usage digitalSignature, EKU serverAuth, validity 2020-01-01 to 2100-01-01. |
| Pin | SHA-256 of the certificate's SubjectPublicKeyInfo, base64url, 43 characters. The pin is of the key, so it is the identity; the certificate dates are irrelevant. |
| Server id | 128 random bits as 32 hex characters. |
| Identity files (PC) | `identity/server.key` (PKCS#8, sealed), `server.crt`, `server.id` (written last; marks a complete identity). Written atomically. A complete but inconsistent identity (key does not match certificate) is an error. |
| Key at rest (PC) | Windows DPAPI, per user, with an extra entropy constant. This is an obstacle, not a boundary against code running as the same user. On Linux the key is stored as it is, like an SSH key: the file is readable by its user only (mode 0600) in a folder only that user can enter (0700). |
| Crypto provider | `ring`. It has no post-quantum key exchange and is marked deprecated in the crate. Accepted for a pinned session on a private network (ASSUMPTION: revisit if the provider changes). |
| Tablet trust | `PinnedTrust` trusts exactly one key: it compares the SHA-256 of the leaf public key in constant time, accepts no issuers, and the hostname verifier re-checks the pin on the session's peer certificate (it is not a trust-all verifier). OkHttp uses `ConnectionSpec.MODERN_TLS`, follows no redirects and does not retry on connection failure. |
| Credential at rest (tablet) | AES-256-GCM, non-exportable key in AndroidKeystore (alias `cabpilot.pairing.v1`, 12-byte IV, 128-bit tag), ciphertext in a private SharedPreferences file. A missing or damaged key clears the credential (the app becomes unpaired); it never falls back to plaintext. |
| Backup | `allowBackup=false`, `fullBackupContent=false`, and a data-extraction rule excluding every domain from cloud backup and device transfer. |
| Cleartext | `usesCleartextTraffic=false`. |
| Pairing link | Kept in memory only; `PairingLink.toString` and `PairedServer.toString` redact secret and token. |

Credential exposure rule: if a token, pairing link or private key is ever pasted into a log, issue or chat, treat it as exposed. Remove the device on the PC (token) or let the 2-minute offer expire (link). For the server key, delete the identity folder and pair again.

## 6. How untrusted input is bounded

| Input | Limits and behaviour |
|---|---|
| HTTP body | 4096 bytes (`413`). |
| WebSocket | 1024-byte messages and frames; stream cadence fixed at 50 ms; a client that falls behind is closed and reconnects. |
| Device name | 64 characters accepted, stored at most 48, control characters stripped. |
| Map manifest | At most 64 KiB; `schemaVersion` must be 3; text fields at most 64 characters without control characters; id at most 200 characters; sha256 64 lowercase hex; `sourceMapId` and `profile` required. |
| Map package file | Must be a regular file (symlinks refused) of exactly the manifest's `packageSize`; the size is re-checked when a download starts (`409 map_changed` on mismatch). The digest is not recomputed per request; the client verifies it. |
| Archives (`scs-archive`) | Read-only. Defaults: 4,000,000 entries, 256 MiB directory table, 512 MiB per entry, 4,000,000 files walked. HashFS v1/v2 and ZIP (stored, deflate); anything else is an error, not skipped. The reader is chosen by magic bytes, not extension. Entry names are never used to build a file path. |
| `profile.sii` | At most 4 MiB on disk and 16 MiB after decompression, 1000 mods, 512 bytes per entry; profile names at most 40 characters, at most 64 profiles; binary `BSII` is refused. The game's fixed container key is public knowledge and is part of the source (`scs-vfs`); it is not a secret and is not repeated here. |
| `game.log.txt` | At most 32 MiB read. Under Proton its paths are looked up through the drive links of the game's own prefix, then checked like any other. |
| Workshop `versions.sii` | At most 64 KiB read. |
| Plugin file | At most 16 MiB; must be a regular file (no symlink). |
| Map build child | Profiles and archives are opened only in this process, never in the desktop process. Standard error capped at 16 KiB; warnings capped at 20 entries of 200 characters. |
| Android metadata | PMTiles header must be 127 bytes, version 3, gzip/gzip/MVT; metadata at most 16 MiB with offsets inside the file; logo index at most 2000 pictures of at most 256 KiB each. |
| Style (APK-bundled) | `VectorStyle.build` rejects any style that has a sprite, a glyph URL other than the bundled asset path, more than one source or a source other than `map`, a `tiles` list, or a layer on another source. The package path must match `/[A-Za-z0-9._/-]+\.pmtiles` and contain no `..`. |
| Known gap | The tablet reads JSON responses whole (`body.string()`) without an explicit size cap. The server only sends small bodies; a hostile server would have to hold the pinned key first. |

## 7. Map package integrity and download

- The [build job](../crates/companion-service/README.md#map-build-job) publishes the manifest last, so a half-published map is never listed. The [LAN API](protocol/lan-api-v1.md#4-endpoints) specifies download and resume responses.
- The tablet checks free space first, checks the `ETag`, the status (200 or 206), the exact `Content-Range` and `Content-Length`, refuses bytes beyond the declared size, writes `<sha256>.pmtiles.partial`, verifies size and SHA-256, and only then renames to `<sha256>.pmtiles`. The manifest is written through a temporary file and rename.
- Opening a saved map re-checks size and SHA-256 again; a mismatch deletes the file and reports it as damaged. The PMTiles metadata must also agree with the manifest (schema version, format, map id, source map id, profile id and name).
- See the [offline library](../apps/android/README.md#6-offline-map-library) for storage and cleanup.

## 8. Plugin installer

The installer copies the bundled `cabpilot_telemetry.dll` into the game's plugin folder when the user clicks Install or Update, and takes it out on Remove. These are the only writes outside CabPilot's data folder.

- The source is the DLL beside the running executable; it must be a regular file of at most 16 MiB. Nothing is downloaded.
- It is refused while the game runs.
- The new file's SHA-256 is checked before and after it is moved into place, and a failure puts the old file back.
- The Remove plugin button in Settings deletes that file, and what an interrupted install left beside it (`.new`, `.bak`), after a question. It too is refused while the game runs, and touches no other file.

How the game is found, the states and the steps are in [Plugin installer](../crates/companion-service/README.md#plugin-installer).

## 9. Game content and licensing

- CabPilot is GPL-3.0-or-later. Dependencies must be GPLv3-compatible; `cargo deny check` and the Gradle license report (`checkLicense`) are the gates.
- Maps, road data, icons and company logos come from the player's own installation. They are extracted on the player's PC into the player's own map package and copied only to that player's own tablet. They are not uploaded anywhere and not committed to the repository.
- Never commit game archives, mod content, extracted maps, textures, logos or recordings made from them.
- Telemetry uses the official SCS Telemetry SDK (MIT notice kept in `crates/scs-sdk-sys`). The GPL plugin may be loaded into the games under [PLUGIN-EXCEPTION.txt](../PLUGIN-EXCEPTION.txt).
- Personal data (profile names, device names, addresses, tokens, pairing links, keys) is never committed and never written to logs. Test data uses placeholders.

## 10. Verification

See [Testing](testing.md) for loopback and cross-language coverage and independent checks. Pinning and pairing have not undergone a formal security review.
