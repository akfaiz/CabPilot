# Changelog

What changed in CabPilot for the people who use it. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Changed

- **Build your maps again after this update** to get the sea and the borders in their places. The **Maps** page on the PC says that they are out of date. Then update them on your Android device.

### Fixed

- A map can be built with a mod that is only marked as encrypted, while its files are not. Before, the build stopped and named the mod. Mods that are really encrypted are still not read.
- The sea is where the game's map has it. Before, coasts far from the middle of the map could be more than a kilometer off, such as the Gulf of Aqaba in ProMods, which lay west of Taba.
- The borders in Euro Truck Simulator 2 are where the game's map has them. Before, they were those of the real world, which could be kilometers off on map mods.
- A background map mod of the whole world no longer leaves the map without its coast and borders.
- Strips of land and land with straight sides no longer stand in the sea off the coast where the game has nothing, as at Haifa.
- Roads and towns no longer lie in the water on large sets of map mods, as in Iceland, the Faroe Islands and on Skye.
- Buildings, water and the height of the ground are no longer missing in parts of map mods that were saved with an older version of the game.
- Countries of map mods that bring no English name have one on the map: Ukraine instead of Україна.

## [0.2.4] - 2027-01-01

### Added

- Speed cameras are on the map: those that fine you, not the signs that warn of them. Turn them off under **Settings** in the Android app, as you can the traffic lights. American Truck Simulator has only a handful.
- The Android app says when a newer map is ready on the PC, over the map and in **Maps**, and **Update map** downloads it in place of the old one. It also says when a map is out of date and has to be built again. This needs the new version on the PC too.

### Changed

- **Build your maps again after this update** to get the speed cameras and the lanes for each vehicle, and to see your truck: the app hides it on a map from before. The **Maps** page on the PC says that they are out of date. Then update them on your Android device.
- Routes keep to the lanes for your vehicle, as at a border or a weigh station where trucks, buses and cars go different ways. A bus or car from a mod is known only while it is on a job, and is led as a truck at any other time.
- A map you moved by hand goes back to your truck by itself after 10 seconds without a touch, while you drive. It stays where it is while the truck stands, the game is paused or you look at a place.
- The truck's arrow on the map of the Android app is smaller, most of all on a phone, so it covers less of the map.

### Fixed

- Where a road parts in two with as many lanes each way, the directions now say "Keep left" or "Keep right". Before, they could show "Go straight" and say nothing when your way was the straighter one at first.
- An update of a sound, truck, trailer or weather mod no longer makes your map count as the wrong one, which hid your truck until you built the map again. Only mods that change the map count now.
- The gauges of the Android app, the tapes of the cockpit among them, move smoothly as the speed and engine speed change. Before, they moved in jerks.
- The PC app no longer asks for a plugin update after every update of CabPilot, only when the plugin has changed. It asks once more after this update.

## [0.2.3] - 2026-12-31

### Changed

- The Android app is a smaller download: 15 MB instead of 20 for nearly every phone and tablet. It takes more room once installed.

### Fixed

- The Android app no longer crashes on Android 12 and older when a map has been downloaded, and each time it was opened after that. If yours does, it cannot update itself: download the APK and install it over the old one.
- The map opens on Android devices without Vulkan, where the app crashed too. They need OpenGL ES 3.0.

## [0.2.2] - 2026-12-31

### Changed

- **Build your maps again after this update.** The **Maps** page on the PC says that they are out of date. Then download them again on your Android device.

### Fixed

- A mod that is turned on in a profile but no longer installed does not stop the map from being built. The map is made without it, and the **Maps** page names it.
- A mod whose file CabPilot cannot open does not stop the map from being built either. The **Maps** page names it, and says that roads can be missing if it is a map mod.
- The same goes for a Workshop mod that has no files for your version of the game, as can happen after the game gets an update.
- When a map cannot be built because of a file in a mod, such as an encrypted one, the message names the mod.
- Company logos and road signs of mods are on the map, such as those of Real Companies, Gas Stations & Billboards in American Truck Simulator and the road numbers of ProMods. Before, the places had no picture at all. Where the picture of a mod cannot be read, the map has the game's own.

## [0.2.1] - 2026-12-30

### Changed

