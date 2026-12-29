//! The thread that draws the map. MapLibre's map belongs to one thread and
//! drawing waits for the graphics card, so neither is done on the UI thread: the
//! view says what it wants to see, and gets finished pictures back.
//!
//! Only the latest matters, both ways. Orders that arrive while a picture is
//! drawn are taken together, and a picture the window has not fetched yet is
//! replaced by the next one.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use map_tiles::PmtilesPackage;
use mln_rs::mln_engine::camera::CameraOptions;
use mln_rs::mln_style::bitmap::PremultipliedImage;
use mln_rs::mln_style::geo::LatLng;
use mln_rs::mln_style::image::StyleImage;
use mln_rs::mln_style::size::Size;
use mln_rs::{
    BackendType, Context, ContextOptions, DemandMode, Device, DeviceOptions, FrameDisposition,
    LogicalExtent, Map, MapOptions, MapTarget,
};

use super::resources::{self, PackageResources};
use super::viewport::Viewport;
use crate::settings::MapType;

/// The time between two pictures while something on the map still moves, such as names that fade in.
const FRAME_TIME: Duration = Duration::from_millis(16);

/// What to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub viewport: Viewport,
    /// Pixels of the screen for each logical pixel.
    pub scale: f32,
    pub dark: bool,
    /// How the ground is drawn. The slopes are shaded only if the package has the heights for it.
    pub map_type: MapType,
}

impl Order {
    /// The size drawn, in whole logical pixels: at least all of the view.
    fn size(&self) -> Size {
        let [width, height] = self.viewport.size().map(|side| side.ceil().max(1.0) as u32);
        Size::new(width, height)
    }
}

/// A picture of the map.
#[derive(Clone, Debug)]
pub struct Drawing {
    pub image: Arc<RenderImage>,
    /// What it shows.
    pub order: Order,
    /// Its size in logical pixels.
    pub size: [f64; 2],
}

/// What the thread sends back. After a problem nothing more comes.
pub type Drawn = Result<Drawing, String>;

enum Message {
    Draw(Order),
    /// Something the map waited for is there, such as a tile.
    Wake,
    Stop,
}

/// The thread, as the view holds it. It stops, and lets go of the package, when this is dropped.
#[derive(Debug)]
pub struct Renderer {
    messages: Sender<Message>,
    last: Option<Order>,
}

impl Renderer {
    /// Starts the thread. It opens the graphics card when the first order comes.
    pub fn start(package: Arc<PmtilesPackage>) -> (Self, async_channel::Receiver<Drawn>) {
        let (messages, inbox) = channel();
        // One picture waits at most: `force_send` replaces it.
        let (drawings, drawn) = async_channel::bounded(1);
        let wake = messages.clone();
        let failed = drawings.clone();
        let started = std::thread::Builder::new()
            .name("map-preview".into())
            .spawn(move || {
                if let Err(problem) = run(package, &inbox, wake, &drawings) {
                    let _ = drawings.force_send(Err(problem));
                }
            });
        if let Err(error) = started {
            let _ = failed.force_send(Err(error.to_string()));
        }
        (
            Self {
                messages,
                last: None,
            },
            drawn,
        )
    }

    /// Asks for a picture, unless it is the one asked for last.
    pub fn draw(&mut self, order: Order) {
        if self.last != Some(order) {
            self.last = Some(order);
            // An error says that the thread has ended, which it has reported itself.
            let _ = self.messages.send(Message::Draw(order));
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Stop);
    }
}

