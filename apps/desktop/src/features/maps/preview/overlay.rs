//! Paints what lies over the map's shapes: pictures and names, leaving out any
//! that would cover a more important one. The order of importance is the
//! tablet's: places, ferry and train lines, pictures, then the pictures' names.

use gpui_kit::{
    App, Bounds, Corners, FontWeight, Pixels, ShapedLine, SharedString, TextAlign, TextRun, Window,
    point, px, size,
};

use super::frame::{Frame, LabelSpec};
use super::pictures::Pictures;

/// The room between a picture and the name beside it.
const NAME_GAP: f32 = 4.0;

/// What is already covered.
#[derive(Default)]
struct Taken(Vec<Bounds<Pixels>>);

impl Taken {
    /// Takes `area`, with `padding` round it kept clear, unless something is there.
    fn claim(&mut self, area: Bounds<Pixels>, padding: f32) -> bool {
        let padded = area.dilate(px(padding));
        if self.0.iter().any(|other| other.intersects(&padded)) {
            return false;
        }
        self.0.push(padded);
        true
    }
}

/// Where a name of `text` size may go beside a picture of `icon` size centered on
/// `at`, the best first: right, left, below, above (the style's anchors).
fn beside(at: [f32; 2], icon: [f32; 2], text: [f32; 2]) -> [[f32; 2]; 4] {
    let [x, y] = at;
    let (dx, dy) = (icon[0] / 2.0 + NAME_GAP, icon[1] / 2.0 + NAME_GAP);
    let [w, h] = text;
    [
        [x + dx, y - h / 2.0],
        [x - dx - w, y - h / 2.0],
        [x - w / 2.0, y + dy],
        [x - w / 2.0, y - dy - h],
    ]
}

/// A name shaped and placed, ready to paint.
struct Words {
    text: ShapedLine,
    halo: ShapedLine,
    origin: gpui_kit::Point<Pixels>,
    line_height: Pixels,
}

/// The letters of `label` in its color and in its halo's.
fn shape(label: &LabelSpec, window: &mut Window) -> (ShapedLine, ShapedLine) {
    let mut font = window.text_style().font();
    font.weight = FontWeight::BOLD;
    let text: SharedString = label.text.clone().into();
    let line = |color| {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text.clone(), px(label.size), &[run], None)
    };
    (line(label.color), line(label.halo))
}

/// Paints the pictures and names of `frame`.
pub fn paint(frame: &Frame, pictures: &Pictures, window: &mut Window, cx: &mut App) {
    let mut taken = Taken::default();
    let mut words = Vec::new();
    for label in &frame.labels {
        let (text, halo) = shape(label, window);
        let line_height = px(label.size) * 1.25;
        let origin = point(
            px(label.at[0]) - text.width / 2.0,
            px(label.at[1]) - line_height / 2.0,
        );
        if taken.claim(Bounds::new(origin, size(text.width, line_height)), 3.0) {
            words.push(Words {
                text,
                halo,
                origin,
                line_height,
            });
        }
    }

    let mut shown = Vec::new();
    for icon in &frame.icons {
        let Some(picture) = pictures.get(&icon.picture) else {
            continue;
        };
        let pixels = picture.size(0);
        let drawn = [
            i32::from(pixels.width) as f32 * icon.scale,
            i32::from(pixels.height) as f32 * icon.scale,
        ];
        let area = Bounds::new(
            point(
                px(icon.at[0] - drawn[0] / 2.0),
                px(icon.at[1] - drawn[1] / 2.0),
            ),
            size(px(drawn[0]), px(drawn[1])),
        );
        if taken.claim(area, icon.padding) {
            shown.push((icon, picture, area, drawn));
        }
    }

    // Names come after every picture, so that none takes a picture's place.
    for (icon, _, _, drawn) in &shown {
        let Some(label) = &icon.name else {
            continue;
        };
        let (text, halo) = shape(label, window);
        let line_height = px(label.size) * 1.25;
        let extent = [f32::from(text.width), f32::from(line_height)];
        let place = beside(icon.at, *drawn, extent)
            .into_iter()
            .map(|[x, y]| point(px(x), px(y)))
            .find(|origin| taken.claim(Bounds::new(*origin, size(text.width, line_height)), 1.0));
        if let Some(origin) = place {
            words.push(Words {
                text,
                halo,
                origin,
                line_height,
            });
        }
    }

    for (_, picture, area, _) in shown {
        // A picture that cannot be uploaded is a gap in the map, like a tile that cannot be read.
        let _ = window.paint_image(area, area, Corners::default(), picture, 0, false);
    }
    for word in words {
        // A ring of the background color round the letters keeps them readable over roads.
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            let _ = word.halo.paint(
                point(word.origin.x + px(dx), word.origin.y + px(dy)),
                word.line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        let _ = word.text.paint(
            word.origin,
            word.line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(10.), px(10.)))
    }

    #[test]
    fn what_would_cover_something_taken_is_refused() {
        let mut taken = Taken::default();
        assert!(taken.claim(area(0., 0.), 2.0));
        assert!(!taken.claim(area(5., 5.), 0.0));
        assert!(!taken.claim(area(13., 0.), 2.0), "within the padding");
        assert!(taken.claim(area(30., 0.), 2.0));
    }

    #[test]
    fn a_name_goes_right_of_its_picture_then_left_below_and_above() {
        let [right, left, below, above] = beside([100.0, 100.0], [20.0, 20.0], [40.0, 10.0]);
        assert_eq!(right, [114.0, 95.0]);
        assert_eq!(left, [46.0, 95.0]);
        assert_eq!(below, [80.0, 114.0]);
        assert_eq!(above, [80.0, 76.0]);
    }
}