- The map has hills and valleys where the game has no ground, such as behind the mountains beside a road, instead of a blur. They are made up to match the ground near by: mountains go on as mountains, and plains stay nearly plain. Map files grow only a little, since the slopes are packed better: that of Euro Truck Simulator 2 from about 125 MB to 133 MB.
- Building a map takes about a third less memory. Maps of large mods are also done sooner, most of all those with a large background map: American Truck Simulator with ProMods Canada and its background map takes 34 seconds instead of 55 on a PC with 12 threads, and 3.3 GB of memory instead of 5.9.
- **Build your maps again after this update.** The **Maps** page on the PC says that they are out of date. Then download them again on your Android device.
- When your Android device cannot reach the PC, the message now names the PC's firewall too.

### Fixed

- Dark pits in level country, such as north-west of Tampere and round Rovaniemi in Finland, are gone from the map. They were ground that the game hides.
- With ProMods, a straight ridge no longer runs across the map from Oradea in Romania to Baiji in Iraq, and the high mountains it made on its way, as in the east of Turkey, are gone.
- Harbors, bays, fjords and wide lakes have their water up to the shore. Before, it ended a little way from the road, and land was drawn in its place. The harbors of Seyðisfjörður in Iceland and Souda on Crete, for example, are open to the sea, and with ProMods the sea comes up to the cities from Beirut to Gaza.
- The water of a lake no longer shows on the land behind its shore, as it did east of Tiberias with ProMods.
- Land beside a river can no longer turn into water at some zoom levels.
- Ferry and train lines have the English names of their ports, like the cities: Piraeus instead of Πειραιάς, and Hopa instead of `@@hopa@@` with ProMods.
- Where the game has no water between a ferry harbor and the sea, the map opens a way out, as at Travemünde, Oslo and Gothenburg.

### Security

- On Linux, the library that the desktop app uses to talk to your desktop is updated. Before, one message from another program could cut the app off, use up its memory or crash it.

## [0.2.0] - 2026-12-30

### Added

- The map on Android shades the slopes, so valleys and mountains stand out. Far from any road the shape of the ground is an estimate, as the colors for height are.
- **Map type** in the Android settings: **Plain** draws the land in one color, **Elevation** colors it by height, and **Terrain**, the default, shades the slopes too.
- The map shows the borders between countries and, in American Truck Simulator, between states. Near the roads they follow the map of the game, elsewhere the real world. Borders that are disputed, far from any road or on a map of a made-up world are not drawn.
- Before the PC builds a map, it asks what goes into it: shaded relief, rivers and lakes, colors for height, and buildings. The more you leave out, the smaller the file. The choice is kept for the next map.
- The preview of a map on the PC looks like the map on Android: with the shaded slopes, the same names and the same icons.
- The preview opens in a window of its own, which can fill the screen (F11), and finds cities, companies, truck dealers and landmarks by name (Ctrl+F). **Plain**, **Elevation** and **Terrain** in it are the choices that **Map type** has on Android.
- **Screen style** in the Android settings shows a preview of every look of the driving screen, and a tap picks one of five over the map or one of five dashboards. The previews have your own theme, units and choice of info. The page takes the place of the settings for the screen and its gauges.
- Two new looks over the map on Android: **Panel** puts all readings on one card, and **LCD** shows them on the glass of a segment display, with colors for day and night.
- Three new dashboards on Android, each with a larger map than Modern and Retro have:
  - **Road signs**: the gauges on white plates, and the turn and the arrival on blue motorway signs. It is light, also with the dark theme.
  - **VFD**: a glowing display on black glass, with the engine's speed as bars that climb under a curve and its figures in segments.
  - **Cockpit**: after the main display of an airliner, with the speed, the engine and the heading on moving tapes. Two dashed arcs ahead of the truck show how far away the road there is.

### Changed

