//! A preview of a map package on this PC, drawn with GPUI itself: the package's
//! vector tiles are read here and painted as paths, in the tablet's style, so the
//! administrator can see what the tablet will show before it downloads.
//!
//! Ownership: [`MapPreview`] owns the opened package, the viewport, the tiles read
//! so far and the tasks reading more. It draws only what is loaded, asks for the
//! tiles the view needs after every change of view, and keeps a few more than it
//! needs so that moving back is instant. Reading and decoding a tile happens off
//! the UI thread; painting only reads finished tiles.
//!
//! Pieces: `viewport` is the arithmetic of the view, `scene` makes a decoded tile
//! ready to draw, `style` holds the tablet's colors and sizes, `frame` turns a
//! viewport and its tiles into what to paint. All four are tested without a window.

mod frame;
mod scene;
mod style;
mod viewport;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, button::Button, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, ContentMask, Context, FocusHandle, FontWeight, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollEvent, SharedString,
    Task, TestSupportExt as _, TextAlign, TextRun, Window, canvas, div, point, px, size,
};
use map_tiles::{PackageError, PackageView, PmtilesPackage, TileId, decode_tile};

use crate::i18n::{self, tr};
use crate::ui::theme::{CARD_RADIUS, is_dark};
use frame::{Frame, LabelSpec};
use scene::PreparedTile;
use style::MapStyle;
use viewport::Viewport;

/// The size the view is drawn at until the first paint says what it really is.
const FIRST_SIZE: [f64; 2] = [960.0, 600.0];
/// How many tiles are kept; the ones longest unused go first.
const MAX_TILES: usize = 160;
/// A step of the arrow keys, in logical pixels.
const KEY_PAN_PX: f64 = 96.0;
/// How far one press of + or - zooms.
const KEY_ZOOM_STEP: f64 = 0.5;
/// One notch of a wheel is this many pixels of scrolling, and this many of them zoom a level.
const WHEEL_NOTCH_PX: f32 = 40.0;
const WHEEL_PX_PER_LEVEL: f64 = 240.0;

/// A map being previewed.
pub struct MapPreview {
    load: Load,
    focus: FocusHandle,
    /// Where the map is in the window, written while painting and read to turn pointer positions into view positions.
    surface: Rc<Cell<Bounds<Pixels>>>,
    /// The last picture built, with what it was built for.
    painted: Rc<RefCell<Painted>>,
    /// Where the pointer was at the last drag event, while the button is down.
    drag: Option<Point<Pixels>>,
}

impl std::fmt::Debug for MapPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapPreview").finish_non_exhaustive()
    }
}

