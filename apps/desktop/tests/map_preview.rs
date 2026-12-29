//! UI integration tests for the map preview on the Maps page: a real package is
//! written, opened from the page, drawn, zoomed and closed, in a headless window.

use std::io::Write as _;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cabpilot_desktop::features::maps::Maps;
use cabpilot_desktop::model::ServiceModel;
use companion_service::{
    AdminApi, AdminStatus, CommandError, MapBuildPhase, MapBuildState, ProfileRef, PublishedMap,
};
use flate2::{Compression, write::GzEncoder};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, Bounds, Entity, ScrollDelta, SharedString, TestAppContext, WindowBounds,
    WindowOptions, point, px, size,
};
use map_tiles::{
    LayerBuilder, LayerInfo, MercatorProjection, PmtilesWriter, ProfileInfo, TileBuilder, TileId,
    VectorInfo, VectorTile, encode_png,
};

const MAP_ID: &str = "blake3:preview";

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
    let mut writer = PmtilesWriter::create(path).unwrap();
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
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<Maps>,
    Entity<ServiceModel>,
) {
    open_maps_in(cx, api, 1100.).await
}

async fn open_maps_in(
    cx: &mut TestAppContext,
    api: Arc<PreviewApi>,
    height: f32,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<Maps>,
    Entity<ServiceModel>,
) {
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

/// Clicks Preview and lets the package open and its tiles be read.
fn open_preview(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from(format!("preview-map-{MAP_ID}")), cx);
    })
    .unwrap();
    cx.run_until_parked();
    // The first paint says how big the view is, which asks for its tiles.
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn zoom_of(cx: &mut TestAppContext, maps: &Entity<Maps>) -> f64 {
    cx.update(|cx| {
        maps.read(cx)
            .preview()
            .expect("a preview is open")
            .read(cx)
            .zoom()
            .expect("the package is open")
    })
}

#[gpui_kit::test]
async fn a_map_is_previewed_zoomed_and_closed(cx: &mut TestAppContext) {
    let dir = Dir::new("open");
    write_package(&dir.path("map.pmtiles"));
    let api = PreviewApi::new(Some(dir.path("map.pmtiles")));
    let (handle, maps, _) = open_maps(cx, api).await;

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("map-preview-surface").is_none());
    })
    .unwrap();
    open_preview(cx, handle);

    cx.update_window(handle, |_, window, _| {
        assert_eq!(
            window.find("map-preview-surface").label(),
            Some("Map preview")
        );
        assert!(window.find("close-preview").visible());
    })
    .unwrap();
    // The thread that draws answers: with a picture, or with why this machine can draw none.
    let preview = cx.update(|cx| maps.read(cx).preview().unwrap().clone());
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

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("close-preview", cx);
    })
    .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("map-preview-surface").is_none());
    })
    .unwrap();
    assert!(cx.update(|cx| maps.read(cx).preview().is_none()));
}

#[gpui_kit::test]
async fn the_wheel_and_the_keys_zoom_the_map_and_not_the_page(cx: &mut TestAppContext) {
    let dir = Dir::new("keys");
    write_package(&dir.path("map.pmtiles"));
    let (handle, maps, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    open_preview(cx, handle);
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
    let (handle, _, _) = open_maps(cx, PreviewApi::new(Some(dir.path("map.pmtiles")))).await;
    open_preview(cx, handle);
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
async fn the_preview_opens_under_its_own_map_and_is_scrolled_into_sight(cx: &mut TestAppContext) {
    let dir = Dir::new("place");
    write_package(&dir.path("map.pmtiles"));
    let api = PreviewApi::new(Some(dir.path("map.pmtiles")));
    {
        // The previewed map is the first of many.
        let mut status = api.status.lock().unwrap();
        for n in 0..12 {
            let mut other = status.map_packages[0].clone();
            other.id = format!("blake3:other{n}");
            status.map_packages.push(other);
        }
    }
    let (handle, _, _) = open_maps_in(cx, api, 700.).await;
    open_preview(cx, handle);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let preview = window.find("map-preview-surface").bounds();
        assert!(preview.top() >= px(0.), "{preview:?}");
        assert!(preview.bottom() <= px(700.), "{preview:?}");
        let next = window.find("map-row-blake3:other0").bounds();
        assert!(next.top() >= preview.bottom(), "{next:?} {preview:?}");
    })
    .unwrap();
}

#[gpui_kit::test]
async fn a_long_profile_name_leaves_the_close_button_in_the_preview(cx: &mut TestAppContext) {
    let dir = Dir::new("long-name");
    write_package(&dir.path("map.pmtiles"));
    let api = PreviewApi::new(Some(dir.path("map.pmtiles")));
    api.status.lock().unwrap().map_packages[0].profile.name = "A long profile name ".repeat(10);
    let (handle, _, _) = open_maps(cx, api).await;
    open_preview(cx, handle);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let close = window.find("close-preview").bounds();
        let map = window.find("map-preview-surface").bounds();
        assert!(close.right() <= map.right(), "{close:?} {map:?}");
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

    // Deleting lets go of the file first (Windows cannot delete a file that is open).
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