- The PC now works out the turn-by-turn guidance and the warnings that the time to deliver, the time to the sleep or the fuel does not last to the destination. The Android app shows both and speaks the directions. **Update the desktop app and the Android app together:** with a desktop app of version 0.1.1 or older, the Android app shows the route but no turn card, lanes, spoken directions or such warnings, and says that the PC needs an update.
- An Android device that connects on the way shows the next turn at once, and speaks from the next announcement on.
- Roads that pass over or under each other look more natural on the map. The road below fades away gently before it goes under, and the one above runs on unbroken; the dark shadows at the crossings are gone.
- The colors for height on the map follow the ground of the game itself near its roads, so valleys and mountains beside the road show better. The colors are stronger and change in finer steps, most of all in the low country, where nearly all roads are. With everything in it, a map file is about twice as large as before (125 MB for Euro Truck Simulator 2); without shaded relief it is about a quarter larger. Far from any road the height is still an estimate.
- Building a map uses all cores of the PC and is much faster: on a PC with 12 threads, the map of a game without mods takes about 40 seconds instead of over a minute. It still runs at low priority, so that a running game comes first.
- **Digital** on Android shows the speed, the engine and the fuel in rings that fill, with the speed limit and the set speed in the ring of the speed.
- The dials of **Classic** on Android are black instruments in chrome, in the light theme too.
- The buttons and cards on the Android driving screen match the look you chose: round in Digital, black and chrome in Classic and Retro, and so on. What lies over the map is a little smaller, so you see more of it.
- The dashboard on Android always shows with the screen on its side, and no longer has a layout for an upright one. On a tablet with Android 16 or newer, and in a split screen, the system may still turn it.
- On a phone, the main figures of the Modern and the Retro dashboard are larger, and the arrival stands under the map instead of on it.
- **Theme** is near the top of the Android settings, right under **Screen style**, so you no longer have to scroll down to it.
- **Build your maps again after this update.** The **Maps** page on the PC says that they are out of date. Then download them again on your Android device.

### Removed

- Following the checkpoints of the game's own map, with its switch **Game checkpoints** on the PC. CabPilot could only read them from a save, so you had to save the game first each time. To go by way of places, use **Add stop** in the Android app. CabPilot no longer opens your saves.

### Fixed

- The names of countries, and of states in American Truck Simulator, show on the map when you zoom out. Before, the names of cities hid nearly all of them. They are in English now, as the cities are: Finland instead of Suomi.
- The pictures of ports, train terminals, toll gates, borders and weigh stations have the colors of the game instead of red and green.
- The map no longer shows lakes where the game has dry land. The game lays sheets of water that go on under the ground; now only the water above the ground is drawn.
- The percentage while the PC builds a map follows the time it takes. It no longer jumps to 50 percent in a few seconds and then stands still.
- Roads no longer break off at the gates of borders and toll stations; the map draws them through.
- Buildings that stand over a tunnel or under a bridge no longer appear in the middle of the road; the map leaves them out.
- The map of American Truck Simulator no longer shows straight rivers along the borders of the states.
- Long texts in the desktop app are no longer cut off at the edge, such as the result of pairing or why a device could not be added.

## [0.1.1] - 2026-12-27

### Added

- Both apps can update themselves. Once a day they ask GitHub whether there is a newer version, show it, and at your word download it, check it and install it. The desktop app restarts by itself; on Android the system asks you first. A switch in Settings turns the daily look off. Version 0.1.0 cannot do this yet: install the next version over it by hand, once.
- A [user guide](docs/user-guide.md): setup, driving with CabPilot and troubleshooting.

### Changed

- The Settings page of the desktop app is shorter and in five groups. It shows which folders of each game were found, and can install or update the game plugin too, and links to the source code.
- Overview, Maps and Devices of the desktop app are tidier: the setup steps have their buttons beside them, a running map build says whose map it is, the game you are playing comes first on Maps, and a message about a game's folder has a button that opens it in Settings.
- On an Android phone held upright, the cards, buttons and gauges are smaller, so the map has more room and a distance such as "10.4 km" is no longer cut off on the turn card.
- Clearer and more consistent wording in both apps, in all four languages.

### Fixed

- With large text on a small Android phone, the voice, compass and recenter buttons no longer lie over the banner under the turn.

## [0.1.0] - 2026-12-27

The first release.

### Added

**Games and platforms**

- Euro Truck Simulator 2 and American Truck Simulator, each with its own plugin, profiles and maps.
- Desktop app for Windows, with an installer for the current user that needs no administrator rights, and for Linux as an AppImage, with the game running under Proton. The AppImage can be updated with a tool such as AppImageUpdate.
- Android app for phones and tablets with Android 8.0 or newer.
- English, Indonesian, German and Brazilian Portuguese in both apps. The Windows installer is in English.

