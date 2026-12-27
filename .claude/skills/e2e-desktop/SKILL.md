---
name: e2e-desktop
description: Run the CabPilot desktop app for real and click, type and take screenshots in it through the GPUI Kit driver, with throwaway data and without the player's profiles or game. Use when asked to run, test, verify or screenshot the desktop app (Overview, Maps, Devices, Settings, Add device, themes, Indonesian text, small window), or before saying a desktop UI change works.
---

# End-to-end test of the desktop app

The headless tests (`cargo test -p cabpilot-desktop`) check behavior but show nothing. This runs the real window and
looks at it. For the Android app use `e2e-android`; for UI rules and components the `gpui-kit` skills, if installed.

## 1. Before you start

A second launch only wakes the running copy, so no other CabPilot may run:

```sh
tasklist | grep -i cabpilot
```

If one runs, it is the user's: ask them to quit it. Never stop it yourself.

## 2. Build and drive

```sh
cargo build -p cabpilot-desktop --features driver
cat > target/look.txt <<'END'
wait 1500
screenshot @shots/overview.png
click label:Maps
wait 1500
screenshot @shots/maps.png
click label:Settings
wait 300
find role:switch
screenshot @shots/settings.png
END
sh .claude/skills/e2e-desktop/scripts/drive.sh target/look.txt                    # English, light, 780x560
sh .claude/skills/e2e-desktop/scripts/drive.sh target/look.txt id dark 640x480    # labels are then Indonesian
```

Build right before you drive: `cargo test` and a plain `cargo build` replace the program with one that has no driver,
and `drive.sh` refuses that one.

A window opens on the user's screen for a few seconds and closes when the commands end. Exit status 1 means a command
failed; its reply says why and lists the visible labels. Then **look at the screenshots** with Read: a zero exit status
says only that the clicks landed.

Always go through `drive.sh`. It gives the app an empty data folder, keeps the server on loopback, and hides the game's
folders and Steam. Setting the game folders alone is not enough: profiles also come from Steam's cloud folder, so the
Maps page would show the player's names.

Commands, one per line (`#` starts a comment):

| Command | Does |
|---|---|
| `find role:button`, `find label:Maps` | lists matches with bounds, visible, disabled, checked |
| `click label:"Add device…"`, `click id:nav-maps`, `click 100 200` | clicks; ids work in both languages (`nav-overview`, `nav-maps`, `nav-devices`, `nav-settings`) |
| `scroll 500 300 0 -400` | wheel, in pixels |
| `key escape`, `type some text` | keyboard |
| `wait 500`, `screenshot @shots/x.png` | time, picture |
| `resize 640 480` | window size |

For dark, pass `dark` to `drive.sh`. The driver's own `appearance dark` shows GPUI Kit's colors, not CabPilot's.

Selectors combine: `click role:button label:Remove within=<id> nth=0`. All commands:
<https://gpui-kit.com/docs/driver.md>.

## 3. What to look at

For what the change touches, and say which you did not check:

- the page at 780x560 and at the smallest window, 640x480: nothing cut, nothing over another part;
- light and dark;
- English, Indonesian, German and Brazilian Portuguese; the last three run longer than English;
- the dialog's way out (Escape, Cancel) as well as its main action.

## 4. What this does not show

Without a game there is no plugin to install, profile to build or live status, so those states come from the tests in
`apps/desktop/tests`, or from the user looking at their own copy. Do not point a driven app at the real game: **Install
plugin** writes into its folder, and screenshots would hold profile names. The tray icon and its menu are outside the
driver.

**Add device** shows a real pairing link as a QR code: do not publish that screenshot.

Screenshots stay in `target/e2e-desktop/shots`, which git ignores. In the report say which pages, sizes, themes and
languages you looked at, and what you saw.
