# LAN API v1

The contract between the CabPilot desktop companion and the Android app. The Rust types are in `crates/cabpilot-protocol` (`messages.rs`, `pairing_uri.rs`); this page is what a client implements. The server is `crates/companion-server`; its end-to-end tests are the executable form of this page.

Everything is HTTPS or WSS. There is no plain HTTP, no cloud, no Internet requirement.

## 1. Trusting the server

The server has a self-signed certificate and **no certificate authority vouches for it**. Do not use the system trust store, and never install a trust-all `TrustManager` or `HostnameVerifier`.

Instead the client **pins the server's public key**:

* The pin is the SHA-256 of the certificate's `SubjectPublicKeyInfo` in DER form. On Android that is `SHA-256(chain[0].publicKey.encoded)`.
* The pin arrives in the QR code (`fp`, 43 base64url characters) and is stored with the server's `id`.
* Check the pin inside the TLS handshake, in a `TrustManager` created **for this one server**. Reject the connection if it differs; do not fall back to anything else.
* OkHttp also wants a `HostnameVerifier`. Do not return `true` unconditionally: compare the pin again on the session's peer certificate (the Kotlin `PinnedTrust` does).
* The host name and the certificate dates are **not** meaningful (the certificate is valid 2020 to 2100 and names `cabpilot.local`). Pinning replaces both checks.
* Servers speak TLS 1.2 and 1.3 with an ECDSA P-256 certificate, HTTP/1.1 only. Android 8 and 9 have no TLS 1.3 and negotiate 1.2 (not yet tried on a device with those versions).
* Never send the pairing secret or a token before the pin check has passed. The server test `a_client_pinned_to_a_different_key_is_refused_and_sends_nothing` shows that a failed pin check leaves no application data at all.

The pin changes only when the administrator resets the server identity. A changed pin must never be accepted silently; show "this PC's identity changed" and require pairing again.

## 2. Pairing

1. The administrator clicks "Add device" on the PC. The PC shows a QR code that holds a link and is valid for **2 minutes**.
2. The app scans it, shows the PC's name, and asks the user to confirm.
3. The app opens a pinned TLS connection and calls `POST /api/v1/pair`.
4. The PC shows "Allow *device name*?" and the administrator approves or denies (60 s limit).
5. On approval the response carries a **credential**. The app stores it in Android Keystore-backed storage.

The link:

```text
cabpilot://pair?v=1&id=<serverId>&host=<address>&port=<port>&fp=<pin>&s=<secret>
```

| Key | Meaning |
|---|---|
| `v` | Link version, `1` |
| `id` | Server id, 32 lowercase hex characters |
| `host` | IPv4, `[IPv6]` or host name; where to connect first (it may change later) |
| `port` | TCP port |
| `fp` | The pin, base64url without padding |
| `s` | One-use pairing secret, base64url, 256 random bits |

Unknown keys are ignored. The port is digits only (1 to 65535). The exact accept and reject rules are the 34 cases in `fixtures/pairing-links.json`, which the Rust and Kotlin parsers both pass. The link holds **no permanent credential**, but for its two minutes it is secret: never log it, never put it in a crash report. The secret is consumed by the first correct attempt, even if the administrator then denies the device, and five wrong attempts withdraw the offer. One address may make only three of them (section 4).

## 3. Authentication

Send `Authorization: Bearer <token>` on every request except `server/info` and `pair`. Tokens are `cpt_` plus 43 base64url characters (256 random bits). Tokens are **never** accepted in the URL or query string. The server stores only a hash of each token.

Unauthenticated or wrong credentials give `401` with `WWW-Authenticate: Bearer`. After a `401` the app should stop retrying and ask the user to pair again, because the device may have been revoked.

## 4. Endpoints

