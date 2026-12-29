# Security

CabPilot sends live truck data from the player's PC to the player's own Android device (a phone or a tablet, "the device" below) over a private network. There is no account, no cloud and no analytics. The PC listens only on private-network addresses, over TLS, and a device gets in only with a one-time QR secret and a click on the PC.

This page has the threats, the rules and the limits that protect against them. The messages themselves are in the [LAN API](protocol/lan-api-v1.md) and the [map package format](protocol/map-package.md). Pinning and pairing have had no formal security review; what the tests cover is in [Testing](testing.md). To report a vulnerability, see the [security policy](../SECURITY.md).

## 1. Threat model

| Threat | What bounds it |
|---|---|
| Another device on the network calls the API | Everything but `server/info` and `pair` needs a token of a paired device. |
| Someone guesses the pairing secret, or photographs the QR code | The secret is random, works once, for 2 minutes and a few attempts, and the user still has to allow the device on the PC ([3](#3-pairing-and-device-tokens)). |
| A fake server poses as the PC | The device accepts one public key, the one from the QR code. Another key is a hard stop, not a retry. |
| A device token is stolen | Removing the device on the PC closes its streams at once and ends the token. The PC stores only a SHA-256 of it. Until then the thief can also press the game's buttons ([below](#the-button-box)); one switch in the desktop's Settings ends that for all devices. |
| Traffic from outside the private network | The server neither listens on nor accepts other addresses ([4](#4-network-exposure-and-access-control)). There is no port forwarding, relay or WAN path. |
| Malformed or hostile request, archive, profile, log or map | Hard limits on size, count and time; no name from a file or request is used as a path unchecked ([6](#6-untrusted-input)). |
| A damaged or swapped update | It comes over TLS from GitHub only, and is installed only if its size and SHA-256 are those GitHub names for the release ([below](#updates)). |
| A damaged or swapped map package | The device checks size and SHA-256 before every use, and that the package agrees with its manifest. |
| A secret leaks through logs, URLs or a backup | Secrets are in none of them ([5](#5-keys-and-stored-secrets)). |

Out of scope (ASSUMPTION: accepted for a home setup with one user): malware that runs as the user of the PC, an attacker already on the PC, and a rooted Android device.

## 2. What CabPilot never does

- **Touch the game's memory.** No scanning, no injection. Telemetry comes only from a plugin for the official SCS SDK, and the companion opens its shared memory read-only.
- **Change the game's data.** Archives, saves, profiles and load order are only read. The one write outside CabPilot's own data folder is its plugin, when the user clicks Install, Update or Remove; [the installer](../crates/companion-service/README.md#plugin-installer) checks the file by SHA-256, puts the old one back on a failure and touches nothing else.
- **Tell a device what is in a save.** When a paired device asks to be led by the checkpoints of the in-game map, the newest save of the running profile is read for them alone. The device names no file or profile; it is told the age of the save and how many checkpoints were taken, and gets the places as its route. The switch **Game checkpoints** in the desktop's Settings, on by default, ends that for all devices: while it is off no save is opened. A file with the switch that cannot be read counts as off.
- **Send free input to the PC or the game.** What a paired device can do in the game is press the buttons of a fixed list, through the SDK's own input API ([below](#the-button-box)). No keyboard or mouse input is made, and no other program is reached.
- **Call home.** Maps, logos, road data and the live data go from the player's PC to the player's own device only. Besides each other the two apps talk to GitHub alone, about [newer versions](#updates), and send nothing of the player's with it.
- **Log secrets or put them in URLs.** Tokens travel only in the `Authorization` header, and the pairing link stays in memory.
- **Install a new version unasked.** It is downloaded and installed only after a click or a tap.
- **Let a device decide what the PC trusts.** Pairing approval, removal, the plugin and updates exist only in the desktop app, not on the LAN server.

### The button box

A paired device may press [buttons of the game](protocol/lan-api-v1.md#53-buttons-of-the-game): lights, brakes, horn, radio, cameras and the like. What bounds it:

| Rule | How |
|---|---|
| A fixed list | A message names a button by its id, and an unknown id is ignored. The shared memory has one counter for each button and no room for anything else. Loading a save is not on the list; quick save is. |
| Paired devices only | The messages go over the stream, which needs a token. Pairing, approval and everything else about the PC stay in the desktop app. |
| One switch | **Button box** in the desktop's Settings, on by default, for all devices. Off lets go of what is held at once. A file with the switch that cannot be read counts as off. |
| Nothing stays down | A held button is let go when its device is silent for 600 ms, its stream ends, the device is removed or the switch goes off, and by the plugin itself when the companion is silent for 500 ms. |
| Not a flood | 120 messages a second for each stream; more are dropped. The plugin passes on at most one change per button and frame. |

On Windows any program of the same user can open that shared memory, as it could press keys. On Linux it is a file as the telemetry's is ([below](#4-network-exposure-and-access-control)): others can read it, only the user can write it.

### Updates

Each app asks the GitHub releases of this repository for a newer version, soon after it starts and then once a day. The switch in its Settings, on by default, ends that; a file with the desktop's switch that cannot be read counts as off. GitHub sees the address of the network and the name `CabPilot`, no version and no identifier.

| Rule | How |
|---|---|
| Where to | HTTPS with the system's trusted certificates, to `api.github.com`, `github.com` and `*.githubusercontent.com` only, redirects included. The address of the file is made from the version, never taken from the answer. |
| What is offered | Only a higher version. A release passes over pre-releases. |
| What is installed | The file with the size and SHA-256 that GitHub's API names for it. Anything else is deleted; an answer without a SHA-256 is refused. |
| Limits | 2 MiB for an answer, 256 MiB for a file |
| Windows | The installer runs for the current user, without administrator rights. |
| Linux | The new AppImage takes the place of the old one in one step, so a cut-off download leaves the old one. |
| Android | Android's installer asks first, and takes only an APK signed with the key of the installed app. |

Known limit: the SHA-256 comes from GitHub too, and the Windows installer and the AppImage have no signature of their own. Whoever can publish a release of this repository can therefore ship an update to PCs. On Android the signing key is needed as well.

## 3. Pairing and device tokens

The steps and the link are in [the LAN API](protocol/lan-api-v1.md#2-pairing). What protects them:

- **One offer at a time**, with 256 random bits, valid for 120 s. A new offer ends the last one. The PC keeps only a SHA-256 of the secret and compares it in constant time.
- **Few attempts.** The first correct one uses the secret up, even if the device is then denied. Five wrong ones withdraw the offer, and one address may make only three.
- **The user decides twice.** On the device they confirm the PC's name and address, also when a link was opened from another app. On the PC they allow or deny the device; no answer in 60 s, a closed dialog or a second device at the same time means denied.
- **Copy pairing link** puts the link on the clipboard, for a device without a camera. Another program may keep it, but the limits above still hold.
- **At most 16 devices.**

| Later | What happens |
|---|---|
| Reconnect | The device tries a discovered address, then the saved one, always with the saved pin. A new address is saved only after a pinned connection worked. |
| New token | Once after the app starts. The old token works until the new one is used, so a lost answer does not lock the device out. |
| Removed on the PC | The streams close and the next request gets `401`. The app stops trying and asks to pair again. |
| Forgotten on the device | The device deletes its token. The PC lists the device until the user removes it there. |
| The PC's key changed | The app stops and asks to pair again. It never trusts a new key by itself. |
| Damaged key or device list on the PC | The service refuses to start and says what to do. It never makes a new key or an empty list silently. To reset the key, delete the `identity` folder in CabPilot's data folder and pair again. |

If a token, pairing link or key ends up in a log, issue or chat, treat it as exposed: remove the device (token), wait 2 minutes (link) or reset the key.

## 4. Network exposure and access control

| Item | Behavior |
|---|---|
| Listens on | Private IPv4 addresses only (10/8, 172.16/12, 192.168/16), checked every 5 s. Loopback only in development builds. |
| Accepts | Loopback, private and link-local peers: also 169.254/16, fc00::/7 and fe80::/10. IPv4-mapped addresses are unwrapped first. |
| At once | 64 connections (more are dropped), 8 live streams, 4 map downloads |
| Timeouts | TLS handshake 10 s, request header 10 s, send 5 s, silent stream 30 s (ping every 10 s) |
| Without a token | 30 requests a minute and 3 wrong pairing secrets in 120 s for each address, then `429`. 1024 addresses are remembered; while all of them are inside their window, a new one is refused. |
| Discovery | mDNS on the server's own interfaces. It is only a hint where to look: the key is still checked on every connection. |

**Firewall.** Windows asks on the first run; allow private networks only. On Linux CabPilot opens no port. On SteamOS 3.9 the Android app connects without any setting; elsewhere allow the TCP port and mDNS (UDP 5353) in the home network.

**Other accounts on a Linux PC** can read the truck's position and speed while the game runs: the shared memory is a file in `/dev/shm`, and Wine makes it with the user's default permissions (0644 in the test container). CabPilot itself takes only a regular file of its own user.

## 5. Keys and stored secrets

| Item | Value |
|---|---|
| TLS | 1.2 and 1.3 (rustls with `ring`), HTTP/1.1 only. 1.2 stays for Android 8 and 9, which have no 1.3. |
| Server key | ECDSA P-256 in a self-signed certificate. The pin is the SHA-256 of its public key, so the certificate's name and dates do not matter. |
| `ring` | Has no post-quantum key exchange and is marked deprecated in rustls. ASSUMPTION: acceptable for a pinned session on a private network. |
| Server key at rest | Windows: DPAPI for the user, an obstacle and not a boundary against programs of the same user. Linux: a plain file only its user can read (0600, in a 0700 folder), like an SSH key. |
| Pin check | `PinnedTrust` trusts one key and no issuer, compares in constant time, and checks again in the hostname verifier. No redirects, no cleartext. |
| Token at rest | AES-256-GCM with a key in the Android Keystore that cannot be exported. If the key is lost the app is unpaired; it never falls back to plain text. |
| Backup | Off for the Android app: no cloud backup and no transfer to another device. |
| Logs | The server's few `tracing` events hold no link or token, and nothing writes them anywhere. Debug output hides both on both sides. |

## 6. Untrusted input

Profiles, saves and archives are opened only in the map-build child process, never in the desktop app or the server. The limits for archives, profiles, saves and the game log are in [Game formats](game-formats.md#limits-for-untrusted-input).

| Input | Limit |
|---|---|
| HTTP body | 4096 bytes |
| WebSocket message or frame | 1024 bytes |
| Device name | 64 characters, stored as 48 without control characters |
| Map manifest | 64 KiB; text 64 characters, map id 200, no control characters |
| Map package on the PC | A regular file (no symlink) of the size in its manifest, checked again when a download starts. An id from a request only picks a listed map; it is never part of a path. |
| Map download on the device | Free space, `ETag`, range and length are checked, extra bytes refused, and the file gets its name only after size and SHA-256 match |
| Map metadata on the device | 16 MiB; 2000 logos of 256 KiB each; heights of 128 MiB, inside the file |
| Map style | Only the bundled one: `VectorStyle.build` refuses a sprite, a glyph or tile URL, or any source but the package and the heights copied out of it |
| Workshop `versions.sii` | 64 KiB |
| Unpacked mod folder | 4,000,000 entries, 32 levels, 512 MiB a file; a link anywhere inside refuses it |
| Plugin file | 16 MiB, a regular file |
| Output of the map-build child | 16 KiB of errors, 20 warnings of 200 characters |

Known gap: the device reads JSON answers whole, without a size limit. A hostile server would first need the pinned key.
