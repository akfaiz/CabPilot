# scs-world

The game's map as geometry: definitions, sectors, prefab placement, and road and prefab shapes in world meters. It builds on `scs-vfs` (the mounted archives) and `scs-map` (the formats), and neither draws nor writes.

| Module | What |
|---|---|
| crate root | `Library` (definitions), `Sectors` (what is placed), prefab placement and shape, road lines, building footprints, traffic lights, speed cameras |
| `facilities` | The places the game's map marks with an icon |
| `mounting` | Mounts the game's archives, then mods |

[`map-check`](../../tools/map-check/README.md) checks it against real files. What was measured on and shared conventions are in [Game file formats](../../docs/game-formats.md).

## Placement

A prefab item lists the world nodes it hangs on; the descriptor lists the same connection points in its own coordinates. The pairing rule that fits the data:

- Item node `i` is descriptor node `(origin + i) mod n`, where `origin` is the byte stored in the prefab item (0 to 5) and `n` the descriptor's node count.
- The prefab is turned so that the pinned node's descriptor direction equals the world node's forward direction (no half turn), and moved so the pinned node sits on its world node. The code pins item node 0 to descriptor node `origin mod n`. A prefab point `p` goes to the world by rotating `p - pinned_position` by the angle and adding the world node position.

The rule is rejected if the item lists a different number of nodes than the descriptor has.

Measurement over base + DLC: largest distance of any node of a placed prefab from where the map puts it, for the four possible rules:

| Pairing | Half turn | Within 0.5 m | Median | 90th percentile | Worst |
|---|---|---|---|---|---|
| node `i` = node `i` | no | 63.6 % | 0.002 m | 25.5 m | 1000 m |
| node `i` = node `i` | yes | 0.6 % | 56.9 m | 118 m | 2277 m |
| node `i` = node `(origin + i) mod n` | no | 100.0 % (rounded) | 0.002 m | 0.006 m | 3.05 m |
| node `i` = node `(origin + i) mod n` | yes | 0.0 % | 60.0 m | 118 m | 2277 m |

74,580 prefab items in base + DLC: every one has a definition and a descriptor; 27 list fewer than 2 nodes; 74,553 are testable. With the installed map mod set: 107,046 items, 1 without a definition, 96 under 2 nodes, 106,949 tested; same winner (median 0.002 m, 90th percentile 0.005 m, worst 3.05 m). The worst prefab (3.05 m) was not investigated. The simple "node `i` = node `i`" rule is right only when `origin` is 0, which is why it scores 63.6 %.

## Nodes with one uid

A sector file lists every node its items hang on, so a node at the side of a sector is in two files, at the same place or some meters off; the one read last counts. Two nodes of one uid that are more than 1 km apart are two nodes: the later one, and what hangs on it in its file, gets another uid. The base games have none. ProMods has one, 116 km apart: without this, two roads by Oradea, and the ground beside them, go on to Baiji in Iraq.

## Drawn shape: road links and control links

Prefab road lines are the straight links between map points. Links touching an area point (lane type 13) are not road. A link is listed from both ends and kept once.

