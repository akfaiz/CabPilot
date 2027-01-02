# User guide

How to set up CabPilot and drive with it. You need a PC with Euro Truck Simulator 2 or American Truck Simulator, and a phone or tablet with Android 8.0 or newer on the same home network.

- [Install](#install)
- [First setup](#first-setup)
- [CabPilot on a Steam Deck](#cabpilot-on-a-steam-deck)
- [The driving screen](#the-driving-screen)
- [Navigation](#navigation)
- [Button box](#button-box)
- [Maps and mods](#maps-and-mods)
- [Settings worth knowing](#settings-worth-knowing)
- [Troubleshooting](#troubleshooting)
- [Update](#update)
- [Uninstall](#uninstall)
- [Known limitations](#known-limitations)
- [Get help](#get-help)

## Install

Download the files from the [latest release](https://github.com/akfaiz/CabPilot/releases/latest).

**Windows 10 or 11 (64-bit).** Run `cabpilot-<version>-windows-x86_64-setup.exe`. It installs for your account only and needs no administrator rights. The installer is not signed, so Windows may warn you before it runs. If Windows Firewall asks, allow CabPilot on **private networks**, or your device cannot connect.

**Linux and Steam Deck.** Use `cabpilot-<version>-linux-x86_64.AppImage` and follow [CabPilot on a Steam Deck](#cabpilot-on-a-steam-deck).

**Android.** Open the `.apk` file on your phone or tablet. `cabpilot-<version>-android-arm64-v8a.apk` fits nearly every device; if it does not install, take `cabpilot-<version>-android-universal.apk`. Android may ask you to allow installs from the app you open the file with.

## First setup

Open CabPilot on the PC. The **Overview** page has a checklist of three steps.

### 1. Install the plugin

The plugin is a small file that lets the game share your truck's data. Close the game, then choose **Install plugin**. If you play both games, each one needs it.

The first time the game starts with the plugin, it shows a notice about SDK features. Press **OK** to go on.

### 2. Build your map

1. Load your profile in the game at least once, so that the game saves its files.
2. In CabPilot open **Maps** and choose **Build map…** beside your profile.
3. Choose what goes into the map, then **Build map**. If you are not sure, leave everything ticked.

| Part | What you see |
|---|---|
| Shaded relief | Valleys and mountains stand out on the Android map. It is the largest part of the file: a map of ETS2 is about 133 MB with it and 80 MB without. Away from the roads the game has no ground, so the hills there are made up |
| Rivers and lakes | Water on land. The sea is always there |
| Colors for height | Low land is green and high land brown. Without them all land has one color |
| Buildings | The outlines of buildings when you zoom in |

CabPilot keeps your choice for the next map. Building usually takes about a minute or less. **Preview** shows the result in a window of its own: search for a city, company, truck dealer or landmark at the top (Ctrl+F), press F11 for full screen, and choose **Plain**, **Elevation** or **Terrain** to see the land in one color, colored by height, or with shaded slopes too.

![The map preview on the PC, with shaded mountains, country borders and a search for Innsbruck](images/desktop-map.webp)

### 3. Pair your device

1. On the PC, open **Devices** and choose **Add device**. A QR code appears.
2. On your phone or tablet, open CabPilot and tap **Scan the code**.
3. Tap **Pair with this PC**, then choose **Allow** on the PC.

The code works once and for two minutes. If your device has no camera, choose **Copy pairing link** under the code, send the link to the device and enter it there. Keep the code and the link to yourself.

### 4. Download the map and drive

The Android app now lists the maps on your PC. Tap **Download**, then **Open**. The map stays on the device, so you download it again only after you build a new one.

Start the game and load your profile. Your truck appears on the map, and the status at the top reads **Live**. Leave CabPilot running on the PC while you drive. You can close its window and keep it in the tray.

## CabPilot on a Steam Deck

Used on a Steam Deck with SteamOS 3.9 and Euro Truck Simulator 2 under Proton 11. American Truck Simulator has not been tried there. On another Linux PC the steps are the same, but if it has a firewall, allow TCP port 47890 and UDP port 5353 in your home network.

1. In Desktop Mode, download the AppImage to a folder of its own in your home folder. Allow it to run (Properties, Permissions, **Is executable**) and open it.
2. The game must run under Proton 9 or newer. In Steam, open the game's Properties, Compatibility, and choose **Force the use of a specific Steam Play compatibility tool**. Start the game once, quit it and restart CabPilot.
3. Install the plugin on the **Overview** page, and build the map with the game closed. A large set of map mods can take several GB of memory.
4. [Pair your device](#3-pair-your-device) and download the map.

**Game Mode.** In Desktop Mode, add the AppImage with **Add to Steam** (or in Steam, Add a Non-Steam Game). In Game Mode start CabPilot first, press the Steam button and start the game. There is no tray there, so closing the window quits CabPilot.

If the text is too large or too small in Game Mode, set the launch options of CabPilot in Steam to `GPUI_X11_SCALE_FACTOR=1.5 %command%`, with a number that suits you. Without it the Deck's screen gets 1.25.

## The driving screen

![The map with the next turn at the top left, the speed and fuel at the bottom left and the arrival at the bottom right](images/navigation.webp)

| Where | What |
|---|---|
| Top left | The next turn, the lanes to use and the distance to the next traffic light |
| Top right | The connection, then **Buttons**, **Navigate** (the magnifying glass) and **Settings** |
| Right side | Voice, the compass, and a button that centers the map on your truck after you moved it. While you drive, the map goes back by itself after 10 seconds without a touch |
| Bottom left | Speed, speed limit, cruise control and fuel |
| Bottom right | Arrival time, how much of the trip is done and the way left, with warnings above it |

- **Tap a card** to see more. The fuel shows its range, and the arrival shows your stops.
- **Compass:** switches between a map that turns with the truck and one with north up.
- **Screen style:** **Settings → Screen style** shows a preview of every look, and a tap picks it. Digital, Panel, LCD, Minimalist and Classic fill the screen with the map. Modern, Retro, Road signs, VFD and Cockpit are dashboards: a full set of gauges, with a small map between them in the first two and a larger one in the others. In Cockpit the dashed arcs ahead of the truck show how far away the road there is. The dashboards always show with the screen on its side; on a tablet with Android 16 or newer the system may still turn them.
- **Info shown:** choose which readings you see. The map and the dashboard each keep their own choice, and the map starts with only a few.

![The Screen style page with previews of the five dashboards: Modern, Retro, Road signs, VFD and Cockpit](images/screen-style.webp)

## Navigation

**A job.** The route appears by itself. It leads to the load first and to the destination once the load is on. It ends at the gate of the company's yard.

**A place you choose.** Tap **Navigate**, then search for a city, company, truck dealer or landmark, or use **Find nearby** for the closest gas stations, rest stops, repair shops and garages. You can also press and hold a point on the map. Then tap **Navigate here**. The cross on the arrival card clears the destination, and your job's route comes back.

**Stops on the way.** While a route is shown, pick a place and tap **Add stop**, up to three times. Tap the arrival card to see or remove them. **Navigate here** drops all stops.

**Voice.** Directions are silent until you tap the speaker button on the map. **Settings → Navigation and voice** has the voice and its speed.

**Navigation mode.** **Best**, **Shortest** or **Small roads**, in the same place. It applies to all your paired devices.

### Why the route differs from the game's GPS

Other programs cannot read the route on the game's GPS, so CabPilot plans its own. To bring them closer, choose the same navigation mode as in the game.

### Two kinds of distance

The way left to a job's destination is the game's own figure, in its scaled kilometers or miles. Turns, and places you choose yourself, are measured on the map, where distances are many times shorter. The arrival time on the card is in real time; for a job, tap the card to see it in game time too.

## Button box

![The button box open beside the map](images/button-box.webp)

Tap **Buttons** to work the lights, brakes, cruise control, radio, cameras and more. You do not have to bind any keys in the game.

- A button is held for as long as you touch it, so the horn sounds until you let go.
- A filled dot means on and a ring means off. A button without either is one the game does not report on.
- **+** adds buttons. The pencil lets you drag them into order or take them off.

To stop all devices from pressing buttons, turn off **Button box** in the Settings of the desktop app.

## Maps and mods

A map is made for one profile, from the game version, DLC and mods it uses. Build it again after you change mods or the game gets an update. The **Maps** page on the PC then says that the map is out of date.

1. On the PC, choose **Build again…** beside the profile.
2. On your device, open **Settings → Maps** and download the new map.
3. If the game was running while you changed files, restart it.

- The app opens the saved map that fits the profile you play. It never downloads one by itself.
- Your truck is shown only on a map that matches the game. The speed and the other readings work without one.
- The device keeps up to four maps, and removes the one you have not opened for the longest time.
- If a download stops, start it again and it continues where it was.

## Settings worth knowing

| On your device | What it does |
|---|---|
| Units | Kilometers or miles. **By game** uses miles in American Truck Simulator |
| Screen style | How the driving screen looks: five styles with the map over the whole screen, five dashboards |
| Map type | **Plain** draws the land in one color, **Elevation** colors it by height, and **Terrain** shades the slopes too. A map built without shaded relief looks the same with the last two, and one built without colors for height has one color with **Elevation** as well |
| Map zoom | How close the map is while it follows the truck |
| Keep the screen on | Keeps the screen from turning off while you are paired |
| Language, Theme | English, Indonesian, German or Brazilian Portuguese; light or dark |
| Forget PC | Ends the pairing. Your saved maps stay |

| On the PC | What it does |
|---|---|
| Closing the window | Ask, keep CabPilot in the tray, or quit |
| Button box | What paired devices may do |
| Installation folder, User folder | Where each game and its profiles are, if CabPilot does not find them. Restart CabPilot after a change |

To take away a device's access, choose **Remove** beside it on the **Devices** page. CabPilot can have up to 16 paired devices.

## Troubleshooting

### The device cannot reach the PC

- Check that CabPilot is running on the PC and that **Overview** says **Ready for devices**.
- Both must be on the same network. A guest Wi-Fi often keeps devices apart, and so can a VPN.
- In Windows Firewall, allow CabPilot on private networks, even if Windows never asked you about it:
  1. Open **Windows Security → Firewall & network protection → Allow an app through firewall**, and choose **Change settings**.
  2. If CabPilot is not in the list, choose **Allow another app**, then **Browse**, pick `%LOCALAPPDATA%\Programs\CabPilot\cabpilot.exe` (or `cabpilot.exe` in the folder you installed it to) and choose **Add**.
  3. Tick **Private** beside CabPilot and choose **OK**.
- Check that Windows treats your home network as private.
- If **Add device** offers several networks, pick the one your device uses.
- If Android asks for access to devices on your network, allow it.
- If the PC says that port 47890 is in use, close the other program that uses it.

### The code does not work

A code works once and for two minutes. Choose **Show a new code** and scan again. After several wrong tries, wait two minutes.

### The app waits for the game to start

- On **Overview**, check that the plugin is installed and up to date for the game you play.
- Install or update the plugin with the game closed, then start the game and load your profile.
- On Linux, check that the game runs under Proton 9 or newer.
- Still nothing? Open `game.log.txt` in the game's user folder and look for lines with `[CabPilot]`. If there are none, the game did not load the plugin. On Linux, the file `/dev/shm/CabPilot.Telemetry.v1` should also be there while the game runs.

### The truck is not on the map

The notice on the map says why:

| Notice | What to do |
|---|---|
| This map doesn't match your game | [Build the map again](#maps-and-mods) for the profile you play, and download it |
| The game's map isn't known yet | Wait until your profile is loaded. If it stays, **Overview** on the PC says why; often a restart of the game is enough |
| Your truck is outside this map | Tap **Settings → Maps** and open the map of the world you drive in |

### CabPilot does not find the game or a profile

Choose the folders in the desktop app under **Settings**, in the card of the game, and restart CabPilot. The installation folder is the one that holds `base.scs`. If there is no profile, open the game, load or create one and save.

### The map cannot be built

The **Maps** page says what went wrong and what to do. If it names a mod, turn that mod off in the profile or reinstall it. To turn a mod off, open the profile's Mod Manager in the game: deleting its file is not enough. A mod that is turned on but not installed, that has no files for your version of the game or whose file cannot be opened does not stop the build; the map is made without it. If such a mod changes the map, roads can be missing or wrong.

Some mods are encrypted by their author, and CabPilot does not open them. A mod that is only marked as encrypted, while its files are not, is read like any other. This is no problem for a truck or a sound, but a map cannot be built with an encrypted map mod. If it names the game's files, verify them in Steam.

### There is no route

- If the app says that the map has no route data, build the map again on the PC.
- If it finds no road to a place, that place is not connected to the roads on the map. Pick a point on a road nearby.
- After you added a stop, remove the last one: one stop that cannot be reached holds up the whole route.

### The buttons do nothing

The line in the panel says why. The usual reasons are that the game is in a menu and not taking them, that **Button box** is off on the PC, or that the plugin needs an update.

### There are no turns on the map

If the app says that CabPilot on the PC is too old, choose **Update and restart** on the PC. An older version sends the route, but not the turns.

### There is no voice

Tap the speaker button on the map, then try **Settings → Navigation and voice → Try the voice**. If the device has no voice, add one in Android's text-to-speech settings. Without a voice for your language, the directions are in English.

## Update

Once a day both apps ask GitHub whether there is a newer version. Nothing is downloaded until you say so, and your maps, settings and paired devices stay. You can turn this off in the Settings of each app.

- **PC:** choose **Update and restart** on **Overview** or in **Settings**.
- **Android:** open **Settings** and tap **Download and install**. Android then asks you to confirm.

If **Overview** says that the plugin needs an update afterwards, close the game and choose **Update plugin**. If a map is out of date, build it again.

## Uninstall

1. In the desktop app, open **Settings** and choose **Remove plugin** for each game, with the game closed. If CabPilot is already gone, delete `bin\win_x64\plugins\cabpilot_telemetry.dll` in the game's folder.
2. Quit CabPilot.
   - **Windows:** uninstall it in the Windows settings. Your maps, settings and paired devices stay unless you tick **Maps and settings**.
   - **Linux:** delete the AppImage, and `~/.local/share/cabpilot` for the maps and settings.
3. Uninstall the app on your Android device. Its saved maps go with it.

## Known limitations

- The game's own GPS route cannot be read, so CabPilot's route can differ from it. Points you set on the game's own map are not followed.
- A job's route ends at the gate of the company's yard, not where the load is left.
- Lane guidance names the lanes to use, but cannot tell which lane your truck is in.
- The Windows installer is not signed.
- American Truck Simulator has been checked on a few jobs only, and has not been tried on a Steam Deck.

More are listed for [navigation](navigation.md#known-limitations) and [maps](map-pipeline.md#known-limitations-and-open-items).

## Get help

Look at [Troubleshooting](#troubleshooting) and the [known limitations](#known-limitations) first. For anything else, [open an issue](https://github.com/akfaiz/CabPilot/issues/new/choose). Issues are public, so leave out pairing codes and links, profile names and the full game log.
