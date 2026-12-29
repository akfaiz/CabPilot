//! UI integration tests for the map preview: a real package is written, opened
//! from the Maps page in a window of its own, drawn, zoomed, searched and closed,
//! in headless windows.

use std::io::Write as _;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cabpilot_desktop::features::maps::{MapPreview, Maps};
use cabpilot_desktop::model::ServiceModel;
use cabpilot_desktop::platform::game_mode::InGameMode;
use cabpilot_desktop::settings::{self, MapType};
use companion_service::{
    AdminApi, AdminStatus, CommandError, MapBuildPhase, MapBuildState, MapPart, ProfileRef,
    PublishedMap,
};
use flate2::{Compression, write::GzEncoder};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, ScrollDelta, SharedString, TestAppContext,
    WindowBounds, WindowOptions, point, px, size,
};
use map_route::GraphBuilder;
use map_tiles::{
    LayerBuilder, LayerInfo, MercatorProjection, PmtilesWriter, ProfileInfo, TileBuilder, TileId,
    VectorInfo, VectorTile, encode_png,
};

const MAP_ID: &str = "blake3:preview";
const OTHER_ID: &str = "blake3:other";

/// A folder that is removed when the test ends.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("cabpilot-preview-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One tile with a prefab area, a motorway across it and a city in the middle.
fn tile_bytes() -> Vec<u8> {
    let mut roads = LayerBuilder::new("roads", 4096);
    roads.add_line_string(&[vec![[0, 0], [4096, 4096]]], &[("class", "motorway")]);
    let mut prefabs = LayerBuilder::new("prefabs", 4096);
    prefabs.add_polygon(
        &[vec![[512, 512], [3584, 512], [3584, 3584], [512, 3584]]],
        &[("color", "green")],
    );
    let mut places = LayerBuilder::new("places", 4096);
    places.add_point([2048, 2048], &[("name", "Koeln"), ("rank", "1")]);
    let mut pois = LayerBuilder::new("pois", 4096);
    pois.add_point([1024, 3072], &[("kind", "gas"), ("name", "Fuel")]);
    let mut logos = LayerBuilder::new("logos", 4096);
    // The package has no picture of this name: it is left out, and nothing fails.
    logos.add_point([3072, 1024], &[("logo", "nobody")]);
    let mut tile = TileBuilder::new();
    tile.add_layer(roads);
    tile.add_layer(prefabs);
    tile.add_layer(places);
    tile.add_layer(pois);
    tile.add_layer(logos);
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(&tile.encode()).unwrap();
    gzip.finish().unwrap()
}

/// A package of the 16 tiles of zoom 6 that hold a game square of 2000 km.
fn write_package(path: &Path) {
    write_package_with(path, None);
}

fn write_package_with(path: &Path, heights: Option<Vec<u8>>) {
    let mut writer = PmtilesWriter::create(path).unwrap();
    if let Some(heights) = heights {
        writer.set_heights(heights);
    }
    writer
        .add_image(
            "facility-gas",
            &encode_png(16, 16, &[200; 16 * 16 * 4]).unwrap(),
        )
        .unwrap();
    let data = tile_bytes();
    for y in 30..=33 {
        for x in 30..=33 {
            writer
                .add_tile(&VectorTile {
                    id: TileId { zoom: 6, x, y },
                    data: data.clone(),
                })
                .unwrap();
        }
    }
    writer
        .finish(&VectorInfo {
            map_id: MAP_ID.into(),
            source_map_id: "blake3:source".into(),
            profile: ProfileInfo {
                id: "416C6578".into(),
                name: "Alex".into(),
            },
            game: "ets2".into(),
            module: "europe".into(),
            build_mode: "test".into(),
            game_version: None,
            parser_version: "0.1.0".into(),
            projection: MercatorProjection::new(-1_000_000.0, -1_000_000.0, 2_000_000.0).unwrap(),
            home: None,
            extent: 4096,
            min_zoom: 6,
            max_zoom: 8,
            layers: vec![
                LayerInfo::roads(),
                LayerInfo::prefabs(),
                LayerInfo::places(),
            ],
            capabilities: vec![],
            left_out: vec![],
            warnings: vec![],
        })
        .unwrap();
}

