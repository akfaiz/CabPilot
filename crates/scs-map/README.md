# scs-map

Parses the game's map sectors, prefab descriptors and text definitions. All of it is untrusted input: every read is bounds-checked, every count is checked against the file's length, and a sector whose items do not add up exactly to its length is rejected.

| Module | What |
|---|---|
| `sector`, `reader` | Items and nodes of `.base` and `.aux` files |
| `prefab`, `prefab_def`, `roundabout` | Prefab descriptors, the definitions that name them, and whether one is a roundabout |
| `road_look`, `speed_limits`, `semaphore_def` | Lanes and widths, speed limits, traffic light profiles |
| `city_def`, `company_def`, `country_def`, `ferry_def`, `model_def`, `l10n` | The other definitions, and the localization |
| `country_names` | The English names of countries by ISO code, from Natural Earth |
| `surface`, `terrain_def` | The ground and the water, and the materials and profiles they name |
| `external_map` | The maps a module loads apart from its world |
| `geometry`, `token`, `sii` | The curve of a road and sector addressing, 64-bit names, and the `.sii` text format |

What was measured on, shared conventions, limits and known gaps are in [Game file formats](../../docs/game-formats.md).

```sh
cargo test -p scs-map              # builds its sectors byte by byte; needs no game file
cargo run -p map-check -- sectors <archive>
```

## Text definition files (.sii / .sui)

Definitions are plain text: `unit_type : unit.name { key: value ... }`, with `#` and `//` comments, values that may be quoted strings, numbers, `(a, b, c)` tuples, and `key[]: value` list entries. `.sui` files are includes with the same syntax. The parsers read only the small part they need and **skip text that does not fit** instead of failing, because mods edit these files by hand. A header that appears while another block is open drops the unfinished block. Unit types are matched as whole words (`road_look_template` is not `road_look`). Files of the base game, every DLC and every mounted mod are read, in the mounted listing order; where a token or name is defined twice the first definition wins (a redefinition with different content is counted as a conflict).