enum Load {
    /// The package is being opened; the task is dropped (and so canceled) with the view.
    Opening(#[allow(dead_code)] Task<()>),
    Ready(Box<Ready>),
    Failed(String),
}

struct Ready {
    package: Arc<PmtilesPackage>,
    viewport: Viewport,
    /// The first paint has said how big the view is.
    measured: bool,
    tiles: HashMap<TileId, Slot>,
    /// Tiles being read; dropping a task cancels the wait for it.
    loading: HashMap<TileId, Task<()>>,
    /// Counts reads that finished, so a cached picture knows it is out of date.
    revision: u64,
    /// Counts requests, to tell which tile was used last.
    clock: u64,
}

enum Slot {
    Loaded(Arc<PreparedTile>, u64),
    /// The package has no such tile, or it could not be read: not asked for again.
    Absent,
}

#[derive(Default)]
struct Painted {
    key: Option<PaintKey>,
    frame: Rc<Frame>,
}

/// What a picture was built for; a new one is built only when this changes.
#[derive(PartialEq)]
struct PaintKey {
    viewport: Viewport,
    revision: u64,
    dark: bool,
    origin: [u32; 2],
}

impl MapPreview {
    /// Starts opening the package at `path`. The view shows that it is opening, then the map.
    pub fn open(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let task = cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move {
                    let package = PmtilesPackage::open(&path)?;
                    let view = package.view()?;
                    Ok::<_, PackageError>((Arc::new(package), view))
                })
                .await;
            this.update(cx, |this, cx| this.opened(opened, cx)).ok();
        });
        Self {
            load: Load::Opening(task),
            focus: cx.focus_handle().tab_stop(true),
            surface: Rc::default(),
            painted: Rc::default(),
            drag: None,
        }
    }

    /// The handle that takes keyboard focus, for arrow keys and + and -.
    #[must_use]
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// True once the package is open and the map can be looked at.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        matches!(self.load, Load::Ready(_))
    }

    /// The zoom of the view, once the package is open.
    #[must_use]
    pub fn zoom(&self) -> Option<f64> {
        match &self.load {
            Load::Ready(ready) => Some(ready.viewport.zoom()),
            _ => None,
        }
    }

    /// How many tiles are read and kept (for tests).
    #[must_use]
    pub fn loaded_tiles(&self) -> usize {
        match &self.load {
            Load::Ready(ready) => ready
                .tiles
                .values()
                .filter(|slot| matches!(slot, Slot::Loaded(..)))
                .count(),
            _ => 0,
        }
    }

    fn opened(
        &mut self,
        opened: Result<(Arc<PmtilesPackage>, PackageView), PackageError>,
        cx: &mut Context<Self>,
    ) {
        match opened {
            Ok((package, view)) => {
                self.load = Load::Ready(Box::new(Ready {
                    package,
                    viewport: Viewport::new(FIRST_SIZE, &view),
                    measured: false,
                    tiles: HashMap::new(),
                    loading: HashMap::new(),
                    revision: 0,
                    clock: 0,
                }));
                self.request_tiles(cx);
            }
            Err(error) => self.load = Load::Failed(error.to_string()),
        }
        cx.notify();
    }

    /// The first paint, or a resize, says how big the view is.
    fn resized(&mut self, size: [f64; 2], cx: &mut Context<Self>) {
        let Load::Ready(ready) = &mut self.load else {
            return;
        };
        ready.viewport.set_size(size);
        if !ready.measured {
            // The first size is the real one: show the whole map in it.
            ready.measured = true;
            ready.viewport.fit();
        }
        self.request_tiles(cx);
        cx.notify();
    }

    /// Changes the view and reads what the new view needs.
    fn change_view(&mut self, change: impl FnOnce(&mut Viewport), cx: &mut Context<Self>) {
        let Load::Ready(ready) = &mut self.load else {
            return;
        };
        let before = ready.viewport;
        change(&mut ready.viewport);
        if ready.viewport != before {
            self.request_tiles(cx);
            cx.notify();
        }
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.change_view(|view| view.zoom_by_around_center(1.0), cx);
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.change_view(|view| view.zoom_by_around_center(-1.0), cx);
    }

    pub fn show_whole_map(&mut self, cx: &mut Context<Self>) {
        self.change_view(Viewport::fit, cx);
    }

    /// Starts reading the tiles the view needs that are not read or being read,
    /// and lets go of the ones longest unused when there are too many.
    fn request_tiles(&mut self, cx: &mut Context<Self>) {
        let Load::Ready(ready) = &mut self.load else {
            return;
        };
        let wanted = ready.viewport.visible_tiles();
        ready.clock += 1;
        let clock = ready.clock;
        for id in &wanted {
            match ready.tiles.get_mut(id) {
                Some(Slot::Loaded(_, used)) => {
                    *used = clock;
                    continue;
                }
                Some(Slot::Absent) => continue,
                None => {}
            }
            if ready.loading.contains_key(id) {
                continue;
            }
            let (id, package) = (*id, ready.package.clone());
            let task = cx.spawn(async move |this, cx| {
                let read = cx
                    .background_spawn(async move { read_tile(&package, id) })
                    .await;
                this.update(cx, |this, cx| this.tile_read(id, read, cx))
                    .ok();
            });
            ready.loading.insert(id, task);
        }
        evict(&mut ready.tiles, &wanted);
    }

    fn tile_read(
        &mut self,
        id: TileId,
        read: Result<Option<PreparedTile>, PackageError>,
        cx: &mut Context<Self>,
    ) {
        let Load::Ready(ready) = &mut self.load else {
            return;
        };
        ready.loading.remove(&id);
        let slot = match read {
            Ok(Some(tile)) => Slot::Loaded(Arc::new(tile), ready.clock),
            // A tile that cannot be read leaves a hole in the map; the rest still draws.
            Ok(None) | Err(_) => Slot::Absent,
        };
        ready.tiles.insert(id, slot);
        ready.revision += 1;
        cx.notify();
    }

    fn begin_drag(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if event.click_count >= 2 {
            let anchor = self.to_view(event.position);
            self.change_view(|view| view.zoom_by(1.0, anchor), cx);
        } else {
            self.drag = Some(event.position);
        }
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        self.drag = Some(event.position);
        let moved = [
            f64::from(event.position.x - last.x),
            f64::from(event.position.y - last.y),
        ];
        self.change_view(|view| view.pan_by(moved), cx);
    }

    fn end_drag(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.drag = None;
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        // A wheel or trackpad over the map zooms it; the page behind does not scroll.
        cx.stop_propagation();
        let up = f64::from(event.delta.pixel_delta(px(WHEEL_NOTCH_PX)).y);
        let anchor = self.to_view(event.position);
        self.change_view(|view| view.zoom_by(up / WHEEL_PX_PER_LEVEL, anchor), cx);
    }

    fn press(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let change: Box<dyn FnOnce(&mut Viewport)> = match event.keystroke.key.as_str() {
            "left" => Box::new(|v| v.pan_by([KEY_PAN_PX, 0.0])),
            "right" => Box::new(|v| v.pan_by([-KEY_PAN_PX, 0.0])),
            "up" => Box::new(|v| v.pan_by([0.0, KEY_PAN_PX])),
            "down" => Box::new(|v| v.pan_by([0.0, -KEY_PAN_PX])),
            "+" | "=" => Box::new(|v| v.zoom_by_around_center(KEY_ZOOM_STEP)),
            "-" => Box::new(|v| v.zoom_by_around_center(-KEY_ZOOM_STEP)),
            "0" | "home" => Box::new(Viewport::fit),
            _ => return,
        };
        cx.stop_propagation();
        self.change_view(change, cx);
    }

    /// A window position as a position in the view.
    fn to_view(&self, position: Point<Pixels>) -> [f64; 2] {
        let origin = self.surface.get().origin;
        [
            f64::from(position.x - origin.x),
            f64::from(position.y - origin.y),
        ]
    }
}