/// The route data beside the package at `path`: two cities, with a depot in one.
fn write_places(path: &Path) {
    let mut graph = GraphBuilder::new();
    graph.add_place(1, 0, [100_000.0, -200_000.0]);
    graph.add_place(1, 10, [100_500.0, -200_000.0]);
    graph.add_place(2, 0, [-300_000.0, 50_000.0]);
    graph.name_city(1, "Köln");
    graph.name_city(2, "Kiel");
    graph.name_company(10, "Stokes");
    let mut file = path.as_os_str().to_owned();
    file.push(".cabroute");
    std::fs::write(file, graph.finish("blake3:source").to_bytes()).unwrap();
}

/// Answers where the package is, and records deletions.
struct PreviewApi {
    status: Mutex<AdminStatus>,
    package: Option<PathBuf>,
    deleted: Mutex<Vec<String>>,
}

impl PreviewApi {
    fn new(package: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(status()),
            package,
            deleted: Mutex::new(Vec::new()),
        })
    }
}

impl AdminApi for PreviewApi {
    fn status(&self) -> AdminStatus {
        self.status.lock().unwrap().clone()
    }

    fn begin_pairing(&self, _: Option<Ipv4Addr>) -> Result<(), CommandError> {
        Ok(())
    }

    fn cancel_pairing(&self) {}

    fn answer_approval(&self, _: u64, _: bool) -> bool {
        false
    }

    fn revoke_device(&self, _: &str) -> Result<(), CommandError> {
        Ok(())
    }

    fn delete_map(&self, id: &str) -> Result<(), CommandError> {
        self.deleted.lock().unwrap().push(id.to_owned());
        Ok(())
    }

    fn map_package_path(&self, _: &str) -> Option<PathBuf> {
        self.package.clone()
    }
}

fn status() -> AdminStatus {
    AdminStatus {
        map_packages: vec![PublishedMap {
            complete: true,
            left_out: vec![],
            id: MAP_ID.into(),
            game: Some("ets2".into()),
            module: Some("europe".into()),
            size_bytes: 28_000_000,
            built_ms: 0,
            profile: ProfileRef {
                id: "416C6578".into(),
                name: "Alex".into(),
            },
            source_map_id: "blake3:source".into(),
        }],
        ..AdminStatus::default()
    }
}

async fn open_maps(
    cx: &mut TestAppContext,
    api: Arc<PreviewApi>,
) -> (AnyWindowHandle, Entity<Maps>, Entity<ServiceModel>) {
    open_maps_in(cx, api, 1100.).await
}

async fn open_maps_in(
    cx: &mut TestAppContext,
    api: Arc<PreviewApi>,
    height: f32,
) -> (AnyWindowHandle, Entity<Maps>, Entity<ServiceModel>) {
    // The map is drawn by a thread of its own, which wakes the window when a picture is there.
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    let model = cx.update(|cx| cx.new(|_| ServiceModel::new(api)));
    let (handle, maps) = cx
        .update(|cx| {
            let model = model.clone();
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(900.), px(height)),
                    ))),
                    ..Default::default()
                },
                cx,
                move |_, cx| cx.new(|cx| Maps::new(model, cx)),
            )
        })
        .await
        .expect("open test window");
    (handle, maps, model)
}