| Method | Path | Auth | Purpose |
|---|---|---|---|
| GET | `/api/v1/server/info` | none | `serverId`, `apiMajor`, `schemaVersion`, `displayName`. Nothing else. |
| POST | `/api/v1/pair` | secret | Body `{"secret": "...", "deviceName": "..."}`. Returns `{"deviceId", "token"}`. |
| POST | `/api/v1/session/refresh` | token | Returns a new `{"deviceId", "token"}`. The old token stays valid until the new one is used once, so a lost response does not lock the device out. The Android app does this once after it starts. |
| GET | `/api/v1/game/status` | token | `{"status", "game", "sessionId"}` |
| GET | `/api/v1/telemetry/snapshot` | token | One complete `TelemetrySnapshot` |
| GET | `/api/v1/stream` | token | WebSocket, see section 5 |
| GET | `/api/v1/navigation/route` | token | The current `RouteUpdate` (section 5.1) |
| PUT | `/api/v1/navigation/destination` | token | Body `{"x": 1200.5, "z": -300.25}` in world meters (x east, z south; both finite), with an optional `"label"`: what to call the place (control characters are dropped and it is cut to 100 characters). Answers 204. The route arrives on the stream. The stops on the way are dropped. |
| PUT | `/api/v1/navigation/mode` | token | Body `{"mode": "best"}`, `{"mode": "shortest"}` or `{"mode": "small_roads"}`: what routes should be from now on ([Navigation modes](../navigation.md#navigation-modes)). One for all devices; the PC keeps it. Answers 204, also when it is the mode already. The new mode arrives on the stream at once, and the new route after it. 400 `bad_request` for another mode. |
| POST | `/api/v1/navigation/locate` | token | Body `{"x", "z"}` (world meters). Answers `{"city", "country", "distanceM"}`: the city whose center is nearest to the point (by its names in the route graph) and the country it is in, `distanceM` the straight line to that center. `country` is absent when the map does not say it. It chooses nothing. 400 `bad_request` for a body that is not two numbers; 404 `not_found` when the map has no route data with city names. |
| POST | `/api/v1/navigation/distance` | token | Body `{"x", "z"}` (world meters). Answers `{"roadM", "ferryM", "trainM"?, "timeS"}`: how far the point is from the truck by the route CabPilot would take there, in meters on the map. `roadM` is what is driven, `ferryM` what is on ferry and train lines (0 when there is none); neither holds the other. `trainM` is how much of `ferryM` is on trains; absent when the route data does not say of a line on the way whether it is a ferry or a train. `timeS` is the time of the whole. It chooses nothing. 400 `bad_request` for a body that is not two numbers; 404 `not_found` when the truck's place is not known, the map has no route data, or no road leads there. |
| POST | `/api/v1/navigation/stops` | token | Body `{"kind": "fuel"}`, `{"kind": "rest"}`, `{"kind": "repair"}` or `{"kind": "garage"}`. Answers `{"stops": [{"x", "z", "timeS", "way"}]}`, at most 5, the quickest to reach first: `way` is how far it is (as for `distance`) and `timeS` the time of CabPilot's route. It chooses nothing; the device sends the one the driver picks to `PUT /api/v1/navigation/destination`. 404 `not_found` when the truck's place is not known, the route graph has no stops of that kind, or none can be reached. |
| POST | `/api/v1/navigation/checkpoints` | token | No body. Leads by the checkpoints of the in-game map, as the newest save of the running profile has them, in place of the chosen point and the stops ([Destination](../navigation.md#destination)). Answers `{"savedAgoS", "taken", "offMap", "leftOut"}`: the seconds since that save, how many are led to (the destination among them), how many have no road of the map near them, and how many were too many for one route. With `taken` 0 nothing changes. The route arrives on the stream. One save is read at a time; a second request waits. 403 `checkpoints_off` when the administrator switched this off; 404 `not_found` when no save can be read, or the map has no route data. |
| POST | `/api/v1/navigation/search` | token | Body `{"query": "stokes lyon"}`, at most 64 characters. Answers `{"places": [{"kind"?, "name", "city"?, "x", "z", "way"?}]}`, at most 30, best first; `kind` is `"dealer"` or `"landmark"` and absent for a city or a company's depot (a client treats a kind it does not know as unnamed); `city` is absent for a city itself, and the nearest one for a dealer or landmark; `way` is how far it is (as for `distance`; absent when the truck's place is not known or no road leads there). An empty query or no match gives an empty list. 404 `not_found` when the running map has no route graph with names. |
| DELETE | `/api/v1/navigation/destination` | token | Forget the chosen point and the stops on the way (204, also when there is none). The job's destination leads again. |
| POST | `/api/v1/navigation/via` | token | Body `{"x", "z"}` in world meters, with an optional `"label"` (as for the destination) and `"kind"` (`fuel`, `rest`, `repair` or `garage`: what the driver does there). A stop to make before the destination, after those already there; with no destination the last stop is it (204). The same point as the last stop again adds nothing. 409 `too_many_vias` when there are 3 already; 400 `bad_request` for a malformed body. |
| DELETE | `/api/v1/navigation/via/{id}` | token | Leave out the stop with this `id` (from the `vias` of the route; 204, also when it is gone). |

Map endpoints (all need a device token; format in `map-package.md`):

- `GET /api/v1/maps` returns `{"maps":[{mapId, schemaVersion, sourceMapId, profile, game, module, packageSize, sha256}]}`. `schemaVersion` is the package format, 1 for the vector `.pmtiles` of `map-package.md`; a client that does not know the number skips the entry. Only `.pmtiles` files whose manifest's own `schemaVersion` is 1 are listed. Only maps whose package exists at the size its manifest states are listed. `sourceMapId` identifies the loaded map inputs, not the package build settings; `profile` (`{id, name}`) is the game profile the package was built for. A manifest that lacks either is not listed. Telemetry snapshots carry optional `sourceMapId` and `profile` (the profile that is running) when the desktop has sufficient session-bound evidence; they have no package id. A client may open the saved map whose `profile.id` equals the snapshot's; the live marker still needs `sourceMapId` to match.
- `GET /api/v1/maps/{mapId}/manifest` returns the manifest JSON as written by the builder.
- `GET /api/v1/maps/{mapId}/package` returns the package. The ETag is the quoted SHA-256. One `Range: bytes=a-b` (also `a-` and `-n`) gives 206; `If-Range` with another ETag gives the whole file; several ranges or an unreadable header give the whole file; a range outside the file gives 416 (`range_not_satisfiable`); `If-None-Match` with the ETag gives 304. At most 4 downloads run at once; more get 503 (`too_many_downloads`). A package replaced after listing gives 409 (`map_changed`).

The id only selects among listed maps and is never used as a path. Known limit: a client that stalls without closing its connection holds a download slot until the connection fails. There is deliberately **no** endpoint to start pairing, approve, list or revoke devices, or manage the plugin; those exist only inside the desktop app.

Every response has `Cache-Control: no-store`. Request bodies are limited to 4 KiB (`413` beyond that).

The two routes that need no token are limited per address: 30 requests a minute for both together, and 3 wrong pairing secrets in 120 s. Over either, the answer is `429` (`too_many_requests`) and the secret is not looked at; a later request is taken once the window has passed.

Errors are JSON `{"code": "...", "message": "..."}`. Clients switch on `code` and ignore `message`; unknown codes are generic failures.

| `code` | HTTP | Meaning |
|---|---|---|
| `unauthorized` | 401 | Missing, wrong or revoked credential |
| `pairing_unavailable` | 403 | No pairing is open, it expired, was used, or was withdrawn after wrong attempts |
| `pairing_rejected` | 403 | The secret was wrong |
| `pairing_denied` | 403 | The administrator denied the device, or did not answer in time |
| `too_many_devices` | 403 | The PC has as many paired devices as it can (16); one must be removed there first |
| `bad_request` | 400, 413 | Malformed body or fields |
| `too_many_connections` | 503 | Too many open streams (limit 8) |
| `not_found` | 404 | No such endpoint |
| `checkpoints_off` | 403 | Leading by the checkpoints of the game is switched off on the PC |
| `too_many_vias` | 409 | The route has as many stops as it can (3) |
| `too_many_requests` | 429 | Too many requests without a token from this address; wait |
| `range_not_satisfiable` | 416 | The `Range` of a package download lies outside the file |
| `too_many_downloads` | 503 | Too many package downloads at once (limit 4) |
| `map_changed` | 409 | The package was replaced after it was listed; list the maps again |
| `internal_error` | 500 | Server failure; try again later |

## 5. Stream

`GET /api/v1/stream` with the `Authorization` header (OkHttp supports headers on WebSocket requests) upgrades to a WebSocket. All messages are JSON text with a `type`:

| `type` | When |
|---|---|
| `hello` | First message: `schemaVersion`, `serverId`, `deviceId`, and `guidance`: `true` when this server sends turn-by-turn guidance, section 5.4. Without it the PC is too old for that, and a client says so instead of showing nothing |
| `game.status` | Right after `hello`, and whenever status, game or session changes |
| `telemetry.snapshot` | Right after `hello`, then whenever a new frame arrived, **at most 20 per second** |
| `navigation.route` | Right after `hello`, then whenever the CabPilot route changes (not at 20 per second): a `RouteUpdate`, section 5.1 |
| `controls.status` | Right after `hello`, and whenever it changes: whether the game's buttons can be pressed, section 5.3 |
| `bye` | The server is closing this stream on purpose (`reason: "revoked"`); the close frame follows |

A slow client is not queued: it receives the newest state and skips the ones in between. `sequence` increases within a session, so gaps mean coalescing, not lost state.

**Sequence and connections.** Frames are ordered within one connection. When a client reconnects it must start a new sequence baseline and accept the first frame whatever its `sequence`: the PC may have restarted and counted from the start again in the same `sessionId`. Before the first game frame arrives the server reports `gameStatus: "disconnected"` in session `"none"`; the change from `none` to the real session is normal, not a restart.

The client may send pings, and presses of buttons (section 5.3); the server ignores any other text. The server pings every 10 seconds and drops a connection that stays silent for 30 seconds.

**Staleness** is the client's decision, on the client's own clock: if no new snapshot arrives for about one second, treat the data as stale. Do not compare `timestampMs` with the Android device's clock. When the PC itself notices the game went quiet it sends a snapshot with `gameStatus: "stale"`.

**Sessions.** `sessionId` changes when the game or plugin restarts. Within one connection, drop a `sequence` that goes backwards in the current session; the same `sequence` is accepted because the PC repeats the last frame with `gameStatus: "stale"` when the game goes quiet.

### 5.1 The CabPilot route

The game's own GPS route and the waypoint a player puts on the in-game map are **not** readable while the game runs (the telemetry SDK exposes only the distance, time and speed limit of it); the checkpoints can be read from a save (`/api/v1/navigation/checkpoints`). CabPilot therefore works out its own route, which can differ from the game's, on the PC from a route graph built beside the map package (`<package>.cabroute`, never listed as a map). It leads to the destination of the player's job (the plugin reads the job's destination city and company ids, and the stops of a coach job) or to a point chosen on a device; **a chosen point wins over the job**.

`navigation.route` (and `GET /api/v1/navigation/route`) carries a `RouteUpdate`:

| Field | Meaning |
|---|---|
| `revision` | Grows with every change |
| `status` | `idle` (no destination), `ready` (the line is there), `no_route` (no road from here to there), `no_route_data` (the map the game runs has no route graph on the PC: build it again). Unknown values are treated as no route |
| `mode` | The navigation mode: `best`, `shortest` or `small_roads`, in every status. A client takes an unknown one as a mode it cannot name, and an absent one as a server that has no modes |
| `destination` | `{x, z, source, label?}`; `source` is `job` or `user`; `label` is made from the game's ids and is not the player's language |
| `line` | `[x0, z0, x1, z1, ...]` in world meters, empty unless `ready`. Point spacing varies. The server starts with a 2 m simplification tolerance and targets at most 6,000 points; the line can exceed that target |
| `lengthM`, `timeS` | The whole route, when `ready` |
| `ferryLengthM` | How much of `lengthM` is on ferry and train lines, in the same meters on the map; `0` when there is none. Absent unless `ready` |
| `trainLengthM` | How much of `ferryLengthM` is on trains; absent as `trainM` of `/navigation/distance` is |
| `stretches` | Optional, left out when it is plain road all the way. Where `line` passes through something that is not plain road, in order along the route: `[{kind, firstPoint, lastPoint, exit?, offPoint?, bendRad?, train?}]`. The junctions of one crossing are one. `kind` is `junction`, `roundabout`, `line` (a ferry or train line: `train` says whether it is a train, and is absent when the route data does not) or `u_turn` (the turn round where a road ends in nothing); an unknown kind is skipped. `firstPoint` and `lastPoint` are **indices of points of `line`** (not meters), so they stay right however the line was thinned; the line always keeps those points. Of a junction more than 60 m long that has a `bendRad`, `firstPoint` is where the route turns in it. `exit` is for a roundabout: the exit it takes, 1 being the first after the entry; left out when unknown. `offPoint` is for a roundabout too: the point of `line` where the route turns off it, between the other two; left out when unknown. `bendRad` is how far the road bends over it, from 30 m before to 30 m after, in radians, positive to the right; where a loop leaves an interchange to the side opposite to that, over the first 60 m of the loop. A junction has it only where the route turns there, a roundabout always: a client tells of a turn at the junctions that have it and at no other |
| `forks` | Optional, left out when there are none. Where the route takes one side of a split of the road or goes straight on over a crossing: `[{point, side, exit?}]`, `point` an index of a point of `line` (kept by the thinning) and `side` `left`, `right` or `straight`; an entry with an unknown side is skipped. `exit` is `true` where the route leaves a motorway or another large road that goes on without it, and left out otherwise. A client that does not know the field loses only these |
| `lights` | Optional, left out when there are none. Where the route comes to a traffic light: indices of points of `line` (kept by the thinning), in order. Only that there is a light: its color and timing are not known |
| `lanes` | Optional, left out when there are none. The lanes into a junction or roundabout where not every one leads on along the route, in order: `[{point, lanes: [{ways, use?}]}]`. `point` is the index of the point of `line` where it begins, or where the route turns in it when that is the `firstPoint` of its stretch: then without the ways that leave it before (kept by the thinning). `lanes` goes from left to right as the driver sees them, 2 to 8 of them. `ways` lists the directions a lane leads in, from left to right: `sharp_left`, `left`, `slight_left`, `through`, `slight_right`, `right`, `sharp_right`, `u_turn`; an unknown one is left out of the arrow, and the list is empty when the lane leads nowhere. `use` is `true` on the lanes to be in and left out on the others. Which lane the truck is in is not known |
| `vias` | Optional, left out when there are none. The stops still to make before `destination`, in order: `[{id, x, z, label?, kind?, point?}]`. `line`, `lengthM` and `timeS` go by way of all of them; `point` is the index of the point of `line` where a stop is reached (kept by the thinning), absent unless `ready`. An unknown `kind` is a stop of no known kind. A client that guides should do so along the line up to the first stop only: the line can come back over the same road, and a new `navigation.route` without the stop follows when it is reached |
| `trip` | The trip the route is a part of, when `ready`; a server that knows no trips leaves it out: `{doneM}`, what had been driven of it when this route began, in the meters of `lengthM`. So the share done is `(doneM + lengthM - remainingDistanceM) / (doneM + lengthM)`. How it is counted is in [The trip](../navigation.md#the-trip) |

### 5.2 Progress and the job in a snapshot

Progress rides in every snapshot as `route`; use it only when its `revision` equals the route's. Fields marked `?` can be absent.

| Field | Meaning |
|---|---|
| `revision` | The `RouteUpdate` this is measured on |
| `remainingDistanceM`, `remainingTimeS` | To the destination, by way of the stops. Meters on the map: the game's `navigation.remainingDistanceM` is what its dashboard shows, many times more |
| `ferryDistanceM` | How much of `remainingDistanceM` is on ferry and train lines still ahead, in the same meters, so what is left to drive is the difference |
| `trainDistanceM?` | How much of `ferryDistanceM` is on trains; absent when the route data does not say |
| `viaDistanceM?`, `viaTimeS?` | To the first stop; left out when there is none ahead |
| `viaFerryDistanceM?`, `viaTrainDistanceM?` | As `ferryDistanceM` and `trainDistanceM`, of `viaDistanceM` |
| `crossingDistanceM`, `crossingTimeS` | The ferry and train lines still ahead, together, as the game counts them (the scale of `navigation`, not meters on the map): `0` when there is none, `null` when the route data does not have them |
| `offRouteM` | How far the truck is from the line |
| `arrived` | The truck is at the destination (not at a stop) |

What to do next along the route is beside it, as `guidance` (section 5.4).

`tripWarnings?`, beside `route`, lists what does not last to the destination of the job: `deadline`, `sleep` or `fuel` ([when](../navigation.md#distance-and-time-on-the-panel)). It is absent when there is nothing to warn of. A client leaves out one it does not know.

The snapshot also carries `job`, absent when the PC cannot read one:

- `destinationCity?`, `destinationCompany?`, `sourceCity?`, `sourceCompany?`: the game's own ids, such as `lyon`;
- `destinationCityName?`, `destinationCompanyName?`, `sourceCityName?`, `sourceCompanyName?`: their names in the game's language;
- `deliveryTimeMinutes?` (read against the snapshot's `gameTimeMinutes`, the game's clock; absent for a job without a deadline), `cargoLoaded?` (false while the load is still to be picked up at the source), `cargo?`, `cargoMassKg?`, `income?`, `plannedDistanceKm?`;
- `coach?`, only for a coach job: `{stops: [...], next}`, its stops in order and the index of the one being driven to. The fields above are then about the current stage. The fields of a stop are in [Coach jobs](../telemetry.md#coach-jobs).

`passengerSatisfaction?`, beside `job`, is a share from 0 to 1.

The other fields of a snapshot, among them `damage` and `events`, are in [the data model](../telemetry.md#normalized-data-model).

The PC reroutes by itself when the truck has been more than 45 m from the line for 2 s, and clears a chosen point on arrival. A client draws the line only while the snapshot's `sourceMapId` is the one of its package, and may offer `PUT` for a press and hold on the map.

### 5.3 Buttons of the game

A paired device can press buttons of the game, such as the lights or the horn. It sends, as text on the stream:

```json
{"type": "controls.input", "button": "horn", "action": "press"}
```

| `action` | Meaning |
|---|---|
| `press` | The button goes down |
| `hold` | It is still down. Send it every 200 ms while the finger stays: after 600 ms without a word the PC lets go. It never presses, so a button let go during a gap in the network stays up until the next `press` |
| `release` | The button goes up |

`button` is an id of the fixed list in [`button-box.json`](fixtures/button-box.json), which also names the game's mix. Nothing answers a press: the effect shows in the next snapshots, for what the game tells of (`vehicle`). A button that is not known, or cannot be pressed now, is ignored, as are messages over 120 a second. When the stream ends, everything it held is let go; a button that two devices hold goes up with the last.

`controls.status` has the `state`:

| `state` | Meaning |
|---|---|
| `ready` | Presses reach the game |
| `off` | Switched off in the desktop app |
| `no_game` | No game is running |
| `plugin_outdated` | The game runs a plugin that has no buttons |
| `inactive` | The game does not take presses now, for example while it loads |

A client treats an unknown `state` as one in which nothing can be pressed. A PC that does not send `controls.status` has no buttons.

### 5.4 Turn by turn

A snapshot carries `guidance` while the truck is on the CabPilot route or on its way to where it begins: what to show and say now. It is absent without a route, and while the truck is off it. The PC decides what comes next and when to say it ([Turn by turn](../navigation.md#turn-by-turn)); the words, the units and the voice are the client's. It leads to the first stop on the way when there is one.

```json
"guidance": {
  "revision": 3, "turn": "exit_right", "distanceM": 280.5,
  "then": {"turn": "keep_left"},
  "cues": [{"sequence": 7, "turn": "exit_right", "inMeters": 300, "then": {"turn": "keep_left"}}]
}
```

| Field | Meaning |
|---|---|
| `revision` | The `RouteUpdate` this is measured on |
| `turn` | What comes next: `left`, `right`, `slight_left`, `slight_right`, `sharp_left`, `sharp_right`, `u_turn`, `roundabout`, `ferry`, `train`, `crossing` (board one of the two, not known which), `keep_left`, `keep_right`, `exit_left`, `exit_right`, `straight` (over a crossing) or `arrive` (at the destination or the next stop). A client shows an unknown one as a turn it cannot name, never as the arrival |
| `exit?` | For a roundabout, the exit to take, 1 being the first after the entry; left out when unknown |
| `distanceM` | Along the route to it, in meters on the map. On a roundabout to its exit, and `0` from a ferry's or train's terminal until the truck is over |
| `lightDistanceM?` | Along the route to the next traffic light, while one is near |
| `lanes?` | The lanes to choose from there, once it is near, as the `lanes` of an entry in section 5.1 |
| `laneChoice?` | Those of `lanes` to use in a few words, `{side, count}` as in a cue; left out when they do not lie together |
| `arrow?` | Which direction of those lanes is the way through a roundabout. For any other turn it is those to the side of `turn` |
| `then?` | `{turn, exit?}`: what to do right after it, when the two are close |
| `cues?` | The announcements that still hold, oldest first |

A cue is `{sequence, turn, exit?, inMeters?, lanes?, then?, leaveNow?}`:

- `inMeters` is the distance to say; without it the turn is said plainly.
- `lanes` is `{side, count}`, with `side` `left`, `middle` or `right`: "use the two left lanes". A client leaves out one with an unknown `side`.
- `leaveNow` is `true` right before the exit of a roundabout. It is worth nothing late, so it cuts off what is being said.

A cue stays in the snapshots until another of the same turn takes its place or the turn is passed, because a slow client skips snapshots. **Say each once:** those with a `sequence` greater than any seen before on this connection, oldest first. The numbers start over when the PC restarts, so each connection starts over too. What the first snapshot after `hello` carries was said before and is only noted, also when that is nothing.

## 6. Data conventions

Defined in `messages.rs`; fixtures live in `docs/protocol/fixtures` (`api-messages.json`, `pairing-links.json`, `server-certificate.json`, `discovery-records.json`, `button-box.json`, `heading-convention.csv`) and are read by both the Rust and the Kotlin tests. A client must ignore unknown JSON fields, treat an unknown `gameStatus` or `game` as `unknown`, and skip an unknown stream message `type` instead of failing.

* Absent values are JSON `null`, never `0`. Navigation channels are `null` while the game has no route.
* Units: metres, metres per second, litres, kilometres, radians. Negative gear is reverse.
* World position is `x` east, `y` up, `z` **south**.
* `headingRad` is in `[0, 2*pi)`, **counterclockwise from north** (0 north, pi/2 west, pi south, 3pi/2 east). Forward travel in world axes is `(east, south) = (-sin(h), -cos(h))`. Rust and Kotlin both check the convention against the real-drive [heading fixture](fixtures/heading-convention.csv); see [test coverage](../testing.md#rust-and-kotlin-fixtures).
* `odometerKm` is the game's own number and is **not** the distance between positions (observed about 2.7 to 3 times larger).
* `gameStatus`: `disconnected` (no plugin), `stale`, `paused`, `driving`, `unknown`.

## 7. Network behavior

* The server listens only on private IPv4 addresses (10/8, 172.16/12, 192.168/16) and accepts only private, link-local or loopback peers. It never listens on a public address and never opens a router port.
* **The desktop app follows the PC's network.** Every 5 seconds it compares the private IPv4 addresses with what the server is bound to; on a change it restarts the server on the new addresses and announces again. With no private address, or with the port in use, the app says so and keeps trying. Open streams are closed by a restart and the client reconnects.
* Default port `47890`.
* The first time a new program listens on the network, Windows Firewall asks the user to allow it for private networks. Do not tell users to turn the firewall off.

## 8. Discovery (mDNS)

So that a paired device can find the PC again after its address changes, the PC announces itself with DNS-SD over mDNS on the interfaces it serves on:

| | |
|---|---|
| Service type | `_cabpilot._tcp.local.` |
| Instance name | the PC's display name (control characters and dots removed, at most 63 bytes) |
| Host | `cabpilot-<first 8 characters of the server id>.local.` |
| Port | the server's port |
| TXT `v` | `1` |
| TXT `id` | the server id: 32 lowercase hexadecimal characters |

**An announcement is a hint, never trust.** It carries no key and no secret, and anyone on the network can announce any id. A client uses it only to learn where to try, and still connects with the key pin it saved at pairing, so an impostor fails the handshake before any token is sent.

A client accepts an announcement only if `v` is exactly `1` and `id` is well formed (unknown extra keys are ignored); both languages implement this and read `fixtures/discovery-records.json`. Pairing never depends on discovery: the pairing link carries the address, and the manual address field still works where multicast is blocked.

The Android app, when no saved address works, listens for about 3 seconds (once per round of attempts), keeps only announcements with the paired PC's id **on a private IPv4 address** (10/8, 172.16/12, 192.168/16), tries that address first with the old one as a fallback, and saves the new address only after a pinned connection to it worked.

## 9. Android specifics

* **Android 17 (API 37) local network permission.** An app that targets API 37 is blocked from the local network unless it declares `ACCESS_LOCAL_NETWORK` and the user grants it at runtime. Without it, connections hang until they time out. Ask before the first connection and continue the action once granted; tell the user plainly if they decline.
* **Opening a link.** The app registers the `cabpilot://pair` scheme, so tapping a pairing link (for example from the camera app) opens the confirm screen. The app never acts on a link without the user pressing Pair, and shows the PC's name and address first.
* **Discovery needs the same local network permission** and uses `NsdManager`. The emulator's NAT does not receive the PC's multicast, so discovery can only be checked on a real network.
* **Emulator.** The emulator reaches the PC's loopback as `10.0.2.2`, so a link made for `127.0.0.1` needs its host replaced (the onboarding screen has a PC address field for that).