**Telemetry**

- A game plugin on the official SCS Telemetry SDK. The desktop app installs, updates and removes it when you ask.
- Cargo, car and coach jobs. A coach job leads to one stop after another.

**Driving screen**

- Speed and speed limit, cruise control, engine speed, gear and fuel, over the map in one of three layouts: Digital, Minimalist or Classic.
- A full dashboard in a Modern or Retro style, laid out as a truck's: a bar of lamps, two large gauges, small gauges for fuel, AdBlue, brake air, coolant, oil and battery, and a small map between them.
- Cards for the next break and sleep, low fuel, warning lamps, damage and the job, and short notices for fines, tolls, ferries, trains and deliveries.
- Warnings when the delivery deadline, your sleep or the fuel does not reach to the destination.
- Metric or US units, by the game or as you choose. Electric trucks show battery and kWh.
- The map follows closer or further out, as you set it with a slider.
- Each reading can be shown or hidden, on the map and on the dashboard apart. The map starts with a few, the dashboard with nearly all.

**Button box**

- A panel of buttons on the map and the dashboard that work the game: lights, brakes, gears, cruise control, axles and trailer, cabin, radio, cameras and more, 78 in all, without binding a key in the game.
- You choose which buttons it shows and in what order.
- A light on each button whose state the game tells, such as the lights, the parking brake or the differential lock.
- One switch in the desktop app turns it off for all devices.

**Maps**

- Maps built on your PC from your own game, DLC and the active mods of a profile, packed or as unpacked folders, and kept on the Android device for offline use.
- Company logos, road shields, 3D buildings, facilities, ferry and train lines, traffic lights, secret roads, rivers and lakes, and ground colored by height.
- The maps the game keeps apart from its world, such as the Winterland of the yearly event.
- The rest of the world around the game's map, where the map is of the real world.
- A preview of each built map in the desktop app.
- The app opens the map that fits the profile you are playing, and shows the truck only on a map built from the same game files and mods.

**Navigation**

- A route to the job's destination or to a place you choose, by way of up to three stops, with a new route when you leave it.
- A route by the checkpoints you put on the game's own map, read from your newest save when you ask. A switch in the desktop app turns this off.
- How much of the trip is done, in percent and as a line, with the arrival time and the way left.
- A navigation mode as in the game: Best, Shortest or Small roads, chosen in the Android app for all paired devices.
- Turn-by-turn directions, on screen and spoken: turns, roundabouts and when to leave them, exits, which side to keep where the road splits, crossings to go straight over, ferries and trains. Two that come close together are told as one.
- A choice of speech engine, voice and speaking speed for the spoken directions, with a sample to hear.
- The lanes to use before a turn, a roundabout or a split, and beside an exit you go past, as arrows on the turn card. Before a maneuver the voice names them too, where they are easy to say.
- The distance to the next traffic light.
- Search for a city, company, truck dealer or landmark, and the nearest gas stations, rest stops, repair shops and garages.
- Distances by road, with ferries and trains told apart.

**Pairing and privacy**

- Pairing by QR code or link, with approval on the PC. Devices can be removed at any time.
- An encrypted connection pinned to your PC, on private networks only. No cloud, no account and no analytics.
- The device finds the PC again by itself after its address changes.

[Unreleased]: https://github.com/akfaiz/CabPilot/compare/v0.2.4...HEAD
[0.2.4]: https://github.com/akfaiz/CabPilot/releases/tag/v0.2.4
[0.2.3]: https://github.com/akfaiz/CabPilot/releases/tag/v0.2.3
[0.2.2]: https://github.com/akfaiz/CabPilot/releases/tag/v0.2.2
[0.2.1]: https://github.com/akfaiz/CabPilot/releases/tag/v0.2.1
[0.2.0]: https://github.com/akfaiz/CabPilot/releases/tag/v0.2.0
[0.1.1]: https://github.com/akfaiz/CabPilot/releases/tag/v0.1.1
[0.1.0]: https://github.com/akfaiz/CabPilot/releases/tag/v0.1.0