fn press_preview(cx: &mut TestAppContext, page: AnyWindowHandle, id: &str) {
    cx.update_window(page, |_, window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from(format!("preview-map-{id}")), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Clicks Preview and lets the package open. Returns the window the map is in.
fn open_preview(cx: &mut TestAppContext, page: AnyWindowHandle) -> AnyWindowHandle {
    press_preview(cx, page, MAP_ID);
    let windows = cx.windows();
    assert_eq!(windows.len(), 2, "the preview has a window of its own");
    let window = *windows.iter().find(|window| **window != page).unwrap();
    settle(cx, window);
    window
}

/// The first paint says how big the view is, which asks for its picture.
fn settle(cx: &mut TestAppContext, window: AnyWindowHandle) {
    for _ in 0..3 {
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn map_of(cx: &mut TestAppContext, maps: &Entity<Maps>) -> Entity<MapPreview> {
    cx.update(|cx| {
        let screen = maps.read(cx).preview().expect("a preview is open");
        screen.read(cx).map().clone()
    })
}

fn zoom_of(cx: &mut TestAppContext, maps: &Entity<Maps>) -> f64 {
    let map = map_of(cx, maps);
    cx.update(|cx| map.read(cx).zoom().expect("the package is open"))
}

fn marked(cx: &mut TestAppContext, maps: &Entity<Maps>) -> Option<SharedString> {
    let map = map_of(cx, maps);
    cx.update(|cx| map.read(cx).marked())
}

#[gpui_kit::test]
async fn a_map_is_previewed_zoomed_and_closed(cx: &mut TestAppContext) {
    let dir = Dir::new("open");
    write_package(&dir.path("map.pmtiles"));
    let api = PreviewApi::new(Some(dir.path("map.pmtiles")));
    let (page, maps, _) = open_maps(cx, api).await;
    let handle = open_preview(cx, page);

    cx.update_window(handle, |_, window, _| {
        let map = window.find("map-preview-surface");
        assert_eq!(map.label(), Some("Map preview"));
        // The map has all of the window.
        assert_eq!(map.bounds().size, window.viewport_size());
    })
    .unwrap();
    // The thread that draws answers: with a picture, or with why this machine can draw none.
    let preview = map_of(cx, &maps);
    let started = std::time::Instant::now();
    let answered = loop {
        cx.run_until_parked();
        let (drawn, problem) = cx.update(|cx| {
            let preview = preview.read(cx);
            (preview.is_drawn(), preview.problem().map(str::to_owned))
        });
        if drawn || problem.is_some() {
            break problem;
        }
        assert!(
            started.elapsed().as_secs() < 30,
            "no picture and no problem"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    drop(preview);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        // The map can be moved either way; a problem is said over it.
        let said = window.try_find("map-preview-problem").is_some();
        assert_eq!(said, answered.is_some(), "{answered:?}");
    })
    .unwrap();

    let whole = zoom_of(cx, &maps);
    cx.update_window(handle, |_, window, cx| {
        window.click("preview-zoom-in", cx);
    })
    .unwrap();
    assert!((zoom_of(cx, &maps) - (whole + 1.0)).abs() < 1e-9);

    // Out again: back to the whole map, and no farther, since the whole map is all there is.
    cx.update_window(handle, |_, window, cx| {
        window.click("preview-zoom-out", cx);
        window.click("preview-zoom-out", cx);
    })
    .unwrap();
    assert!((zoom_of(cx, &maps) - whole).abs() < 1e-9);

    cx.update_window(handle, |_, window, cx| {
        window.click("preview-fit", cx);
    })
    .unwrap();
    assert!((zoom_of(cx, &maps) - whole).abs() < 1e-9);

    // The window is closed as any other, and the page knows.
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows(), [page]);
    assert!(cx.update(|cx| maps.read(cx).preview().is_none()));
    open_preview(cx, page);
}

#[gpui_kit::test]
async fn a_place_is_found_by_name_and_marked(cx: &mut TestAppContext) {
    let dir = Dir::new("search");
    write_package(&dir.path("map.pmtiles"));
    write_places(&dir.path("map.pmtiles"));
    let (page, maps, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    let handle = open_preview(cx, page);

    // Without the accent, and Enter goes to the best match.
    let find = |cx: &mut TestAppContext, text: &str, key: &str| {
        cx.update_window(handle, |_, window, cx| {
            window.press("ctrl-f", cx);
            window.press("ctrl-a", cx);
            window.input(text, cx);
        })
        .unwrap();
        settle(cx, handle);
        cx.update_window(handle, |_, window, cx| window.press(key, cx))
            .unwrap();
        settle(cx, handle);
    };
    find(cx, "koln", "enter");
    assert_eq!(marked(cx, &maps).as_deref(), Some("Köln"));
    // The deepest tiles are of zoom 8 here, and the view goes 2 beyond.
    assert!((zoom_of(cx, &maps) - 10.0).abs() < 1e-9);
    cx.update_window(handle, |_, window, _| {
        assert_eq!(window.find("map-preview-mark").label(), Some("Köln, City"));
        // The mark is over the middle of the view, where the place is.
        let mark = window.find("map-preview-mark").bounds();
        let middle = window.viewport_size().width / 2.;
        assert!((mark.center().x - middle).abs() < px(1.), "{mark:?}");
        assert!(mark.bottom() < window.viewport_size().height / 2.);
    })
    .unwrap();

    // The second row by the arrow keys: the city itself comes first, then its depot.
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-f", cx);
        window.press("ctrl-a", cx);
        window.input("koln", cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle, |_, window, cx| {
        window.press("down", cx);
        window.press("down", cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(cx, handle);
    assert_eq!(marked(cx, &maps).as_deref(), Some("Stokes"));

    // The keyboard is the map's again.
    let zoom = zoom_of(cx, &maps);
    cx.update_window(handle, |_, window, cx| window.press("-", cx))
        .unwrap();
    assert!((zoom_of(cx, &maps) - (zoom - 0.5)).abs() < 1e-9);

    // Nothing by that name: said, and the mark stays where it was.
    find(cx, "nowhere", "enter");
    cx.update_window(handle, |_, window, _| {
        assert_eq!(
            window.find("preview-search-status").label(),
            Some("Nothing found")
        );
    })
    .unwrap();
    assert_eq!(marked(cx, &maps).as_deref(), Some("Stokes"));

    // An empty field takes the mark off.
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-f", cx);
        window.press("ctrl-a", cx);
        window.press("backspace", cx);
    })
    .unwrap();
    settle(cx, handle);
    assert_eq!(marked(cx, &maps), None);
}

#[gpui_kit::test]
async fn a_map_without_route_data_says_that_it_cannot_be_searched(cx: &mut TestAppContext) {
    let dir = Dir::new("no-routes");
    write_package(&dir.path("map.pmtiles"));
    let (page, maps, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    let handle = open_preview(cx, page);
    cx.update_window(handle, |_, window, cx| {
        window.press("ctrl-f", cx);
        window.input("koln", cx);
    })
    .unwrap();
    settle(cx, handle);
    cx.update_window(handle, |_, window, _| {
        assert_eq!(
            window.find("preview-search-status").label(),
            Some("This map can’t be searched. Build it again to search it.")
        );
    })
    .unwrap();
    assert_eq!(marked(cx, &maps), None);
}

fn map_type(cx: &mut TestAppContext, maps: &Entity<Maps>) -> MapType {
    let map = map_of(cx, maps);
    cx.update(|cx| map.read(cx).map_type())
}

#[gpui_kit::test]
async fn the_type_of_the_map_is_chosen_and_kept(cx: &mut TestAppContext) {
    let dir = Dir::new("type");
    // Nothing reads these heights here but the question whether there are any.
    write_package_with(&dir.path("map.pmtiles"), Some(vec![0; 256]));
    let (page, maps, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    let handle = open_preview(cx, page);
    assert_eq!(map_type(cx, &maps), MapType::Terrain);
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find("preview-map-type").label(), Some("Map type"));
        window.click("preview-type-plain", cx);
    })
    .unwrap();
    assert_eq!(map_type(cx, &maps), MapType::Plain);
    assert_eq!(
        cx.update(|cx| settings::current(cx).map_type),
        MapType::Plain
    );

    // The next preview starts with it, and can have another.
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let handle = open_preview(cx, page);
    assert_eq!(map_type(cx, &maps), MapType::Plain);
    for (button, chosen) in [
        ("preview-type-elevation", MapType::Elevation),
        ("preview-type-terrain", MapType::Terrain),
    ] {
        cx.update_window(handle, |_, window, cx| window.click(button, cx))
            .unwrap();
        assert_eq!(map_type(cx, &maps), chosen);
    }
}

/// Opens a map built without the parts in `left_out` while Terrain is chosen, as it is at first. The map shows
/// `shown`, the nearest type it has, and the buttons in `off` do nothing.
async fn check_types_of_map_without(
    cx: &mut TestAppContext,
    left_out: &[MapPart],
    shown: MapType,
    off: &[&'static str],
) {
    let dir = Dir::new(&format!("without-{}", left_out.len()));
    let path = dir.path("map.pmtiles");
    write_package(&path);
    let api = PreviewApi::new(Some(path));
    api.status.lock().unwrap().map_packages[0].left_out = left_out.to_vec();
    let (page, maps, _) = open_maps(cx, api).await;
    let handle = open_preview(cx, page);
    assert_eq!(map_type(cx, &maps), shown);
    for button in off {
        cx.update_window(handle, |_, window, cx| window.click(*button, cx))
            .unwrap();
    }
    assert_eq!(map_type(cx, &maps), shown);
    // The choice stays for the maps that have it.
    assert_eq!(
        cx.update(|cx| settings::current(cx).map_type),
        MapType::Terrain
    );
    cx.update_window(handle, |_, window, cx| {
        window.click("preview-type-plain", cx);
    })
    .unwrap();
    assert_eq!(map_type(cx, &maps), MapType::Plain);
}

#[gpui_kit::test]
async fn a_map_built_without_shaded_relief_has_no_terrain(cx: &mut TestAppContext) {
    let off = ["preview-type-terrain"];
    check_types_of_map_without(cx, &[MapPart::Shading], MapType::Elevation, &off).await;
}

#[gpui_kit::test]
async fn a_map_built_without_colors_for_height_is_plain(cx: &mut TestAppContext) {
    let off = ["preview-type-terrain", "preview-type-elevation"];
    check_types_of_map_without(
        cx,
        &[MapPart::Shading, MapPart::Elevation],
        MapType::Plain,
        &off,
    )
    .await;
}

#[gpui_kit::test]
async fn the_window_fills_the_screen_and_escape_steps_back(cx: &mut TestAppContext) {
    let dir = Dir::new("full-screen");
    write_package(&dir.path("map.pmtiles"));
    let (page, _, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    let handle = open_preview(cx, page);
    cx.update_window(handle, |_, window, cx| {
        window.press("f11", cx);
        assert!(window.is_fullscreen());
        assert_eq!(
            window.find("preview-full-screen").label(),
            Some("Leave full screen (F11)")
        );
        // From the search field Escape goes to the map first.
        window.press("ctrl-f", cx);
        window.press("escape", cx);
        assert!(window.is_fullscreen());
        window.press("escape", cx);
        assert!(!window.is_fullscreen());
        // And no farther: the window stays.
        window.press("escape", cx);
        window.click("preview-full-screen", cx);
        assert!(window.is_fullscreen());
    })
    .unwrap();
    assert_eq!(cx.windows().len(), 2);
}

#[gpui_kit::test]
async fn another_map_is_shown_in_the_same_window(cx: &mut TestAppContext) {
    let dir = Dir::new("other");
    write_package(&dir.path("map.pmtiles"));
    let api = PreviewApi::new(Some(dir.path("map.pmtiles")));
    {
        let mut status = api.status.lock().unwrap();
        let mut other = status.map_packages[0].clone();
        other.id = OTHER_ID.into();
        status.map_packages.push(other);
    }
    let (page, maps, model) = open_maps(cx, api.clone()).await;
    let handle = open_preview(cx, page);
    let first = map_of(cx, &maps);

    // The same map again: its window comes to the front, as it is.
    press_preview(cx, page, MAP_ID);
    assert_eq!(map_of(cx, &maps), first);

    press_preview(cx, page, OTHER_ID);
    settle(cx, handle);
    assert_eq!(cx.windows().len(), 2);
    assert_ne!(map_of(cx, &maps), first);

    // It is the other map's preview now: that the first one goes does not close it.
    api.status.lock().unwrap().map_packages.remove(0);
    cx.update(|cx| model.update(cx, ServiceModel::refresh));
    assert_eq!(cx.windows().len(), 2);
    api.status.lock().unwrap().map_packages.clear();
    cx.update(|cx| model.update(cx, ServiceModel::refresh));
    assert_eq!(cx.windows(), [page]);
}

#[gpui_kit::test]
async fn in_game_mode_the_preview_takes_the_place_of_the_page(cx: &mut TestAppContext) {
    let dir = Dir::new("game-mode");
    write_package(&dir.path("map.pmtiles"));
    cx.update(|cx| cx.set_global(InGameMode(true)));
    let (page, maps, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    let row = SharedString::from(format!("map-row-{MAP_ID}"));
    for leave_by_key in [false, true] {
        press_preview(cx, page, MAP_ID);
        settle(cx, page);
        assert_eq!(cx.windows(), [page]);
        cx.update_window(page, |_, window, cx| {
            assert!(window.find("map-preview-surface").visible());
            assert!(window.try_find(row.clone()).is_none());
            // gamescope decides how large the window is.
            assert!(window.try_find("preview-full-screen").is_none());
            if leave_by_key {
                window.press("escape", cx);
            } else {
                window.click("close-preview", cx);
            }
        })
        .unwrap();
        cx.update_window(page, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find(row.clone()).visible());
        })
        .unwrap();
        assert!(cx.update(|cx| maps.read(cx).preview().is_none()));
    }
}

#[gpui_kit::test]
async fn the_preview_does_not_outlive_the_main_window(cx: &mut TestAppContext) {
    let dir = Dir::new("main-closed");
    write_package(&dir.path("map.pmtiles"));
    let (page, maps, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    open_preview(cx, page);
    drop(maps);
    cx.update_window(page, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
}

#[gpui_kit::test]
async fn the_wheel_and_the_keys_zoom_the_map(cx: &mut TestAppContext) {
    let dir = Dir::new("keys");
    write_package(&dir.path("map.pmtiles"));
    let (page, maps, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    let handle = open_preview(cx, page);
    let whole = zoom_of(cx, &maps);

    // The preview has the keyboard after it is opened: + zooms in by half a level, - back out.
    cx.update_window(handle, |_, window, cx| window.press("+", cx))
        .unwrap();
    assert!((zoom_of(cx, &maps) - (whole + 0.5)).abs() < 1e-9);
    cx.update_window(handle, |_, window, cx| window.press("-", cx))
        .unwrap();
    assert!((zoom_of(cx, &maps) - whole).abs() < 1e-9);

    // A wheel over the map zooms in when it turns away from the user.
    cx.update_window(handle, |_, window, cx| {
        window.scroll(
            "map-preview-surface",
            ScrollDelta::Pixels(point(px(0.), px(240.))),
            cx,
        );
    })
    .unwrap();
    assert!((zoom_of(cx, &maps) - (whole + 1.0)).abs() < 1e-6);

    // Zooming in asks for the sharper tiles; the package has none past zoom 6 here, so
    // what is read is still drawn. Painting the frame must not fail.
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();

    cx.update_window(handle, |_, window, cx| window.press("0", cx))
        .unwrap();
    assert!((zoom_of(cx, &maps) - whole).abs() < 1e-9);
}

#[gpui_kit::test]
async fn a_map_that_cannot_be_opened_says_so(cx: &mut TestAppContext) {
    let dir = Dir::new("broken");
    std::fs::write(dir.path("map.pmtiles"), b"this is not a package").unwrap();
    let (page, _, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    let handle = open_preview(cx, page);
    cx.update_window(handle, |_, window, _| {
        let message = window.find("map-preview-message");
        assert!(
            message
                .label()
                .is_some_and(|text| text.starts_with("The map couldn’t be opened:")),
            "{:?}",
            message.label()
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_map_that_is_gone_is_not_previewed(cx: &mut TestAppContext) {
    let (handle, maps, _) = open_maps(cx, PreviewApi::new(None)).await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from(format!("preview-map-{MAP_ID}")), cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("map-build-error").label(),
            Some("That map is no longer on this PC.")
        );
    })
    .unwrap();
    assert!(cx.update(|cx| maps.read(cx).preview().is_none()));
}

#[gpui_kit::test]
async fn deleting_the_map_or_starting_a_build_closes_its_preview(cx: &mut TestAppContext) {
    let dir = Dir::new("close");
    write_package(&dir.path("map.pmtiles"));
    let api = PreviewApi::new(Some(dir.path("map.pmtiles")));
    let (handle, maps, model) = open_maps(cx, api.clone()).await;

    // Deleting closes its window.
    open_preview(cx, handle);
    assert!(cx.update(|cx| maps.read(cx).preview().is_some()));
    cx.update_window(handle, |_, window, cx| {
        window.click(SharedString::from(format!("delete-map-{MAP_ID}")), cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("ok", cx);
    })
    .unwrap();
    assert_eq!(*api.deleted.lock().unwrap(), [MAP_ID]);
    assert!(cx.update(|cx| maps.read(cx).preview().is_none()));
    assert_eq!(cx.windows(), [handle]);

    // A build that starts closes it too: the build replaces the old maps.
    open_preview(cx, handle);
    assert!(cx.update(|cx| maps.read(cx).preview().is_some()));
    *api.status.lock().unwrap() = AdminStatus {
        map_build: MapBuildState::Running(MapBuildPhase::Tiling),
        ..status()
    };
    cx.update(|cx| model.update(cx, ServiceModel::refresh));
    assert!(cx.update(|cx| maps.read(cx).preview().is_none()));
}