/// Draws until told to stop.
fn run(
    package: Arc<PmtilesPackage>,
    inbox: &Receiver<Message>,
    wake: Sender<Message>,
    drawings: &async_channel::Sender<Drawn>,
) -> Result<(), String> {
    let mut wanted = loop {
        match inbox.recv() {
            Ok(Message::Draw(order)) => break order,
            Ok(Message::Wake) => {}
            Ok(Message::Stop) | Err(_) => return Ok(()),
        }
    };
    let mut canvas = Canvas::open(package, wanted, wake).map_err(|error| error.to_string())?;
    loop {
        let (drawing, next) = canvas.draw(wanted).map_err(|error| error.to_string())?;
        if let Some(drawing) = drawing
            && drawings.force_send(Ok(drawing)).is_err()
        {
            return Ok(());
        }
        // Wait for a reason to draw again, then take all that has come.
        let first = match next {
            Some(at) => match inbox.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            },
            None => match inbox.recv() {
                Ok(message) => Some(message),
                Err(_) => return Ok(()),
            },
        };
        for message in first.into_iter().chain(inbox.try_iter()) {
            match message {
                Message::Draw(order) => wanted = order,
                Message::Wake => {}
                Message::Stop => return Ok(()),
            }
        }
    }
}

/// The graphics card through Vulkan, or through OpenGL where that fails for any reason:
/// left to itself the library gives up on a Vulkan driver that is there and broken.
fn open_device() -> Result<Device, String> {
    let mut problems = Vec::new();
    for backend in [BackendType::Vulkan, BackendType::OpenGL] {
        match Device::with_backend(backend, DeviceOptions::default()) {
            Ok(device) => return Ok(device),
            Err(error) => problems.push(error.to_string()),
        }
    }
    Err(problems.join("; "))
}

/// The map and what it was last told.
struct Canvas {
    map: Map,
    shown: Order,
    has_heights: bool,
    pictures: Vec<StyleImage>,
}

impl Canvas {
    fn open(
        package: Arc<PmtilesPackage>,
        order: Order,
        wake: Sender<Message>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        // Compiled shaders are kept nowhere: the preview writes no files.
        mln_rs::mln_gfx::disk_cache::set_directory(None);
        let context: Context = mln_rs::context(&ContextOptions::default())?;
        context.set_resource_provider(PackageResources(package.clone()));
        let mut map = context.create_map(MapOptions {
            size: order.size(),
            scale_factor: f64::from(order.scale),
            ..MapOptions::default()
        })?;
        map.set_waker(Some(Arc::new(move || {
            let _ = wake.send(Message::Wake);
        })));
        map.set_target(MapTarget::Offscreen {
            size: order.size(),
            device: Some(open_device()?),
        })?;
        let mut canvas = Self {
            map,
            shown: order,
            has_heights: package
                .archive_range(map_tiles::Archive::Heights, 0, 0)?
                .is_some(),
            pictures: resources::pictures(&package),
        };
        canvas.set_style(&order)?;
        canvas.look(&order.viewport)?;
        Ok(canvas)
    }

    fn set_style(&mut self, order: &Order) -> Result<(), Box<dyn std::error::Error>> {
        self.map
            .set_style_json(&resources::style(order.dark, self.has_heights)?)?;
        for picture in &self.pictures {
            self.map.set_style_image(picture.clone())?;
        }
        self.show_ground(order.map_type)
    }