| Definition | Location | Unit and fields read |
|---|---|---|
| Prefab | `def/world/prefab*.sii` | `prefab_model : prefab.<name>` with `prefab_desc: "<path>.ppd"` |
| Road look | `def/world/road_look*.sii` | `road_look : road.<name>`: `name`, `road_size_left`, `road_size_right`, `road_offset`, `lanes_left[]`, `lanes_right[]` |
| Lane speed class | `def/world/traffic_lane*.sii` | `traffic_lane_data : traffic_lane.<name>` with `speed_class` |
| Model | `def/world/model.sii`, `def/world/model.<x>.sii` | `model_def : model.<name>` with `model_desc: "<path>.pmd"` |
| Sign | `def/world/sign.sii`, `def/world/sign.<x>.sii` | `sign_model : sign.<name>` with `model_desc: "<path>.pmd"` |
| Terrain material | `def/world/terrain_material.*sii` | `material_def : terrain_mat.<name>` with `path: "<path>.mat"`; the `.mat` file's `effect` |
| Terrain profile | `def/world/terrain_profile.*sii` | `terrain_profile : terrain.<name>`: `step[]`, the width of each column in meters, and `height[]`, the height where it begins |
| City | `def/city/*.sui`, `def/city/*.sii`, `def/city*.sii` | `city_data : city.<id>`: `city_name`, `population` |
| Company | `def/company/*.sui`, `def/company/*.sii`, `def/company*.sii` | `company_permanent : company.permanent.<id>`: `name` |
| Country | `def/country/*.sui`, `.sii` | `country_data : country.data.<key>`: `country_id`, `name`, `iso_country_code` (`deu`, `usnv`; Kosovo has `xxk`), `pos: (x, y, z)`, `imperial_units` |
| Speed limits | `def/country/<key>/speed_limits*.sii` | `country_speed_limit` blocks: `vehicle_speed_class`, `lane_speed_class[]`, `limit[]`, `urban_limit[]`, `max_limit[]` |
| Ferry port | `def/ferry/*.sui` (or `.sii`) | `ferry_data : ferry.<port>` with `ferry_name`, `ferry_name_localized` |
| Ferry line | `def/ferry/connection/*.sii` | `ferry_connection : conn.<from>.<to>`: `connection_positions[n]`, `connection_directions[n]`, `distance`, `time` |
| Photo album | `def/photo_album/viewpoints.sui`, `landmarks.sui` | `photo_album_item`: `name`, `objects_uid[]` |
| Localization | `locale/en_us/*.sui`, `*.sii` | `key[]` / `val[]` pairs |
| Maps apart | `map/<module>.external.sii` | `external_map_data`: `map_root_path: "/map/<folder>"` |
| Scale of the map | `map/<module>.mbd` | 32-bit float after the bytes `de c0 c0 b2`: meters of the real world to a game meter (19 in Europe, 1 in Grand Utopia), that of cities after it. Those bytes are at 56, or at 48 in a shorter file (61 bytes) of version 858. Checked in versions 858, 900 and 907 of the file; nothing else of it is read |
| World picture | `def/map_data.sii`, `def/map_data/ui_map.sui`, `def/climate.sii` | see [The picture under the game map](../map-build/README.md#the-picture-under-the-game-map) |

## Tokens

Map items refer to prefabs, road looks, cities, companies, ferry ports, models and trigger actions by a 64-bit token, which is a name packed in base 38 (not a hash): up to 12 characters from `0-9`, `a-z`, `_`; the digit values are `0-9` = 1..10, `a-z` = 11..36, `_` = 37; the first character is the lowest digit; zero digits inside a token cannot be spelled. Upper case is lowered when encoding, as the game does. 38^12 is below 2^64, so 12 characters never overflow. A name longer than 12 characters or with another character has no token (its definition is skipped). The unit name after the first dot in a definition (`prefab.share_02`, `road.look1`, `city.dusseldorf`, `model.3`, `ferry.calais`) is what is encoded.

Correctness check: every one of the 257,936 road items of base + DLC finds its road look by token, with no unknown token; every prefab item finds a definition (see [Nodes, roads and road looks](#nodes-roads-and-road-looks) and [Prefabs](#prefabs)).

## Map sectors

The map is a grid of 4000 m squares (`SECTOR_SIZE`). A sector index is `floor(x / 4000)`, `floor(z / 4000)`. The files are named `sec<sign><4 digits><sign><4 digits>` for the x and z index, for example `sec-0015-0027` or `sec+0003+0006`, in `map/<module>/` (module `europe` for the base game; a map mod uses its own module). Each sector has five files: `.base`, `.aux`, `.data`, `.desc`, `.snd`. CabPilot reads `.base` and `.aux`, and from `.data` the [ground beside the roads](#ground-and-water); `.desc` and `.snd` are not read.

Both `.base` and `.aux` use the same container, parsed by `Sector::parse`:

| Offset | Type | Field |
|---|---|---|
| 0x00 | i32 | sector version |
| 0x04 | 12 bytes | not read |
| 0x10 | u32 | item count |
| 0x14 | | items, back to back |
| after items | i32 | node count |
| | 0x38 each | nodes ([Nodes, roads and road looks](#nodes-roads-and-road-looks)) |
| after nodes | i32 + u64 each | visibility-area children (uids); present from version 891, absent below |

The walk is its own proof: the nodes follow a run of variable-size items, so every item must be sized exactly right to reach them. The parser requires the walk to end exactly at the end of the file (`SizeMismatch` otherwise), and a wrong size in any kind therefore shows up as a failure rather than as silently wrong data. The item count must not exceed `(file length - 0x14) / 0x34`.

Errors: `Truncated`, `Corrupt` (negative count, count larger than the file, impossible size), `UnsupportedVersion`, `UnverifiedLayout { kind, version }`, `UnknownItem { kind, offset }`, `SizeMismatch`. The map builder counts a sector that fails as skipped and carries on.

### Versions

Versions 880 to 907 are read; anything outside is `UnsupportedVersion`. Only layouts confirmed by a real file are implemented; an item kind in a version older than its confirmed layout is refused by name with `UnverifiedLayout` instead of sized by a guess.

| Version | Seen in real files | Notes |
|---|---|---|
| 907 | base game, all 11 DLC maps, most of the map mod set | all 33 item kinds sized |
| 901 | 2 sectors (map mod set) | 4 map overlays, 7 prefabs, 65 roads, 58 road sides, 1 trigger; confirms those layouts |
| 880, 888, 889, 895, 898, 903 | 21 sectors (map mod set) | no items at all: header, empty node list and (from 891) empty child list; confirms the trailer rule |
| 900, 904, 906 | 12 sectors of the scene and academy maps in the game's own archives (outside `map/europe`) | 900 holds road sides and confirms their layout |
| 900, 901, 903, 906 | 36 `.aux` sectors (map mods) | models, buildings, compounds, patches, road sides and more; confirm the older layouts of terrain, curves and no-weather areas |
| others in 880..907 | none | read with the same layouts where the rules below allow; unconfirmed |

Version-dependent rules:

- Terrain below 903 is without the 4 bytes at 0x31, so every later field is 4 bytes nearer. Checked on strips that two map mods hold in one layout each: over 100 of them are the same but for these bytes. No-weather areas below 901 are 0x10 bytes shorter.
- Curves below 907 are one block: list(4) at 0x71, and nothing after it.
- Below 891 there is no visibility-children list after the nodes. Confirmed: removing the rule breaks exactly the 11 sectors below 891.
- Road sides below 906 have no board overrides: after the optional template text (with 4 bytes of padding) the sign overrides follow directly. Confirmed on version 900 and 901 sectors; the same layout is applied for 880 to 905 (ASSUMPTION for 880 to 899 and 902 to 905).
- Minimum versions with a confirmed layout (older sectors holding that kind give `UnverifiedLayout`): road, trajectory and model 895; visibility area 891; company 900; no-weather area, terrain and curve 900.

Measured (every walk ends exactly at the end of its file):

| Set | Sector files | Parsed | Failed |
|---|---|---|---|
| Base game `.base` | 282 | 282 | 0 |
| 11 DLC maps `.base` | 866 | 866 | 0 |
| Map mod set `.base` | 1,423 | 1,423 | 0 |
| Base + DLC, `.base` and `.aux` | 2,296 | 2,296 | 0 |

The base map alone holds 175,387 items and 249,733 nodes in 55.6 MB (`.base`); every node orientation is a unit quaternion. Parsing the base map takes about 0.15 s. No item type outside the 33 kinds below was met.

### Item header and kinds

Every item starts with a 0x34-byte header; the body starts at `item + 0x34` and its first field is the item flags (`u32`, at body offset 0).

| Offset | Type | Field |
|---|---|---|
| 0x00 | u32 | item type code (table below) |
| 0x04 | u64 | item uid |
| 0x0c | f32 x3 | the least x, y, z of the box round the item in meters; taken as its position |
| 0x18 | f32 x2 | not read |
| 0x20 | f32 x3 | the most x, y, z of that box |
| 0x2c .. 0x33 | | not read |

Item kinds. "Body" offsets are relative to the body start (flags). `list(n, k)` means an `i32` count followed by `k`-byte elements. "Read" lists what CabPilot extracts; "walked only" means the item is sized and skipped.

| Code | Kind | Read | Size rule (body) |
|---|---|---|---|
| 1 | Terrain | its sides ([Ground and water](#ground-and-water)) | vegetation list at 0xF3 (0x14-byte elements), then two quad blocks, +0x20; the list is at 0xEF below 903 (min version 900) |
| 2 | Building | walked only | list(4) at 0x31 |
| 3 | Road | look token u64 at 9; lane variant tokens u64 of the right side at 0x11 and of the left at 0x19 (0 = none); start and end node uids at 0xC5 and 0xCD; terrain profile u64 and coefficient f32 of the right side at 0x51 and 0x59 and of the left at 0x5D and 0x65; hidden = flags byte 3 bit 1 (0x02); secret = flags byte 2 bit 0 (flag bit 16) | fixed: ends at 0xD9 (item 0x10D bytes) (min version 895) |
| 4 | Prefab | prefab token u64 at 5; node uids; origin byte; hidden = flags byte 2 bit 1; secret = flags byte 0 bit 5 (0x20); semaphores in use = flags byte 2 bit 3 (flag bit 19); semaphore profile token u64 in the last 8 bytes (0 = the descriptor's own) | see below |
| 5 | Model | model token u64 at 5; node uid and scale (3 x f32, own x, y up, z axes) | list(8) at 0x1D, then node uid, scale, ends 0x24 after the node uid (min version 895) |
| 6 | Company | city token u64 at 5; uid of the yard's prefab u64 at 0x0D (every company in base + DLC of both games names one on the map); company token u64 at 0x15; node list at 0x25: count, uids (u64), then one u32 marker per node (0xF1, 0xF2, 0xF3, 0xF5 are the ones the game's data has) | list of 0x0C-byte elements at 0x25 (min version 900) |
| 7 | Service | type byte at 0; node uid u64 at 5 | list(8) at 0x15 |
| 8 | CutPlane | walked only | list(8) at 5 |
| 9 | Mover | walked only | tags list(8), 0x28 bytes, list(4), list(8) |
| 11 | NoWeather | walked only | fixed 0x29, 0x19 in version 900 (min version 900) |
| 12 | City | city token u64 at 5 | fixed 0x1D (token, then width f32, height f32 and node uid, which are not read) |
| 13 | Hinge | walked only | fixed 0x25 |
| 18 | MapOverlay | type = flags low nibble; icon token u64 at 5; node uid u64 at 0x0D | fixed 0x15 |
| 19 | Ferry | port token u64 at 5; train flag = flags bit 0; node uid at 0x15 | fixed 0x29 |
| 22 | Garage | walked only | list(8) at 0x21 |
| 23 | CameraPoint | walked only | tags list(8), +8 |
| 28 | Walker | walked only | +0x1C, list(4) (lengths), list(8) (nodes); seen once, in a map mod |
| 34 | Trigger | action tokens | tags list(8), node list(8), action list (see below); +4 if exactly one node |
| 35 | FuelPump | walked only | list(8) at 0x15 |
| 36 | RoadSide | sign token u64 at 5; node uid u64 at 0x0D | board list (0x18 each), template text, overrides; layout differs below 906 |
| 37 | BusStop | flags (bit 0: a tourist stop), city token at 0x05, prefab item uid at 0x0D, node uid at 0x15 | fixed 0x1D |
| 38 | TrafficRule | walked only | tags list(8), node list(8), +0x0C |
| 39 | BezierPatch | the patch ([Ground and water](#ground-and-water)) | vegetation list at 0xF6, one quad block |
| 40 | Compound | inner items and nodes | see below |
| 41 | Trajectory | walked only | nodes list(8), +8, list(0x1C), list(0x10), list(8) (min version 895) |
| 42 | MapArea | node uids of the outline (ring closes implicitly); color u32; flags; hidden = flags bit 3 (0x08) | list(8) at 5, then color u32 |
| 43 | FarModel | walked only | +8, list(0x14), list(8), list(8) |
| 44 | Curve | walked only | mask-driven blocks; one block below 907 (min version 900) |
| 45 | CameraPath | walked only | four list(8), list(0x28) |
| 46 | Cutscene | flags u32 (viewpoint when low byte is 0) | tags list(8), +8, action list |
| 47 | Hookup | walked only | string at 5 (u64 length and bytes), +8 |
| 48 | VisibilityArea | walked only | list(8) at 0x15 (min version 891) |
| 49 | Gate | walked only | +8, node list(8), two strings each followed by 4 bytes |

Notes:

- Prefab body: token at 5; at 0x15 a list of u64 (parts, meaning unverified); then a node list (`i32 N`, `N` uids); then a list of u64 (connections, meaning unverified); 8 bytes; the origin byte; 1 byte; `N * 0x0C` bytes; 8 bytes.
- Trigger action list: per action a u64 token and an `i32` override count (negative means no further data); then override values (4 bytes each), a parameter list (each a string: `i32` length, 4 bytes of padding, bytes), a target list (8 bytes each) and 8 bytes.
- Compound: contains whole items and nodes. At body 0x0D an `i32` child count, the child items (full items with their own headers), then a node list (0x38 each). A compound inside a compound is refused (`Corrupt`), which bounds recursion. Inner items and nodes are added to the sector's lists.
- Strings in Hookup and Gate carry a 64-bit length in front.
- The 33 kinds above are all those seen; 23 of them occur in `.base` files and the 9 kinds of codes 9, 11, 13, 23, 40, 43, 45, 47 and 49 (mover, no-weather area, hinge, camera point, compound, far model, camera path, hookup, gate) and the walker only in `.aux` files (all 2,073 `.base` sectors of the base games and their DLCs, ETS2 and ATS, version 907). Most model items are in `.aux`: the `.base` files of base + DLC hold 3,081 model items (230 buildings); with `.aux` files, 1,243,747 model items, of which 177,382 are buildings.
- The walk proves sizes, not meanings. Only node and road positions and orientations were verified against recorded truck drives ([Agreement with recorded drives](../scs-world/README.md#agreement-with-recorded-drives)); other fields hold what is described here on the evidence of their use (ASSUMPTION).

### Service, overlay and trigger meaning

- Service item type byte (base game, 4,592 items): 0 = gas station (3,385; 3,380 of them have a gas spawn point within 60 m), 1 = service station (331), 2 = truck dealer (145), 5 = recruitment agency (137), 7 = tollgate (18), 4 = 576 items on hotels, service stations, warehouses and gas stations (meaning unresolved; it is not the motorway rest area). Types 0, 1, 2, 5 agree with the spawn points of the prefab they sit on. Service items are not used for drawing.
- Map overlay type (flags low nibble): 0 = road shield or icon (token names the picture: road number shields such as `d_a3`, `fr_e15`, and `toll_ico` 368, `border_ico` 164, `weigh_ico` 32), 1 = parking, 4 = landmark. 3,266 overlay items in base + DLC.
- Ferry item: base + DLC has 90 ferry ports and 2 train terminals.
- Trigger action tokens seen in real data: `hud_parking`, `sv_unlock`, `cam7_on_off`. `hud_parking` marks a place to park and sleep.
- Viewpoints are Cutscene items whose low flag byte is 0 (137 in base + DLC); other cutscenes are scripted scenes.
- Company items: 1,899 in base + DLC (289 distinct companies).
- Map area color: 0 road, 1 light, 2 dark, 3 green, 4 to 8 navigation colors the map never shows. Flags: bit 0 drawn over roads, `0x1000_0010` secret.

## Nodes, roads and road looks

### Nodes

A node is 0x38 bytes:

| Offset | Type | Field |
|---|---|---|
| 0x00 | u64 | node uid |
| 0x08 | i32 x3 | x, y, z in 1/256 m (x east, y up, z south) |
| 0x14 | f32 x4 | rotation quaternion w, x, y, z |
| 0x24 | 16 bytes | not read |
| 0x34 | u32 | flags; bits 8 to 15 are the id of the country the node lies in (`country_id` of the country definitions); bits 5 to 7 and 28 to 30 the [vehicles kept off](#vehicles-kept-off-a-road) the items at the node |

Items refer to nodes by uid. Node positions are `i32 / 256` in meters. A node's facing is its quaternion applied to the game's forward axis (-Z): a node with no rotation faces north. As `[east, south]` the direction is `east = -2 (xz + wy)`, `south = -(1 - 2 (x^2 + y^2))`, normalized (zero if the quaternion points straight up or down). The same heading convention is used by the telemetry fixture (see [Heading and axis convention](../../docs/telemetry.md#heading-and-axis-convention)).

Heights: node `y` is the game's terrain height; values outside -500 to 5000 m are treated as placeholders and not used as elevation.

### Roads

A road item joins two nodes. Its centre line is a cubic Hermite curve between the two nodes with end tangents equal to the nodes' facing directions scaled by the distance between the nodes; the world reader draws it as 12 straight segments. Roads are `hidden` (not shown on the game's map) or `secret` (flag bit 16). Roads whose node is missing from the loaded sectors are skipped.

#### Vehicles kept off a road

Where a border, a weigh station or a bus lane has lanes of its own for some vehicles, the nodes along them say which of the player's vehicles are kept off: bit 5 trucks, 6 buses and 7 cars for the item that begins at the node, bits 28, 29 and 30 the same for the item that ends at it (`Node::closed_ahead`, `Node::closed_behind`). Bit 4 marks nodes where that changes and is not read. The names of the bits are those of [TruckLib](https://github.com/sk-zk/TruckLib) (`Node.cs`), which does not say whether a set bit opens or closes; that it closes is seen on the map. At the Obrežje border of ETS2 the road through the gate for trucks has the bits of buses and cars, the one the game's GPS leads a truck around has that of trucks.

Measured, base + DLC: 2,158 roads at 114 places of ETS2 and 281 at 18 of ATS keep some vehicle off, and the two nodes of a road agree on all but 41 and 4 of them. No road keeps off all three.

Road item counts, base + DLC: 257,936 (139,931 hidden); with the map mod set: 368,744 (202,164 hidden).

### Road looks

A road item names its look by token; looks come from `def/world/road_look*.sii` (example below). "Left" and "right" are relative to the road's direction (start node to end node).

```text
road_look : road.look1
{
    name: "Road 2 lanes double"
    road_size_left: 12.5
    road_size_right: 12.5
    road_offset: 2.0
    lanes_left[]: traffic_lane.road.motorway
    lanes_right[]: traffic_lane.road.motorway
}
```

`road_offset` is the gap in the middle (central reservation), `road_size_*` the width of a side in meters. Lane type names (`local`, `expressway`, `motorway`; in ATS `local`, `divided`, `freeway`; ...) carry speed class, rank and traffic rules but **no width**. Each lane type's `speed_class` comes from `traffic_lane*.sii`; each country's `speed_limits*.sii` gives per vehicle class (`car`, `truck`, `bus`) and per lane speed class a `limit`, `urban_limit` and `max_limit` in km/h, or mph for a country with `imperial_units: true`, which `scs-world` converts (0 means none; the first value of a class wins, so a mod's file after the game's does not override it). A road's limit follows from the speed class of its lanes and the country of its node.

**Lane variants.** The universal looks (`un ...`) serve for streets and motorways alike: their own lanes are `local`, and a `road_template_variant` of the look (`lane_variant: motorway`) gives them other lanes. Each side of a road item names its variant by token. `motorway`, `expressway` and `local_road` are also the names of the speed classes, so CabPilot takes them as the class of that side and does not read the variant blocks; other names (`tram`, `cargo`) are ignored. In one ETS2 build 26,270 visible roads have a universal look; the right side is `motorway` on 6,080 of them and `expressway` on 744. ATS has no variants of these names.

Measured, base + DLC (with the installed map mods in parentheses):

- 374 look definitions in 11 files (1,349 in 34 files; 1,348 distinct tokens, 1 redefined with different content, first kept). Every road finds its look.
- Lane counts are present in every look: 1+1 lanes 147,976 roads (57 %), 0+1 38,478, 0+2 23,019, 2+2 18,737, 0+0 15,534 (no traffic lane), 0+3 9,246, 3+3 2,119, plus 10 rarer layouts (17 in all). `0+n` is a one-way road.
- Widths are not available for most roads: only 32 of 374 looks state a side size; 14,036 roads (5.4 %) have a look that states a width (14,271, 3.9 %, with the mods). Of 30 looks with a left size and lanes, 18 differ from 4.5 m times their lanes (motorway-type looks are 8, 12.5 or 17 m for 2 or 3 lanes, because sizes include shoulders). The other 342 looks give no `road_size_*`; they name a road template (`template_right: "/road_template/..../x.pmd"`). That `.pmd` is a materials-and-parts descriptor of a few KB; the vertex geometry is in a separate `.pmg`. These template models are not read for roads, so road width and true lane positions are not known.
- Lane position of the truck relative to the road item's centre line, on recorded drives: on a 1+1 look the truck holds the right-hand lane, +1.84 to +1.92 m right of the centre line in the item's direction and -2.35 m against it. On other looks the offset is not a function of the lane count (four 2+2 looks gave 2.4, 3.8, 5.6 (a 3+3 look) and 6.6 m). On one-way looks every position travels with the item's direction but the lane can be on either side of the centre line (+1.94 m on a motorway, -1.78 m on a one-lane exit); `lanes_right` does not say which side. No per-item flag explaining the side was found (unresolved).
- A hypothesis on the road template geometry header, from five templates and not used: a `.pmg` has the same header as building models ([Model definitions and buildings](#model-definitions-and-buildings)); the box centre was left of the item for an exit lane and right for a two-lane one-way, but a symmetric box (-4.76 to 4.75 m) sat 1.65 m from the truck's lane, so the box alone does not give the lane. It includes shoulders and edges.

## Prefabs

A prefab is a junction, ramp, roundabout, depot, service area and so on, placed on map nodes. Three pieces are needed: the prefab **item** in a sector (token and world nodes), the **definition** (token to descriptor path, [Text definition files](#text-definition-files-sii--sui)) and the **descriptor** `.ppd` (the prefab's own geometry).

### Descriptor (.ppd)

Versions: 21 and later are read; below 21 gives `UnsupportedVersion`. Versions seen in real files: 25 (base + DLC: all 4,265; map mod set: 9,711 of 9,716) and 24 (5 in the map mod set). The layouts for 21 to 23 come from the format reference. A second mod set of 40 archives holds 17 files of version 21, 263 of 22 and 186 of 23, all read: for 22 and 23 the node directions, map, spawn and trigger points are sound and over 99 % of curves end where the next begins. The version 21 files hold no navigation curves, so its curve table is unconfirmed (ASSUMPTION). The same set holds 86 files of version 20, which are refused. From version 22 the table pointers move by 4 bytes ("shift"), and from version 24 a spawn point is 4 bytes longer.

Header:

| Offset | Type | Field |
|---|---|---|
| 0x00 | i32 | version |
| 0x04 | i32 | node count |
| 0x08 | i32 | navigation curve count |
| 0x10 | i32 | semaphore count |
| 0x14 | i32 | spawn point count |
| 0x20 | i32 | map point count |
| 0x24 | i32 | trigger point count |
| 0x2c (+4) | u32 | node table offset |
| 0x30 (+4) | u32 | navigation curve table offset |
| 0x3c | u32 | semaphore table offset (version 25; not read for others) |
| 0x3c (+4) | u32 | spawn point table offset |
| 0x4c (+4) | u32 | map point table offset |
| 0x50 (+4) | u32 | trigger point table offset |

"(+4)" means the offset is 4 higher for versions above 21 (0x30, 0x34, 0x40, 0x50, 0x54). Every table must fit the file (counts times entry size, plus offset); otherwise node and map point tables give `Corrupt`, while the spawn, trigger and navigation curve tables read as empty (not worth refusing a descriptor for). Spawn, trigger and curve tables over 10,000 entries read as empty.

Node (0x68 bytes): `f32 x` at 0x10, `f32 z` at 0x18 (prefab-local meters); direction x at 0x1c, z at 0x24; 16 lane slots (i32) at 0x28 (-1 = unused). Slots 0 to 7 name the navigation curves that start at the node (traffic entering the prefab), slots 8 to 15 those that end at it (traffic leaving). A slot naming a missing curve is dropped. The node's lane count is the number of used slots.

Map point (0x30 bytes): road look byte at 1 (low nibble = lane type code; 13 means an area such as grass or a building footprint, not a road); color flags byte at 2; nav flags byte at 5 (bit 1 = hidden control point); `f32 x` at 0x08, `f32 z` at 0x10; neighbour indices (`i32`, up to 6) at 0x14; neighbour count at 0x2c (more than 6 is `Corrupt`). A neighbour index must be below the point count.

Navigation curve (0x84 bytes, one lane of traffic inside the prefab): `u32` flags at 0x08; start x at 0x10, z at 0x18; end x at 0x1c, z at 0x24; start rotation quaternion (w, x, y, z) at 0x28; end rotation at 0x38; length at 0x48; up to 4 next-curve indices (`i32`, -1 = none) at 0x4c; count at 0x6c; the id of the semaphore its traffic obeys (`i32`, -1 = none) at 0x74. Curves are directed. If any curve is unreadable or non-finite, none are used (one bad curve would shift every index). Counts are checked; `next` indices outside the table are dropped. Navigation curves are used for lane and traffic direction; the straight links between map points are what is drawn.

Of the flags, bits 5 and 6 (`0x60`) say which vehicles the lane is for: `0x60` all, `0x20` small ones only, `0x40` large ones only, 0 the player only. The names are those of SCS's own [Blender Tools](https://github.com/SCSSoftware/BlenderTools) (`PNCF` in `consts.py`), and the field's place is that of [ConverterPIX](https://github.com/mwl4/ConverterPIX), which copies it unchanged. Measured, base + DLC: about 4 % of the ways through placed junctions have lanes for small vehicles only, and another 6 % have such a lane beside one for trucks.

Spawn point (0x20 bytes, 0x24 from version 24): `f32 x` at 0x00, `f32 z` at 0x08, `u32` type at 0x1c. Trigger point (0x30 bytes): action token `u64` at 0x04, `f32 x` at 0x1c, `f32 z` at 0x24.

Semaphore (0x54 bytes, a traffic light or a barrier): `f32 x` at 0x00, `f32 z` at 0x08; type `u32` at 0x1c; id `i32` at 0x20 (-1 = none); profile token `u64` at 0x38. Several can share an id, and the id is not the place in the table. [Traffic lights](#traffic-lights) says which are traffic lights.

Measured, base + DLC: 4,265 definitions in 37 files (4,265 distinct tokens, 0 defined twice with different descriptors); all 4,265 descriptors found and parsed; 3,870 have road links, 388 only control links, 7 only area outlines. With the installed map mod set mounted: 9,716 definitions in 82 files, all with a descriptor; 9,000 with road links, 624 only control links, 16 only area outlines, 76 draw nothing.

### Spawn point types and trigger actions

| Type | Meaning | Basis |
|---|---|---|
| 3 | gas station | folder agreement in the data (every descriptor of the gas folders has one); also in SCS's Blender-tools numbering |
| 4 | service (repair) | folder agreement; 331 merged service icons |
| 6 | weigh station | reference numbering (SCS Blender tools); not independently checked against folders |
| 7 | truck dealer | folder agreement |
| 13 | company | reference numbering; appears in company and depot prefabs |
| 15 | buy garage | reference numbering |
| 16 | recruitment agency | folder agreement |
| 18 | bus station | folder agreement |
| 14 | garage (seen with type 3 in the player-garage prefabs) | observed, not used for drawing |
| 1, 2, 9, 19, 20, 25 | unknown | appear in company and depot prefabs |
| 10 | unknown | appears in border, hotel, port and warehouse prefabs |
| 5, 8 | truck stop and hotel (reference numbering) | the game has no map icon for them (no material under `material/ui/map`); unverified beyond that |

The game does not document these numbers. Only types 3, 4, 6, 7, 15, 16 and 18 become facilities; all other types are read and ignored.

Trigger actions seen: `hud_parking` (902 points in base + DLC), `sv_unlock`, `cam7_on_off`. Rest areas ("sleep" icon on the in-game map) are `hud_parking` trigger points, plus parking map overlay items and trigger items carrying the `hud_parking` action. Whether the game shows an icon for every `hud_parking` point is unverified (about 5,800 remain after merging; company yards have their own parking points; ASSUMPTION: a parking point at a depot also has a bed).

### Descriptor path conventions

Some meaning lives in the descriptor's path, not in its fields:

- Roundabouts sit among the crossroads folders, so the file name is read: a name part (split on `_`, `.ppd` removed) equal to `round` or `rbt`, or starting with `roundabout`. `underground` or `surround` do not match. The name alone is not enough (forks carry `round` too, and some whole roundabouts lack it): the route graph also looks at the lanes (see [What becomes an edge](../map-build/README.md#what-becomes-an-edge)).
- Truck dealers: `.../truck_dealer/truck_dealer_<brand>.ppd` or `.../truck_dealer/<brand>/...`.
- Road works: a path containing `/roadwork/`. Level crossings: `rail<digit>_x_road` preceded by `_` or `/`.

### Traffic lights

Most junctions have places for traffic lights and few use them. A placed prefab has them when its item's flag bit 19 is set. Which of its semaphores are lights is said by their type: 2, 3, 4 and 7 are lights (plain, minor road, major road, blockable), 0 leaves it to the profile, and the others are barriers, models only and virtual ones, which the map does not use. The names are those of SCS's [Blender Tools](https://github.com/SCSSoftware/BlenderTools).

Profiles are in `def/world/semaphore_profile*.sii`: `tr_semaphore_profile : tr_sem_prof.<name>` with a list `type[n]` (or `type[]`) and perhaps `inherited`, a profile whose types count where this one gives none. The item's profile counts, or the descriptor's own when the item names none or one that is not defined. Entry `n` is for semaphore **id** `n`, and the last entry for every id past the end. Measured on the placed crossings of base + DLC: read by id, 6 lanes with a semaphore obey a mere model; read by place in the table, 1,794 do.

A light counts for a lane only when a navigation curve names its id; the traffic waits where that curve starts (median distance to the light: 4 m, against 5.5 m from its end). The signals of level crossings are left out. Base + DLC has 16,145 ways through a prefab with at least one light.

What a light shows, and for how long, is not in the telemetry SDK, so CabPilot knows only where lights are.

## Cities, companies, countries, ferries

- **Cities.** A city item carries the token of the unit name after `city.`. `city_name` is the default display name (a block without a non-empty `city_name`, or with a name that is no token, is skipped); `country` (a country key such as `germany`, lower-cased; it names the country the city is in, as `country_data`'s unit does) is kept for the route graph. `city_name_localized` (`@@key@@`) is a key into the English localization (`locale/en_us`), read without its `@@` marks; the label is that text (Copenhagen for `København`, Cologne for `Köln`), else `city_name`. In the base game with the Scandinavia and the other maps, 393 of 400 city definitions have such a text and 79 of them differ from `city_name`. `population` is read if numeric. Mods add `def/city*.sii` beside the base files, and may keep the units in subfolders that those files `@include`; `scs-world` follows the includes of city and company files (at most 4 deep, 4,096 files and 8 MiB a file).
- **Companies.** Company items give the city token, the company token and node uids with a marker each. The company definitions ([Text definition files](#text-definition-files-sii--sui)) give each token its display name, which the route graph keeps; the logo comes from the logo material ([Facilities, overlays and icons](../scs-world/README.md#facilities-overlays-and-icons)).
- **Countries.** `country_data : country.data.<key>` gives `country_id` (matches the node flag bits 8 to 15), `name` (in the country's own language) and `pos: (x, y, z)` (label position in world meters; x east, z south used). A block without name or position is skipped; the same country in two files is listed once (by name). Speed limits live in `def/country/<key>/`, where `<key>` is the part of the unit name after the last dot, lower-cased.
- **Ferries and trains.** A port definition gives a token, `ferry_name` (often in the language of the country) and `ferry_name_localized`, a key into the English localization as for cities. ProMods has the key in `ferry_name` itself (`@@hopa@@`). A connection `conn.<from>.<to>` has `connection_positions[n]` (`(x, y, z)` in 1/256 m, divided by 256 on reading) and `connection_directions[n]` (a vector, not normalized), `distance` (km) and `time` (game minutes); positions and directions must pair up by index or the connection is dropped. Each connection is one way; a line back is its own entry. Port positions come from the ferry items. Base + DLC: 69 lines drawn.
- **Traffic icons.** Level crossings and road works are recognised from prefab descriptor paths ([Descriptor path conventions](#descriptor-path-conventions)), traffic lights from semaphores ([Traffic lights](#traffic-lights)), speed cameras from a locator in their model ([Speed cameras](#speed-cameras)); the game has no map icon for them.

## Model definitions and buildings

`model_def : model.<name>` with `model_desc: "/<path>.pmd"` maps a token to a description file. A model counts as a building if its path starts with `model/` or `model2/` (the same tree in newer packs) followed by `building/`, or by `panorama/` and a path containing `building`. Its geometry file is the same path with `.pmg`.

The `.pmg` header (version byte 21, then the ASCII bytes `gmP`, so the word is `0x506d6715`):

| Offset | Type | Field |
|---|---|---|
| 0x00 | u8 | version (21; other values are `Corrupt`) |
| 0x01 | 3 bytes | `gmP` |
| 0x04 | 5 x u32 | piece, part, bone, weight, locator counts (only the last, at 0x14, is read, for [speed cameras](#speed-cameras)) |
| 0x18 | u64 | skeleton hash (not read) |
| 0x20 | f32 x3 | box centre (not read) |
| 0x2c | f32 | box diagonal (not read) |
| 0x30 | f32 x3 | box start corner x, y, z (model's own axes, meters) |
| 0x3c | f32 x3 | box end corner x, y, z |
| 0x50 | u32 | offset of the locators |
| 0x58 | u32 | offset of the texts |

The box gives a rectangle on the ground (x and z) and a height (`end y - start y`). Non-finite values are `Corrupt`. The rest of the model format (vertices, materials) is not read.

### Speed cameras

Nothing on the map says that a sign is a speed camera; its model does. A locator of the `.pmg` is 0x2c bytes, with the offset of its hookup in the texts as an `i32` at 0x28 (-1 = none). A camera has one or more locators on the road whose hookup is `speedcam.20`, `speedcam.r` or, in ATS, `speedcam.11` (what follows the dot is not used). Signs that warn of a camera have none, and neither have the dummies (`speedcamera_hw_uk_fake`). `speedcam.toll`, in six prefabs of Scandinavian tolls, is not a speed camera and is left out.

Every sign model is looked into. Of the other models only those with `speedcam` or `speed_cam` in their path are, as all of them together are over 4 GB in each game; in the base games and their DLCs no other model has the locator. Base + DLC: 709 cameras in ETS2, all of them road side items, most in `.aux` files; 5 in ATS, all of them model items.

Model items (kind 5) hold the model token, a node uid and a scale along the model's own axes (x, y up, z). The footprint is the box corners scaled by `(sx, sz)`, turned to the node's facing (angle `atan2(east, -south)` of the node's forward vector, so a node with no turn faces north), moved to the node position; height is the box height times `sy`. A model whose node has no usable facing, or a non-finite or non-positive result, has no footprint.

Measured (base + DLC): 1,855 building definitions, none without a readable `.pmg`; 177,382 buildings among the model items. Four footprint variants were tried against the visible roads: the formula above overlaps a road for 303 of 177,642 footprints (0.17 %), the reference's formula (box moved by its centre twice, turned half a turn the other way) for 682, other variants for 455 to 602. The height factor and extrusion opacity used for drawing are a look, not measured.

## Ground and water

The game has no item for water. It is ground with a water material: a terrain strip (kind 1) or a Bezier patch (kind 39), in the `.aux` sectors for the most part. A material is water if the `effect` of its `.mat` file is `eut2.water` or begins with `eut2.water.` (70 materials in ETS2, 74 in ATS); names do not tell (`tx_field_watermelon_height.mat`). `Sector::surfaces` reads only the surfaces with a quad of such a material, `Sector::ground` those with a quad of any other, and the ground beside the roads.

Offsets are relative to the body start (flags), as in [Map sectors](#map-sectors).

| Item | Fields |
|---|---|
| Terrain | start and end node uids at 0x05 and 0x0D; right side: size u16 at 0x57 in 0.1 m, then profile token u64 and coefficient f32 at the start node (0x59) and at the end node (0x65); left side: the same from 0xA5; the quad block of the right side comes first. All but the nodes 4 bytes nearer below version 903 |
| Road | profiles and coefficients in the body; sizes and quads in the `.data` file beside the `.base` file, in one entry per road, in the order of their uids. From the uid: right size u16 at 0x28, right quad block at 0x62. From the end of that block: left size at 0x18, left quad block at 0x52. What follows has no known length, so an entry is found by its uid |
| Bezier patch | 16 control points f32 x3 at 0x05, from the node, not turned with it; node uid at 0xC9 |

A quad block: materials (u16 count, then token u64 and 2 bytes each), colors (u16 count, 4 bytes each), columns u16, rows u16, quads (i32 count, 4 bytes each, row by row; the low byte holds the indices of two materials, 4 bits each), moved corners (i32 count, then row u16, column u16, f32 x3), normals (i32 count, 0x10 bytes each).

- **Two materials.** They are the same one in 99.4 percent of the quads of surfaces with water (4 sectors); the first (the low bits) is taken. In 3,028 blocks each index was below the number of materials.
- **Strip.** Rows are even steps along the Hermite curve between the nodes (the curve of a road). Each goes out square to the direction the nodes face, blended from one node to the other, and not square to the curve. Columns have the widths of the profile; its last width repeats, and the last column ends at the side's size.
- **Height of a strip.** That of the curve between the nodes, plus the height of the profile at that distance times the coefficient. A profile's heights are from the line, not from column to column, and go evenly from one to the next. Along the strip the start's profile and coefficient go over into the end's.
- **Beside a road** the strip begins at the road's edge: its width by the look, or 4.5 m for each lane. A road with the size 0 on a side has no ground there; on a bridge that is both sides.
- **Moved corners** are positions from the start node along the world's axes, not shifts. A few lie outside the grid and are ignored.
- **Patch.** ASSUMPTION: rows of quads follow the first index of the control points. It matters only for a patch that is water in part.

Checked against the bounding box each item stores, which has a margin of 0.13 m: the median difference is that margin, for strips with and without moved corners and for patches. For heights the least of each box is met to 0.01 m by the median strip (2,037 strips of two sectors, moved corners included) and to 0.6 m by 90 percent. For strips without moved corners 95 percent are within 1.4 m (ETS2, 6,423 strips) and 1.9 m (ATS, 3,890).

## Photo albums and localization

- `locale/en_us/*.sui` and `*.sii`: `key[]: "name"` and `val[]: "text"` lines; keys and values pair by position (a file whose counts differ yields only the pairs both sides have). `\n` in a value becomes a space. The first value of a key wins. Only the English locale is read.
- `def/photo_album/viewpoints.sui` and `landmarks.sui`: `photo_album_item : album.<group>.<name>` blocks with `name: "@@key@@"` and `objects_uid[]: 0x...` (hex or decimal uids of items). The map uses it to name viewpoints (by cutscene item uid) and landmarks (by overlay item uid, when `landmark_<token>` has no text).
- A missing name leaves the icon without a label, never without the icon.
- Real data: a full Europe build gave 96 distinct labels in zoom-14 tiles.