Control links: a descriptor flags some map points hidden (control points). When the descriptor has a second, visible skeleton (more map points than `nodes + 1`, as in a crossroads with a hidden copy), links that touch a hidden point are control links and not road. When it has none (a plain T: three nodes plus the centre, four points, all flagged hidden), those hidden-flagged links are the road. Area outlines: chains of area points walked through unvisited neighbours; a ring needs 3 or more points; the color flags byte of the first point is kept. Color flag "light" is for areas one can enter, "dark" for buildings and "green" for grass and what is closed off ([SCS Blender Tools](https://github.com/SCSSoftware/BlenderTools)).

The game's real lanes are the navigation curves; a curve in a prefab is drawn as the lines between its map points.

## Facilities, overlays and icons

`scs-world::facilities` turns prefab spawn and trigger points, overlays, triggers and cutscenes into `Facility { kind, position, label }`. Hidden prefabs give none. Two of one kind within 25 m are merged (a station has several pumps; a rest area several trigger points).

| Kind (`name`) | Source | Icon material under `material/ui/map` |
|---|---|---|
| `gas` | spawn type 3 | `gas_ico` |
| `service` | spawn type 4 | `service_ico` |
| `weigh` | spawn type 6 | `weigh_station_ico` |
| `dealer` | spawn type 7 (label: brand from the prefab path; `mb` is Mercedes-Benz, `westernstar` is Western Star, `daf` and `man` upper case) | `dealer_ico` |
| `garage` | spawn type 15 | `garage_large_ico` |
| `recruitment` | spawn type 16 | `recruitment_ico` |
| `parking` | `hud_parking` trigger points in prefabs, trigger items with that action, overlay type 1 | `parking_ico` |
| `landmark` | overlay type 4; label from localization key `landmark_<token>`, else the photo album entry for the item uid | `photo_sight_not_captured` |
| `bus` | spawn type 18 | `bus_ico` |
| `viewpoint` | cutscene items with low flag byte 0; label from the photo album | `viewpoint` |

Real counts after merging, base + DLC: 1,934 gas, 5,784 parking, 331 service, 16 weigh, 145 dealers, 237 garages, 137 recruitment, 194 landmarks, 114 bus stations, 137 viewpoints. The map file holds no photo progress, so the captured (orange) landmark state cannot be shown; only the grey `photo_sight_not_captured` picture is available.

Icon files: `material/ui/map/<name>.mat` is a text material naming a texture (`source : "<file>.tobj"`; the name must end `.tobj`, contain only `[A-Za-z0-9_-./]` and no empty or `..` component, or the material is refused). All facility icons are signed-distance-field textures (material effect `ui.sdf.rfx`):

- The texture is 32 x 32 `B8G8R8X8` (DXGI 88) with a 256-byte row pitch.
- Each of the four bytes of a pixel is the distance to the edge of one shape (128 is the edge).
- Material rows `aux[1]` to `aux[4]` hold the four shape colors (RGBA, 0 to 1); `aux[0]` holds the picture size.
- How the fields are rendered is in [map-pipeline.md](../../docs/map-pipeline.md). The distance-field colors and gamma step follow other projects' format notes; the result was compared by eye with the in-game icons, not against the game's shader (unverified).

Road shields are plain textures: `material/ui/map/road/road_<token>.mat` (833 distinct shields used on the map). A few overlay pictures in the same folder are distance fields like the facility icons: `border_ico`, `port_overlay`, `quarry`, `toll_ico` and `train_ico` in ETS2, `agri_check`, `border_ico`, `port_overlay` and `toll_ico` in ATS. The texture of `weigh_ico` is one too (the same as `weigh_station_ico`), but its material says plain and has no colors, so `map-build` takes the material of `weigh_station_ico`. Ferry ports and train terminals use the shield tokens `port_overlay` and `train_ico`.

Company logos: `material/ui/company/small/<company>.mat`, whose `source : "x.tobj"` names the picture; about 52 companies are variants of a group (for example `batisse_base`, `agrominta_a`) whose material points to the group's one picture, so the logo is found through the material, with `<company>.tobj` as the fallback. The source path must stay inside the logo folder. All 289 distinct companies of base + DLC resolve.

Not read: truck stop and hotel spawn points (types 5 and 8; the game has no map icon for them).

## Coach stops

`coach_stops` gives the places coach jobs call at, from the bus stop items (322 in base + DLC, each at the node it names). By flag bit 0 an item is one of:

- **A city's coach station** (224): the item holds the city token, and no city has two.
- **A tourist stop** (98): the item's city is not what tells it apart, so it takes the token of the nearest photo album viewpoint within 200 m. Each found its own, the farthest 112 m away.

## Agreement with recorded drives

The prefab and road geometry were compared with the truck's real position on two recordings (distance to the nearest road curve or prefab link, moving positions only):

| Drive | Positions | Geometry | Median | Within 10 m | Notes |
|---|---|---|---|---|---|
| Iceland, about 1.0 km, rural | 883 | roads only | 2.12 m | 82.0 % | 159 positions over 10 m |
| | | + prefab road links | 2.08 m | 84.5 % | |
| | | + inside prefab area outline | | 99.8 % (881 of 883) | 135 of the remaining 137 are inside a depot yard or service area outline; 2 unexplained |
| Düsseldorf, about 6.3 km, city streets, motorway exits and joins, trams, two small roundabouts | 5,347 | roads only | 2.59 m | 87.7 % | |
| | | + prefab road links | 2.18 m | 99.8 % | farthest 11.9 m; 94.6 % of positions heading along the nearest line |

On one roundabout type (`round_narrow`, 2 instances, 4 nodes, 36 road links) 194 positions had a roundabout shape as their nearest line: median 1.02 m, 90 % within 2.05 m, worst 3.12 m. A median near 2 m is the truck's lane offset from the centre line, not a map error. Not checked: larger roundabouts and other roundabout types, ramps in DLC regions, map mods, left-hand traffic countries, ferries.