/// Reads a tile and makes it ready to draw. `None` when the package has no such tile.
fn read_tile(package: &PmtilesPackage, id: TileId) -> Result<Option<PreparedTile>, PackageError> {
    package
        .tile(id)?
        .map(|bytes| Ok(PreparedTile::from_decoded(&decode_tile(&bytes)?)))
        .transpose()
}

/// Lets go of the tiles longest unused while more than [`MAX_TILES`] are kept,
/// never one of those wanted now.
fn evict(tiles: &mut HashMap<TileId, Slot>, wanted: &[TileId]) {
    while tiles.len() > MAX_TILES {
        let oldest = tiles
            .iter()
            .filter(|(id, _)| !wanted.contains(id))
            .map(|(id, slot)| match slot {
                Slot::Loaded(_, used) => (*used, *id),
                Slot::Absent => (0, *id),
            })
            .min();
        let Some((_, id)) = oldest else {
            return;
        };
        tiles.remove(&id);
    }
}

impl Ready {
    /// The tiles to paint: for each the view needs, the tile if it is read, else the
    /// nearest read tile above it (coarser, but there), those first so the sharper ones cover them.
    fn drawable(&self) -> Vec<(TileId, Arc<PreparedTile>)> {
        let wanted = self.viewport.visible_tiles();
        let mut coarse: Vec<(TileId, Arc<PreparedTile>)> = Vec::new();
        let mut sharp = Vec::new();
        for id in wanted {
            if let Some(Slot::Loaded(tile, _)) = self.tiles.get(&id) {
                sharp.push((id, tile.clone()));
                continue;
            }
            let mut parent = id;
            for _ in 0..3 {
                if parent.zoom == 0 {
                    break;
                }
                parent = TileId {
                    zoom: parent.zoom - 1,
                    x: parent.x / 2,
                    y: parent.y / 2,
                };
                if let Some(Slot::Loaded(tile, _)) = self.tiles.get(&parent) {
                    if !coarse.iter().any(|(seen, _)| *seen == parent) {
                        coarse.push((parent, tile.clone()));
                    }
                    break;
                }
            }
        }
        coarse.extend(sharp);
        coarse
    }
}

