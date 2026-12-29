//! A preview of a map package on this PC, drawn by MapLibre (`mln-rs`) in the
//! tablet's own style, so the administrator can see what the tablet will show
//! before it downloads.
//!
//! Ownership: [`MapPreview`] owns the viewport, the last picture drawn and the
//! [`Renderer`], a thread that owns the map and the opened package. Painting puts
//! the last picture where the view is now and asks the thread for the one that is
//! wanted; it never waits for it.
//!
//! Pieces: `screen` is what is shown, the map with its search and buttons, in a
//! window of its own; `places` finds a place by name; `viewport` is the
//! arithmetic of the view, `renderer` the thread that draws, `resources` what it
//! draws from.

mod places;
mod renderer;
mod resources;
mod screen;
mod viewport;

pub use screen::{Place, PreviewEvent, PreviewScreen, PreviewedMap, open_window};

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use companion_service::MapPart;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, ContentMask, Context, Corners, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollEvent, SharedString,
    Task, TestSupportExt as _, Window, canvas, div, point, px, rems, rgb, size,
};
use map_tiles::{Archive, MercatorProjection, PackageError, PackageView, PmtilesPackage};

use crate::i18n::{self, tr};
use crate::settings::MapType;
use crate::ui::theme::is_dark;
use places::FoundPlace;
use renderer::{Drawing, Drawn, Order, Renderer};
use viewport::Viewport;

/// The size the view is drawn at until the first paint says what it really is.
const FIRST_SIZE: [f64; 2] = [960.0, 600.0];
/// A step of the arrow keys, in logical pixels.
const KEY_PAN_PX: f64 = 96.0;
/// How far one press of + or - zooms.
const KEY_ZOOM_STEP: f64 = 0.5;
/// One notch of a wheel is this many pixels of scrolling, and this many of them zoom a level.
const WHEEL_NOTCH_PX: f32 = 40.0;
const WHEEL_PX_PER_LEVEL: f64 = 240.0;

/// How close a found place is looked at, as on the tablet.
const PLACE_ZOOM: f64 = 12.5;
/// The widest the name over a marked place gets, in rems.
const MARK_WIDTH: f32 = 18.0;

/// A map being previewed.
pub struct MapPreview {
    load: Load,
    focus: FocusHandle,
    /// Where the map is in the window, written while painting and read to turn pointer positions into view positions.
    surface: Rc<Cell<Bounds<Pixels>>>,
    /// Where the pointer was at the last drag event, while the button is down.
    drag: Option<Point<Pixels>>,
    map_type: MapType,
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
    viewport: Viewport,
    projection: MercatorProjection,
    marked: Option<Marked>,
    ground: Ground,
    /// The first paint has said how big the view is.
    measured: bool,
    /// Shared with the paint, which alone knows the scale of the screen.
    renderer: Rc<RefCell<Renderer>>,
    drawing: Option<Drawing>,
    /// Why no picture can be drawn on this PC.
    problem: Option<String>,
    /// Takes the pictures as they come.
    _pictures: Task<()>,
}

/// What the package has to draw the ground with, beyond its shape.
#[derive(Clone, Copy)]
struct Ground {
    /// The colors for height.
    colors: bool,
    /// The heights that the slopes are shaded from.
    heights: bool,
}

impl Ground {
    fn has(self, map_type: MapType) -> bool {
        match map_type {
            MapType::Plain => true,
            MapType::Elevation => self.colors,
            MapType::Terrain => self.heights,
        }
    }
}

/// The place that was looked for.
struct Marked {
    place: FoundPlace,
    /// Where it is on the map plane.
    world: [f64; 2],
}

