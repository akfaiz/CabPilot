---
name: e2e-android
description: Run the CabPilot Android app end to end on an emulator or device against the real Rust LAN server, with a real map region and a truck driving a long real route. Use when asked to test, verify, screenshot or check a change in the running app (map screen, overlays, navigation, search, stops, pairing, map download, text size, dark theme), or before saying an Android or server change works.
---

# End-to-end test of the Android app

The unit suites (`./gradlew :core:test :app:testDebugUnitTest :app:lintDebug`, `cargo test --workspace`) do not draw a
screen. This skill runs the real server and the real app together and looks at what the driver sees. Run it after a UI
change, a protocol change, or a change to navigation or map building, and report only what you looked at.

## What you start, and what you stop

Start only these, and stop only these at the end, by what you started (never by a broad name or another user's
process): the emulator, the example server (`serve`), and temporary emulator settings. Never leave the emulator on a
changed screen size, density, font scale or night mode.

## 0. Pick the data

| Need | Data | Server flags |
|---|---|---|
| Quick: pairing, markers, a tiny road | synthetic | `--synthetic-drive --synthetic-map --synthetic-route` (add `--loopback`) |
| Long real road, real stops, cities, countries, junctions | the real region in `local/fixtures/real-region` (build it first, step 0b) | `--real-map local/fixtures/real-region --drive-from -31140,-5505 --drive-to -20545,-9305` |