impl Render for MapPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        let body = match &self.load {
            Load::Opening(_) => self.message(tr!(t, "preview_loading"), false, cx),
            Load::Failed(why) => self.message(tr!(t, "preview_failed", why = why), true, cx),
            Load::Ready(ready) => self.surface_of(ready, cx),
        };
        v_flex()
            .id("map-preview")
            .size_full()
            .gap_2()
            .child(div().flex_1().min_h_0().child(body))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr!(t, "preview_hint")),
            )
    }
}

impl MapPreview {
    /// A line of words where the map would be.
    fn message(
        &self,
        text: impl Into<SharedString>,
        is_problem: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let text = text.into();
        div()
            .id("map-preview-message")
            .role(if is_problem {
                Role::Alert
            } else {
                Role::Status
            })
            .test_support()
            .aria_label(text.clone())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .rounded(gpui_kit::px(CARD_RADIUS))
            .border_1()
            .border_color(cx.theme().border)
            .text_color(if is_problem {
                cx.theme().danger
            } else {
                cx.theme().muted_foreground
            })
            .child(text)
            .into_any_element()
    }

    /// The map itself: a canvas that paints the picture, with the zoom buttons over it.
    fn surface_of(&self, ready: &Ready, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let dark = is_dark(cx);
        let style = MapStyle::for_mode(dark);
        let viewport = ready.viewport;
        let revision = ready.revision;
        let tiles = ready.drawable();
        let blank = ready.loading.is_empty() && tiles.iter().all(|(_, tile)| tile.is_empty());
        let (surface, painted) = (self.surface.clone(), self.painted.clone());
        let weak = cx.entity().downgrade();
        let paint_tiles = tiles;
        let map = canvas(
            move |bounds, window, cx| {
                surface.set(bounds);
                let measured = [f64::from(bounds.size.width), f64::from(bounds.size.height)];
                let known = viewport.size();
                if (measured[0] - known[0]).abs() > 0.5 || (measured[1] - known[1]).abs() > 0.5 {
                    // Report it after this frame: the view cannot be changed while it paints.
                    let weak = weak.clone();
                    window.defer(cx, move |_, cx| {
                        weak.update(cx, |this, cx| this.resized(measured, cx)).ok();
                    });
                }
                bounds
            },
            move |_, bounds, window, cx| {
                let origin = [f32::from(bounds.origin.x), f32::from(bounds.origin.y)];
                let key = PaintKey {
                    viewport,
                    revision,
                    dark,
                    origin: origin.map(f32::to_bits),
                };
                let picture = {
                    let mut painted = painted.borrow_mut();
                    if painted.key.as_ref() != Some(&key) {
                        painted.frame =
                            Rc::new(frame::build(&viewport, &paint_tiles, style, origin));
                        painted.key = Some(key);
                    }
                    painted.frame.clone()
                };
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for item in &picture.items {
                        window.paint_path(item.path.clone(), item.color);
                    }
                    paint_labels(&picture.labels, window, cx);
                });
            },
        )
        .size_full();

        let controls = v_flex()
            .absolute()
            .right_3()
            .bottom_3()
            .gap_1()
            .child(
                Button::new("preview-zoom-in")
                    .outline()
                    .small()
                    .icon(IconName::Plus)
                    .tooltip(tr!(t, "preview_zoom_in"))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_in(cx))),
            )
            .child(
                Button::new("preview-zoom-out")
                    .outline()
                    .small()
                    .icon(IconName::Minus)
                    .tooltip(tr!(t, "preview_zoom_out"))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_out(cx))),
            )
            .child(
                Button::new("preview-fit")
                    .outline()
                    .small()
                    .label(tr!(t, "preview_fit"))
                    .on_click(cx.listener(|this, _, _, cx| this.show_whole_map(cx))),
            );

        div()
            .id("map-preview-surface")
            .role(Role::Image)
            .test_support()
            .aria_label(tr!(t, "preview_label"))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(gpui_kit::px(CARD_RADIUS))
            .border_1()
            .border_color(cx.theme().border)
            .focus_visible(|style| style.border_color(cx.theme().ring))
            .bg(frame::color(style.background, 1.0))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::begin_drag))
            .on_mouse_move(cx.listener(Self::drag_to))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_drag))
            .on_scroll(cx.listener(Self::scroll))
            .on_key_down(cx.listener(Self::press))
            .child(map)
            .when(blank, |surface| {
                surface.child(
                    div()
                        .absolute()
                        .top_3()
                        .left_3()
                        .text_color(frame::color(style.place_text, 1.0))
                        .child(tr!(t, "preview_empty")),
                )
            })
            .child(controls)
            .into_any_element()
    }
}

