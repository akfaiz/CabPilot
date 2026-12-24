# map-build (command line)

Builds a map package and route graph from the game's files, without the desktop app. This tool and the desktop's `--map-build` flag both call the library in [`crates/map-build`](../../crates/map-build/README.md).

```text
map-build build <game folder> --out <package.pmtiles> --user-dir <game user folder> --profile <ID> --profile-file <profile.sii>
          [--dir map/europe] [--module europe] [--bounds minx,minz,maxx,maxz]
          [--min-zoom N] [--max-zoom N] [--coast auto|background|roads]
map-build profiles --user-dir <game user folder> --root <profiles folder> [--root ...] [--game-dir <game folder>] [--only <ID>]
map-build identity <game.log.txt>
map-build profile <profile.sii>
```

- `build` needs `--user-dir`, `--profile` and `--profile-file` together; there is no `--mod` option (a profile's mods come from its own `profile.sii`). `<ID>` is the profile's folder name (the hex of its UTF-8 name). Defaults: `--dir map/europe`, `--module europe`, zoom 6 to 14, or 4 to 14 for a map that goes on to the whole world (maximum allowed 24), whole map when `--bounds` is absent (game meters, x east, z south), `--coast auto`.
- Output: `<out>` (PMTiles v3), its manifest `<out>.manifest.json`, and the route graph `<out>.cabroute`. Details in [map-pipeline.md](../../docs/map-pipeline.md) and [navigation.md](../../docs/navigation.md). The build fails if the profile's mods or game files change while it runs.
- `profiles` is what the service runs to list profiles: it looks only in the `--root` folders and prints one `@cabpilot` message per profile, with profile names and paths in it.
- `identity` prints the module, archive counts and the `sourceMapId` the game log implies; `profile` lists a profile file's map module and active mods.
- Exit code 2 and a message on stderr on any error.

The service runs the same code as `cabpilot --map-build build ...` and publishes the result into `maps/` (see [apps/desktop/README.md](../../apps/desktop/README.md)). `cargo run -p companion-service --example build_map -- [--data-dir DIR] [--user-dir DIR] [--game-dir DIR] [--tool PATH] [--profile NAME] [--list-profiles]` runs that job with its states printed; use a scratch `--data-dir`.