impl MapPreview {
    /// Starts opening the package at `path`, which was built without `left_out`. The view shows that it is opening,
    /// then the map.
    pub fn open(path: PathBuf, left_out: &[MapPart], cx: &mut Context<Self>) -> Self {
        let colors = !left_out.contains(&MapPart::Elevation);
        let task = cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move {
                    let package = PmtilesPackage::open(&path)?;
                    let view = package.view()?;
                    let ground = Ground {
                        colors,
                        heights: package.archive_range(Archive::Heights, 0, 0)?.is_some(),
                    };
                    Ok::<_, PackageError>((Arc::new(package), view, ground))
                })
                .await;
            this.update(cx, |this, cx| this.opened(opened, cx)).ok();
        });
        // The window keeps a copy of each picture it painted until told otherwise.
        cx.on_release(|this: &mut Self, cx| {
            if let Load::Ready(ready) = &mut this.load
                && let Some(drawing) = ready.drawing.take()
            {
                cx.drop_image(drawing.image, None);
            }
        })
        .detach();
        Self {
            load: Load::Opening(task),
            focus: cx.focus_handle().tab_stop(true),
            surface: Rc::default(),
            drag: None,
            map_type: MapType::default(),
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

    /// Why the map cannot be drawn on this PC, if that is so.
    #[must_use]
    pub fn problem(&self) -> Option<&str> {
        match &self.load {
            Load::Ready(ready) => ready.problem.as_deref(),
            _ => None,
        }
    }

    /// True once a picture of the map is there.
    #[must_use]
    pub fn is_drawn(&self) -> bool {
        matches!(&self.load, Load::Ready(ready) if ready.drawing.is_some())
    }

    fn opened(
        &mut self,
        opened: Result<(Arc<PmtilesPackage>, PackageView, Ground), PackageError>,
        cx: &mut Context<Self>,
    ) {
        self.load = match opened {
            Ok((package, view, ground)) => {
                let (renderer, drawn) = Renderer::start(package);
                let pictures = cx.spawn(async move |this, cx| {
                    while let Ok(drawn) = drawn.recv().await {
                        if this.update(cx, |this, cx| this.drawn(drawn, cx)).is_err() {
                            return;
                        }
                    }
                    // The thread ended on its own. If it told no reason, it panicked.
                    let _ = this.update(cx, |this, cx| this.stopped(cx));
                });
                Load::Ready(Box::new(Ready {
                    viewport: Viewport::new(FIRST_SIZE, &view),
                    projection: view.projection,
                    marked: None,
                    ground,
                    measured: false,
                    renderer: Rc::new(RefCell::new(renderer)),
                    drawing: None,
                    problem: None,
                    _pictures: pictures,
                }))
            }
            Err(error) => Load::Failed(error.to_string()),
        };
        cx.notify();
    }

    /// A picture is finished, or there will be none.
    fn drawn(&mut self, drawn: Drawn, cx: &mut Context<Self>) {
        let Load::Ready(ready) = &mut self.load else {
            return;
        };
        match drawn {
            Ok(drawing) => {
                if let Some(old) = ready.drawing.replace(drawing) {
                    cx.drop_image(old.image, None);
                }
            }
            Err(problem) => ready.problem = Some(problem),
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
        cx.notify();
    }

    /// No more pictures will come.
    fn stopped(&mut self, cx: &mut Context<Self>) {
        if let Load::Ready(ready) = &mut self.load {
            ready
                .problem
                .get_or_insert_with(|| "the map renderer stopped".into());
            cx.notify();
        }
    }

    /// Changes the view. The next paint asks for its picture.
    fn change_view(&mut self, change: impl FnOnce(&mut Viewport), cx: &mut Context<Self>) {
        let Load::Ready(ready) = &mut self.load else {
            return;
        };
        let before = ready.viewport;
        change(&mut ready.viewport);
        if ready.viewport != before {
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

    /// Whether the view can be brought closer, and taken farther out.
    #[must_use]
    pub fn can_zoom(&self) -> (bool, bool) {
        match &self.load {
            Load::Ready(ready) => (ready.viewport.can_zoom_in(), ready.viewport.can_zoom_out()),
            _ => (false, false),
        }
    }

    /// Whether the package has what a map of this type shows.
    #[must_use]
    pub fn has_type(&self, map_type: MapType) -> bool {
        match &self.load {
            Load::Ready(ready) => ready.ground.has(map_type),
            _ => map_type == MapType::Plain,
        }
    }

    /// How the ground is drawn: as chosen, or the nearest simpler type that the package has.
    #[must_use]
    pub fn map_type(&self) -> MapType {
        MapType::ALL
            .into_iter()
            .rev()
            .skip_while(|map_type| *map_type != self.map_type)
            .find(|map_type| self.has_type(*map_type))
            .unwrap_or(MapType::Plain)
    }

    pub fn set_map_type(&mut self, map_type: MapType, cx: &mut Context<Self>) {
        self.map_type = map_type;
        cx.notify();
    }

    /// Marks `place` on the map and brings it to the middle.
    pub fn mark(&mut self, place: FoundPlace, cx: &mut Context<Self>) {
        let Load::Ready(ready) = &mut self.load else {
            return;
        };
        let [x, z] = place.position().map(f64::from);
        let Ok((across, down)) = ready.projection.tile_position(x, z, 0) else {
            return;
        };
        if !(across.is_finite() && down.is_finite()) {
            return;
        }
        let world = [across, down];
        ready.marked = Some(Marked { place, world });
        ready.viewport.look_at(world, PLACE_ZOOM);
        cx.notify();
    }

    /// Takes the mark off.
    pub fn unmark(&mut self, cx: &mut Context<Self>) {
        if let Load::Ready(ready) = &mut self.load
            && ready.marked.take().is_some()
        {
            cx.notify();
        }
    }

    /// The name of the marked place.
    #[must_use]
    pub fn marked(&self) -> Option<SharedString> {
        match &self.load {
            Load::Ready(ready) => ready.marked.as_ref().map(|marked| marked.place.name()),
            _ => None,
        }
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

impl Render for MapPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        match &self.load {
            Load::Opening(_) => self.message(tr!(t, "preview_loading"), false, cx),
            Load::Failed(why) => self.message(tr!(t, "preview_failed", why = why), true, cx),
            Load::Ready(ready) => self.surface_of(ready, window, cx),
        }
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
            .text_color(if is_problem {
                cx.theme().danger
            } else {
                cx.theme().muted_foreground
            })
            .child(div().min_w_0().text_center().child(text))
            .into_any_element()
    }

    /// The map itself: a canvas that paints the last picture, with the marked place over it.
    fn surface_of(
        &self,
        ready: &Ready,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = i18n::current(cx);
        let dark = is_dark(cx);
        let map_type = self.map_type();
        let viewport = ready.viewport;
        let measured_before = ready.measured;
        let (surface, renderer) = (self.surface.clone(), ready.renderer.clone());
        let drawing = ready.drawing.clone();
        let problem = ready
            .problem
            .as_ref()
            .map(|why| tr!(t, "preview_cannot_draw", why = why));
        let weak = cx.entity().downgrade();
        let map = canvas(
            move |bounds, window, cx| {
                surface.set(bounds);
                let measured = [f64::from(bounds.size.width), f64::from(bounds.size.height)];
                let known = viewport.size();
                if !measured_before
                    || (measured[0] - known[0]).abs() > 0.5
                    || (measured[1] - known[1]).abs() > 0.5
                {
                    // Report it after this frame: the view cannot be changed while it paints.
                    let weak = weak.clone();
                    window.defer(cx, move |_, cx| {
                        weak.update(cx, |this, cx| this.resized(measured, cx)).ok();
                    });
                } else {
                    renderer.borrow_mut().draw(Order {
                        viewport,
                        scale: window.scale_factor(),
                        dark,
                        map_type,
                    });
                }
            },
            move |bounds, (), window, _| {
                // A picture in the colors of the other theme would flash.
                let Some(drawing) = drawing.filter(|drawing| drawing.order.dark == dark) else {
                    return;
                };
                let (origin, side) = viewport.place(&drawing.order.viewport, drawing.size);
                let place = Bounds::new(
                    bounds.origin + point(px(origin[0] as f32), px(origin[1] as f32)),
                    size(px(side[0] as f32), px(side[1] as f32)),
                );
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    // An error says that the window has no room for the picture; the next one may fit.
                    let _ = window.paint_image(
                        bounds,
                        place,
                        Corners::default(),
                        drawing.image,
                        0,
                        false,
                    );
                });
            },
        )
        .size_full();

        // Drawn over the map: a border of its own would take room from it.
        let is_focus_seen = self.focus.is_focused(window) && window.last_input_was_keyboard();
        div()
            .id("map-preview-surface")
            .role(Role::Image)
            .test_support()
            .aria_label(tr!(t, "preview_label"))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(resources::sea(dark)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::begin_drag))
            .on_mouse_move(cx.listener(Self::drag_to))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_drag))
            .on_scroll(cx.listener(Self::scroll))
            .on_key_down(cx.listener(Self::press))
            .child(map)
            .children(
                ready
                    .marked
                    .as_ref()
                    .map(|marked| Self::mark_of(marked, viewport, cx)),
            )
            .when(is_focus_seen, |surface| {
                surface.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_2()
                        .border_color(cx.theme().ring),
                )
            })
            .when_some(problem, |surface, problem| {
                surface.child(
                    div()
                        .id("map-preview-problem")
                        .role(Role::Alert)
                        .test_support()
                        .aria_label(problem.clone())
                        .absolute()
                        .bottom_3()
                        .left_3()
                        // Clear of the buttons in the corner.
                        .right_16()
                        .p_3()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().background)
                        .text_color(cx.theme().danger)
                        .child(problem),
                )
            })
            .into_any_element()
    }

    /// A dot on the marked place and its name above it.
    fn mark_of(marked: &Marked, viewport: Viewport, cx: &App) -> gpui_kit::AnyElement {
        let detail = marked.place.detail(i18n::current(cx));
        let name = marked.place.name();
        let [across, down] = viewport.to_screen(marked.world);
        // A box without a size at the place itself: what is in it is laid out round that point.
        div()
            .absolute()
            .left(px(across as f32))
            .top(px(down as f32))
            .size_0()
            .child(
                div()
                    .absolute()
                    .left(rems(-0.5))
                    .top(rems(-0.5))
                    .size_4()
                    .rounded_full()
                    .border_2()
                    .border_color(cx.theme().primary_foreground)
                    .bg(cx.theme().primary)
                    .shadow_md(),
            )
            .child(
                div()
                    .absolute()
                    .bottom(rems(0.875))
                    .left(rems(-MARK_WIDTH / 2.0))
                    .w(rems(MARK_WIDTH))
                    .flex()
                    .justify_center()
                    .child(
                        v_flex()
                            .id("map-preview-mark")
                            .role(Role::Status)
                            .test_support()
                            .aria_label(SharedString::from(format!("{name}, {detail}")))
                            .max_w_full()
                            .px_3()
                            .py_1()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().popover)
                            .shadow_md()
                            .child(div().truncate().child(name))
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(detail),
                            ),
                    ),
            )
            .into_any_element()
    }
}