/// Paints the names, most important first, skipping any that would cover one already painted.
fn paint_labels(labels: &[LabelSpec], window: &mut Window, cx: &mut App) {
    let text_style = window.text_style();
    let mut font = text_style.font();
    font.weight = FontWeight::BOLD;
    let mut taken: Vec<Bounds<Pixels>> = Vec::new();
    for label in labels {
        let run = |color| TextRun {
            len: label.text.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let font_size = px(label.size);
        let text: SharedString = label.text.clone().into();
        let shaped =
            window
                .text_system()
                .shape_line(text.clone(), font_size, &[run(label.color)], None);
        let line_height = font_size * 1.25;
        let origin = point(
            px(label.at[0]) - shaped.width / 2.0,
            px(label.at[1]) - line_height / 2.0,
        );
        let area = Bounds::new(origin, size(shaped.width, line_height));
        let padded = Bounds::new(
            point(origin.x - px(4.0), origin.y - px(2.0)),
            size(shaped.width + px(8.0), line_height + px(4.0)),
        );
        if taken.iter().any(|other| other.intersects(&padded)) {
            continue;
        }
        taken.push(padded);
        let halo = window
            .text_system()
            .shape_line(text, font_size, &[run(label.halo)], None);
        // A ring of the background color round the letters keeps them readable over roads.
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            let _ = halo.paint(
                point(area.origin.x + px(dx), area.origin.y + px(dy)),
                line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        let _ = shaped.paint(area.origin, line_height, TextAlign::Left, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(zoom: u8, x: u32, y: u32) -> TileId {
        TileId { zoom, x, y }
    }

    #[test]
    fn the_tiles_used_longest_ago_go_first_and_wanted_ones_stay() {
        let mut tiles = HashMap::new();
        for x in 0..(MAX_TILES as u32 + 5) {
            tiles.insert(
                id(10, x, 0),
                Slot::Loaded(Arc::new(PreparedTile::default()), u64::from(x) + 1),
            );
        }
        // The very oldest is wanted, so it stays while the next oldest go.
        let wanted = [id(10, 0, 0)];
        evict(&mut tiles, &wanted);
        assert_eq!(tiles.len(), MAX_TILES);
        assert!(tiles.contains_key(&id(10, 0, 0)));
        assert!(!tiles.contains_key(&id(10, 1, 0)));
        assert!(tiles.contains_key(&id(10, MAX_TILES as u32 + 4, 0)));
    }

    #[test]
    fn nothing_is_evicted_when_everything_kept_is_wanted() {
        let mut tiles = HashMap::new();
        let wanted: Vec<TileId> = (0..(MAX_TILES as u32 + 3)).map(|x| id(8, x, 0)).collect();
        for tile in &wanted {
            tiles.insert(*tile, Slot::Absent);
        }
        evict(&mut tiles, &wanted);
        assert_eq!(tiles.len(), wanted.len());
    }
}
