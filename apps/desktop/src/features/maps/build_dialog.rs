//! The question before a map is built: what goes into it. The last answer is kept for the next build.

use std::cell::Cell;
use std::rc::Rc;

use companion_service::MapPart;
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dialog::DialogFooter,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, SharedString, Window, px};

use super::text::part_name;
use crate::i18n::{self, Language, tr};
use crate::settings;
use crate::ui::setting::note;

/// The parts as they are ticked while the dialog is open.
struct Choice {
    left_out: Vec<MapPart>,
}

impl Choice {
    fn set(&mut self, part: MapPart, wanted: bool) {
        let left_out = |of: MapPart| {
            if of == part {
                !wanted
            } else {
                self.left_out.contains(&of)
            }
        };
        self.left_out = MapPart::ALL.into_iter().filter(|p| left_out(*p)).collect();
    }
}

impl Render for Choice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = i18n::current(cx);
        v_flex()
            .gap_4()
            .child(note(cx).child(tr!(t, "build_choice_note")))
            .children(MapPart::ALL.map(|part| {
                Checkbox::new(SharedString::from(format!("build-with-{}", part.code())))
                    .label(part_name(part, t))
                    .checked(!self.left_out.contains(&part))
                    .child(note(cx).child(part_note(part, t)))
                    .on_change(cx.listener(move |choice, wanted: &bool, _, cx| {
                        choice.set(part, *wanted);
                        cx.notify();
                    }))
            }))
    }
}

/// What the map has or loses with a part.
fn part_note(part: MapPart, t: Language) -> SharedString {
    match part {
        MapPart::Shading => tr!(t, "part_shading_note"),
        MapPart::Water => tr!(t, "part_water_note"),
        MapPart::Elevation => tr!(t, "part_elevation_note"),
        MapPart::Buildings => tr!(t, "part_buildings_note"),
    }
}

/// Asks what goes into the map for the profile `name`, and does `build` with what is left out of it.
pub(super) fn ask_what_to_build(
    name: SharedString,
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(Vec<MapPart>, &mut App) + 'static,
) {
    let left_out = settings::current(cx).map_left_out;
    let choice = cx.new(|_| Choice { left_out });
    let go = {
        let choice = choice.clone();
        Rc::new(move |cx: &mut App| {
            let left_out = choice.read(cx).left_out.clone();
            remember(&left_out, cx);
            build(left_out, cx);
        })
    };
    // On the button and not on the first checkbox, which Enter would untick.
    let start = cx.focus_handle();
    let opening = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if opening.replace(false) {
            start.focus(window, cx);
        }
        let t = i18n::current(cx);
        let (on_enter, on_click) = (Rc::clone(&go), Rc::clone(&go));
        dialog
            .title(tr!(t, "build_map_for", name = &name))
            .w(px(460.))
            .child(choice.clone())
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("cancel-build-choice")
                            .outline()
                            .label(tr!(t, "cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("start-build")
                            .track_focus(&start)
                            .primary()
                            .label(tr!(t, "build_start"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                on_click(cx);
                            }),
                    ),
            )
            .on_ok(move |_, _, cx| {
                on_enter(cx);
                true
            })
    });
}

/// Offers the same choice the next time. If it cannot be written it lasts until the app closes.
fn remember(left_out: &[MapPart], cx: &mut App) {
    let mut settings = settings::current(cx);
    if settings.map_left_out == left_out {
        return;
    }
    settings.map_left_out = left_out.to_vec();
    if let Err(error) = settings::change(settings, cx) {
        eprintln!("cabpilot: could not save what goes into a map ({error})");
    }
}
