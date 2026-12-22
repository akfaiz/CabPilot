# Crates

The Rust libraries of CabPilot, and the plugin the game loads. The programs that use them are in [`apps/desktop`](../apps/desktop/README.md) and [`tools`](../docs/development.md#developer-tools). How the parts work together at run time is in [Architecture](../docs/architecture.md).

## Dependencies

An arrow points from a crate to one it depends on. Test-only dependencies are left out.

```mermaid
flowchart TD
    subgraph apps["apps"]
        desktop["cabpilot-desktop"]
    end
    subgraph service["Service"]
        companion-service
        companion-server
        cabpilot-protocol
    end
    subgraph maps["Maps and routes"]
        map-build-core["map-build<br/>(map-build-core)"]
        map-tiles
        map-route
    end
    subgraph files["Game files"]
        scs-world
        scs-vfs
        scs-map
        scs-archive
    end
    subgraph telemetry["Telemetry"]
        telemetry-plugin
        telemetry-ipc
        scs-sdk-sys
    end

    desktop --> companion-service
    desktop --> map-build-core
    desktop --> map-tiles

    companion-service --> companion-server
    companion-service --> cabpilot-protocol
    companion-service --> scs-vfs
    companion-service --> map-tiles
    companion-server --> cabpilot-protocol
    companion-server --> map-route
    companion-server --> telemetry-ipc

    map-build-core --> cabpilot-protocol
    map-build-core --> map-route
    map-build-core --> map-tiles
    map-build-core --> scs-world
    map-build-core --> scs-vfs
    map-build-core --> scs-map

    scs-world --> scs-vfs
    scs-world --> scs-map
    scs-world --> scs-archive
    scs-vfs --> scs-archive

    telemetry-plugin --> scs-sdk-sys
    telemetry-plugin --> telemetry-ipc
```

Two links are not dependencies:

- The plugin runs inside the game and `companion-server` on the desktop. They share only the memory region that `telemetry-ipc` defines.
- `companion-service` does not link `map-build-core`. It starts the desktop executable again with `--map-build`, so game and mod files are parsed in a process of their own.

## Rules

- `scs-*`, `map-tiles`, `map-route`, `telemetry-ipc` and `cabpilot-protocol` never depend on the server, the service or the UI.
- `companion-service` never depends on GPUI.
- `telemetry-plugin` depends only on `scs-sdk-sys` and `telemetry-ipc`, so the game loads no network, TLS or parser code.

A change to the dependencies updates the diagram in the same change.

## The crates

| Crate | What it does |
|---|---|
| [cabpilot-protocol](cabpilot-protocol/README.md) | The wire contract: LAN API messages, pairing link, discovery, and the messages of the map-build child |
| [companion-server](companion-server/README.md) | The LAN API: pinned TLS, pairing, telemetry stream, routes and map downloads |
| [companion-service](companion-service/README.md) | What the desktop app does, without its UI: server lifecycle, admin commands, map build job, plugin installer |
| [map-build](map-build/README.md) | Builds a map package and route graph from the game's files (package name `map-build-core`) |
| [map-tiles](map-tiles/README.md) | Projection, vector tiles and the PMTiles package |
| [map-route](map-route/README.md) | The road graph: its file format, snapping, routing and search |
| [scs-world](scs-world/README.md) | The game's map as geometry: placement, shapes and facilities |
| [scs-map](scs-map/README.md) | Parses sectors, prefab descriptors and definition files |
| [scs-vfs](scs-vfs/README.md) | Mounts archives in the game's order; reads the game log and profiles |
| [scs-archive](scs-archive/README.md) | Reads HashFS and ZIP archives |
| [telemetry-plugin](telemetry-plugin/README.md) | The plugin the game loads (`cabpilot_telemetry.dll`) |
| [telemetry-ipc](telemetry-ipc/README.md) | The shared-memory layout between the plugin and the desktop |
| [scs-sdk-sys](scs-sdk-sys/README.md) | FFI definitions of the SCS Telemetry SDK |