Prefer the real region for anything about navigation, stops, search, turn cards or the popups: the synthetic road is
one straight line. Points in the region: Calais `-31140,-5505`, Lille `-26839,-2930`, Brussels `-23504,-3583`,
Antwerp `-22265,-6197`, Rotterdam `-20545,-9305`. `--drive-kmh N`, `--low-fuel` (the game's low-fuel warning) and
`--break-soon` (a break within the hour) turn the reading red, or offer a stop on the map where its widget is hidden; `--job` or `--coach` gives a made-up cargo or coach job; `--lights` works the lamps, engine brake and retarder and fills the small gauges of the dashboard, `--faults` lights every warning. In the synthetic data, the
city is Lyon and the company is Tradeaux.

### 0b. The real region must exist

It is game data, built per machine and ignored by git. Check:

```sh
ls local/fixtures/real-region/        # region.pmtiles, region.pmtiles.manifest.json, region.pmtiles.cabroute
```

If any of the three is missing, build it by "Building the real map region" in `docs/development.md`: a scratch profile,
`map-build build ... --bounds -33000,-13000,-17000,0`, then `map-check clip-graph`, then
`cargo test -p map-route --test real_region`. It needs the game on this machine; if it is not here, use the synthetic
data instead and say the real region was not tested. Never commit it, and do not copy it out of `local/`.

## 1. Build

```sh
cargo build -p companion-server --example serve
cd apps/android && ./gradlew.bat :app:assembleDebug --console=plain -q      # ./gradlew on other systems
```

The APK is `apps/android/app/build/outputs/apk/debug/app-debug.apk`.

## 2. Boot a device

Use a device already running, or boot one. `mobile_list_available_devices` (the mobile MCP) gives the device id to pass to
every call; do not assume a name, it differs per machine.

```sh
export ANDROID_HOME=${ANDROID_HOME:-$HOME/AppData/Local/Android/Sdk}; export PATH="$PATH:$ANDROID_HOME/platform-tools"
"$ANDROID_HOME/emulator/emulator.exe" -list-avds
(nohup "$ANDROID_HOME/emulator/emulator.exe" -avd <avd> -no-snapshot-save -no-audio > /tmp/emu.log 2>&1 &)
adb wait-for-device; until [ "$(adb shell getprop sys.boot_completed | tr -d '\r')" = 1 ]; do sleep 3; done
adb install -r apps/android/app/build/outputs/apk/debug/app-debug.apk
```

Layouts to cover (the app switches at 600 dp of width):

| Layout | Command |
|---|---|
| Wide (tablet, landscape) | `adb shell wm size 1920x1080` (`Small_Tablet` is 1920x1200, also wide) |
| Narrow (phone, portrait) | `adb shell wm size 1080x1920; adb shell wm density 420` |
| Phone on its side | `adb shell wm size 1920x887; adb shell wm density 361` |
| Small phone | `adb shell wm size 1080x1920; adb shell wm density 480` |
| Large text | `adb shell settings put system font_scale 2.0` (restore `1.0`) |
| Dark | `adb shell cmd uimode night yes` (restore `no`) |

Restore with `adb shell wm size reset; adb shell wm density reset; adb shell settings put system font_scale 1.0;
adb shell cmd uimode night no`. After a size change wait a few seconds before the next screenshot.

## 3. Start the server

```sh
(nohup ./target/debug/examples/serve.exe --loopback --auto-approve-for-testing --print-link \
  --real-map local/fixtures/real-region --drive-from -31140,-5505 --drive-to -20545,-9305 \
  --data-dir target/e2e-data > /tmp/serve.log 2>&1 &)
sleep 6; grep -E "real drive|rror|listening" /tmp/serve.log        # "real drive: 16.9 km ..." means it is up
```

- `--data-dir target/e2e-data` keeps the server's identity, so a device paired once stays paired across restarts. With
  no data dir, or after deleting it, the identity changes and the app says "This PC's identity changed": clear the app
  data and pair again.
- `--auto-approve-for-testing` only with `--loopback`, never on a network you do not control.
- The first answer for "nearest stops" on a debug build can take several seconds.

## 4. Pair and get the map

The pairing link holds a one-use secret: read it from the log, use it, and never print it in your answer, a commit, a
doc or a test.

```sh
grep -o -m1 'cabpilot://[^ ]*' /tmp/serve.log | sed 's/127\.0\.0\.1/10.0.2.2/' > /tmp/link.txt     # emulator reaches the PC at 10.0.2.2
adb shell pm clear com.akfaiz.cabpilot
adb shell am start -a android.intent.action.VIEW -d "'$(cat /tmp/link.txt)'" com.akfaiz.cabpilot
```

Then in the app: **Pair with this PC** (the server approves at once), wait on the Maps screen until the map is listed
"Matches the map in your game", **Download**, and wait until the map screen opens (about 10 to 30 s; Refresh and
Settings are greyed while it downloads). The first tap on Download can be lost: if the screen is unchanged after a few
seconds, tap again.

## 5. Look at it

Use `mobile_list_elements_on_screen` for refs and labels, `mobile_take_screenshot` (`maxSize` 800 to 1000) to judge how
it looks. Refs go stale after any screen change: list again before tapping. The status chip's width changes with its
words ("Live", "Game paused"), so tap buttons by ref or label, not remembered coordinates. Animations take about a
second: take a second screenshot before calling something cut off.

Checklist, for what the change touches (say which you did not check):

1. **Map and truck**: the truck follows on real roads at the set speed, road shields and buildings draw, the truck
   is not under a card; the readings show the speed, the limit sign, the gear and the fuel, in every
   layout (Settings, Screen style: Digital, Panel, LCD, Minimalist and Classic). For the dashboards (Modern, Retro, Road
   signs, VFD and Cockpit) look too with `--lights` and `--faults`; they always turn the screen on its side.
2. **Long press** a road: a popup over the pin says "Dropped pin", the city and country ("Near Lille, France"), the
   distance by road (a ferry or train apart: "3.3 km road + 2.7 km train"), and **Navigate here**. A tap on the
   map closes it.
3. **Navigate panel** (search button): "Find nearby" Gas station / Rest stop / Repair shop / Garage, a busy bar, then the popup
   "1 of N" with Previous/Next, the camera flying between them, the pin kept clear of the panel and the dials; Back closes
   the popup; the close button closes the panel. Search a city or company ("rotterdam", "lille"): the camera jumps and a
   popup with **Navigate here** opens.
4. **Navigate here**: a route draws in the app's colors, the turn card shows a distance in full (never "13" for 130 m)
   and a maneuver, the arrival card shows the time, distance and the destination, the voice and clear buttons work.
   Roundabouts show their exit number.
   With a route, the popup of another place also has **Add stop**: the line goes by way of it, the arrival card names it
   first, and a press on that card lists the stops with a button to remove each.
5. **Warnings**: with `--low-fuel` the fuel is red and opens to a gas station; with `--break-soon` the rest card is red and opens to a
   rest stop. With the widget hidden, a button on the map offers the stop instead.
6. **Layouts**: wide and narrow; a phone on its side and a small one with a route, `--low-fuel` and `--break-soon` at once
   (turn card whole, no button over another, popup clear of the readings); large text (2.0: nothing cut, dials and arrival whole, buttons clear of them); dark theme.
7. **Link loss**: stop the server (see below) and look at the status chip ("Connecting..."), the "waiting for your
   truck's position" banner and the dimmed figures; start it again and see it recover.
8. **Crashes**: `adb logcat -d -s AndroidRuntime:E | tail` after the run; a crash is a failure.

For a change in what the app says, check every language (English, Indonesian, German, Brazilian Portuguese) for the strings you touched.

## 6. Clean up

```sh
adb shell wm size reset; adb shell wm density reset; adb shell settings put system font_scale 1.0; adb shell cmd uimode night no
adb emu kill            # only an emulator you booted
```

Stop the server in a PowerShell call of its own (the by-path filter keeps it to this repo's `serve`):

```powershell
Get-Process -Name serve -ErrorAction SilentlyContinue | Where-Object { $_.Path -like '*CabPilot*' } | Stop-Process -Force -Confirm:$false
```

## 7. Report

Say what you ran (data, layouts, text size, theme), what you saw, with the numbers that matter, and what you did not
check. If you changed code after a first look, look again. Do not call something verified that you only expect to work.
Keep names of players, profile names, pairing links and tokens out of the report.

## Known snags

- The map download sits at "0%" for 30 to 45 s before the map opens; do not tap again.
- On a debug build, a route on the real graph takes 5 to 15 s to appear after **Navigate here**. A pin dropped in an open
  field has no road near it and the app says "Can't find a road to that place from here"; that message stays until the
  next attempt. Drop pins on or beside a road. In that wait the pin and the "Center on truck" button can still be on
  screen: look again after the route draws before calling it stuck.
- The card of a popup grows when the city line arrives (about half a second): take a second screenshot before judging
  it cut off, and wait for it to settle before tapping its button.
- An emulator without a window (`-no-window`) uses a software renderer and crashes when Screen style opens: add
  `-gpu host`.
- A debug `serve` holds `serve.exe` open: stop it before `cargo build` replaces it ("Access is denied").
- `Small_Tablet`-style AVDs are 1920x1200 at about 960 dp wide: that is the wide layout. For the narrow one change the
  size and density as above.
- `rememberSaveable` keeps the Navigate panel open or closed across restarts of the app: if a tap on the search button
  seems to do nothing, the panel may already be open.
- The map never loads from the network; if tiles are missing the package did not download or does not match, not a
  connectivity problem.
- The real region is in `local/fixtures/real-region` and is the game's: never commit it or copy it out of `local/`.
  `docs/development.md` says how to build it.