    /// Shows the layers of the ground that belong to `map_type`. The rest of the map stays as it is loaded.
    fn show_ground(&mut self, map_type: MapType) -> Result<(), Box<dyn std::error::Error>> {
        for (layer, shown) in resources::ground_layers(map_type) {
            if layer == resources::HILLSHADE_LAYER && !self.has_heights {
                continue;
            }
            let visibility = if shown { r#""visible""# } else { r#""none""# };
            self.map
                .set_style_layer_property(layer, "visibility", visibility)?;
        }
        Ok(())
    }

    fn look(&mut self, viewport: &Viewport) -> Result<(), Box<dyn std::error::Error>> {
        let [longitude, latitude] = viewport.lon_lat();
        self.map.jump_to(&CameraOptions {
            center: Some(LatLng::new(latitude, longitude)?),
            zoom: Some(viewport.zoom()),
            ..CameraOptions::default()
        });
        Ok(())
    }

    /// Draws `order` if that changes anything, and says when to draw again without being asked.
    fn draw(
        &mut self,
        order: Order,
    ) -> Result<(Option<Drawing>, Option<Instant>), Box<dyn std::error::Error>> {
        let started = Instant::now();
        if (order.size(), order.scale) != (self.shown.size(), self.shown.scale) {
            self.map
                .resize(LogicalExtent::new(order.size(), f64::from(order.scale)))?;
        }
        if order.dark != self.shown.dark {
            self.set_style(&order)?;
        } else if order.map_type != self.shown.map_type {
            self.show_ground(order.map_type)?;
        }
        if order.viewport != self.shown.viewport {
            self.look(&order.viewport)?;
        }
        self.shown = order;
        let frame = self.map.render(DemandMode::IfChanged)?;
        // Nobody reads the map's events here; they must not pile up.
        drop(self.map.drain_events());
        let drawing = if frame.disposition == FrameDisposition::Rendered {
            let pixels = self.map.read_pixels()?;
            let size = pixels.size;
            Some(Drawing {
                image: to_image(pixels).ok_or("a picture of the wrong size")?,
                order,
                size: [size.width, size.height]
                    .map(|side| f64::from(side) / f64::from(order.scale)),
            })
        } else {
            None
        };
        let next = if frame.needs_repaint {
            Some(started + FRAME_TIME)
        } else {
            self.map.repaint_at()
        };
        Ok((drawing, next))
    }
}

/// The pixels as GPUI takes them: blue first. The map has no see-through part, so that they are premultiplied changes nothing.
fn to_image(pixels: PremultipliedImage) -> Option<Arc<RenderImage>> {
    let Size { width, height } = pixels.size;
    let mut data = pixels.data;
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = RgbaImage::from_raw(width, height, data)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::path::Path;

    use flate2::{Compression, write::GzEncoder};
    use map_tiles::{
        LayerBuilder, LayerInfo, MercatorProjection, PmtilesWriter, ProfileInfo, TileBuilder,
        TileId, VectorInfo, VectorTile,
    };

    use super::*;

    /// A package of the four tiles round the middle of the plane, each all green prefab area.
    fn write_package(path: &Path) {
        let mut prefabs = LayerBuilder::new("prefabs", 4096);
        prefabs.add_polygon(
            &[vec![[0, 0], [4096, 0], [4096, 4096], [0, 4096]]],
            &[("color", "green")],
        );
        let mut tile = TileBuilder::new();
        tile.add_layer(prefabs);
        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
        gzip.write_all(&tile.encode()).unwrap();
        let data = gzip.finish().unwrap();
        let mut writer = PmtilesWriter::create(path).unwrap();
        // Heights that cannot be read: enough for the style to have the layer that shades them.
        writer.set_heights(vec![0; 256]);
        for (x, y) in [(31, 31), (32, 31), (31, 32), (32, 32)] {
            let id = TileId { zoom: 6, x, y };
            let data = data.clone();
            writer.add_tile(&VectorTile { id, data }).unwrap();
        }
        writer
            .finish(&VectorInfo {
                map_id: "blake3:renderer".into(),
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
                projection: MercatorProjection::new(-600_000.0, -600_000.0, 1_200_000.0).unwrap(),
                home: None,
                extent: 4096,
                min_zoom: 6,
                max_zoom: 6,
                layers: vec![LayerInfo::prefabs()],
                capabilities: vec![],
                left_out: vec![],
                warnings: vec![],
            })
            .unwrap();
    }

    fn next(drawn: &async_channel::Receiver<Drawn>) -> Drawn {
        let started = Instant::now();
        loop {
            match drawn.try_recv() {
                Ok(drawn) => return drawn,
                Err(async_channel::TryRecvError::Empty) => {}
                Err(error) => panic!("{error}"),
            }
            assert!(started.elapsed().as_secs() < 30, "no picture came");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The red, green and blue in the middle of a picture.
    fn middle(drawing: &Drawing) -> [u8; 3] {
        let size = drawing.image.size(0);
        let (width, height) = (size.width.0 as usize, size.height.0 as usize);
        let at = (height / 2 * width + width / 2 + 5) * 4;
        let pixel = &drawing.image.as_bytes(0).unwrap()[at..at + 4];
        [pixel[2], pixel[1], pixel[0]]
    }

    #[test]
    fn a_package_is_drawn_in_the_colors_of_the_tablets_styles() {
        let path =
            std::env::temp_dir().join(format!("cabpilot-draw-{}.pmtiles", std::process::id()));
        write_package(&path);
        let package = Arc::new(PmtilesPackage::open(&path).unwrap());
        let mut viewport = Viewport::new([400.0, 300.0], &package.view().unwrap());
        viewport.zoom_by_around_center(6.5 - viewport.zoom());
        let (mut renderer, drawn) = Renderer::start(package);
        let (light_green, dark_green) = ([0xd2, 0xe6, 0xdd], [0x10, 0x30, 0x2c]);
        for (dark, map_type, green) in [
            (false, MapType::Terrain, light_green),
            (false, MapType::Plain, light_green),
            (true, MapType::Elevation, dark_green),
            (true, MapType::Terrain, dark_green),
        ] {
            let order = Order {
                viewport,
                scale: 1.5,
                dark,
                map_type,
            };
            renderer.draw(order);
            let started = Instant::now();
            loop {
                let drawing = match next(&drawn) {
                    Ok(drawing) => drawing,
                    Err(problem) => {
                        // A machine without a graphics driver, such as a build server.
                        println!("SKIPPED: this machine draws no maps: {problem}");
                        return;
                    }
                };
                assert_eq!(drawing.size, [400.0, 300.0]);
                assert_eq!(drawing.image.size(0).width.0, 600);
                // The first pictures may come before the tiles.
                let color = middle(&drawing);
                if drawing.order == order && color.iter().zip(green).all(|(a, b)| a.abs_diff(b) < 3)
                {
                    break;
                }
                assert!(
                    started.elapsed().as_secs() < 30,
                    "the last color was {color:?}"
                );
            }
        }
        // It lets go of the file when it is dropped, or this would never end.
        drop(renderer);
        while drawn.recv_blocking().is_ok() {}
        std::fs::remove_file(&path).unwrap();
    }

    /// Times the first picture, and those of a drag through the middle of the game's part:
    /// `CABPILOT_PREVIEW_PACKAGE=<file.pmtiles> cargo test -p cabpilot-desktop --release --lib -- --ignored --nocapture real_package_drag`
    #[test]
    #[ignore = "needs a real package: set CABPILOT_PREVIEW_PACKAGE"]
    fn real_package_drag() {
        let path = std::env::var("CABPILOT_PREVIEW_PACKAGE").expect("CABPILOT_PREVIEW_PACKAGE");
        let package = Arc::new(PmtilesPackage::open(Path::new(&path)).unwrap());
        let mut viewport = Viewport::new([1200.0, 700.0], &package.view().unwrap());
        let started = Instant::now();
        let (mut renderer, drawn) = Renderer::start(package);
        for zoom in [8.0, 10.0, 11.0, 12.0, 14.0] {
            viewport.zoom_by_around_center(zoom - viewport.zoom());
            let mut times = Vec::new();
            for step in 0..200 {
                viewport.pan_by([if step < 100 { 7.0 } else { -7.0 }, 0.0]);
                let order = Order {
                    viewport,
                    scale: 1.0,
                    dark: false,
                    map_type: MapType::Terrain,
                };
                let asked = Instant::now();
                renderer.draw(order);
                while next(&drawn).unwrap().order != order {}
                times.push(asked.elapsed());
                if zoom == 8.0 && step == 0 {
                    println!("first picture after {:?}", started.elapsed());
                }
            }
            times.sort();
            println!(
                "zoom {zoom}: median {:?}, 95% {:?}, worst {:?}",
                times[100], times[190], times[199]
            );
        }
    }
}
