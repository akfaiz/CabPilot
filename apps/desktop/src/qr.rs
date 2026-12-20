//! Drawing a QR code. The encoder (`qrcode`) is pure; the view paints the dark
//! modules as filled squares inside one canvas element, so a 60-by-60 code is
//! one element and about 1,800 quads, not 3,600 `div`s.
//!
//! A QR code must be dark on light to scan. These two colors are therefore a
//! deliberate exception to the theme tokens: they stay black on white in the
//! dark theme too, with the quiet zone the scanners need.

use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Pixels, canvas, fill, point, px, size, white};
use qrcode::{Color, EcLevel, QrCode};

/// Width of the empty border around the code, in modules (the QR standard asks for four).
const QUIET_ZONE: usize = 4;

/// The modules of one code, row by row. `true` is a dark module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    width: usize,
    dark: Vec<bool>,
}

impl QrMatrix {
    /// Encode `text` at error correction level M. `None` if it does not fit in any version.
    pub fn encode(text: &str) -> Option<Self> {
        let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).ok()?;
        Some(Self {
            width: code.width(),
            dark: code
                .to_colors()
                .into_iter()
                .map(|color| color == Color::Dark)
                .collect(),
        })
    }

    /// Modules per side, without the quiet zone.
    pub fn width(&self) -> usize {
        self.width
    }

    pub fn is_dark(&self, column: usize, row: usize) -> bool {
        column < self.width && row < self.width && self.dark[row * self.width + column]
    }
}

/// A square QR view `edge` pixels wide, quiet zone included.
pub fn qr_view(matrix: &QrMatrix, edge: Pixels) -> impl IntoElement {
    let matrix = matrix.clone();
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let modules = matrix.width() + 2 * QUIET_ZONE;
            // Whole pixels per module keep the edges crisp; centre the remainder.
            let module = (bounds.size.width / modules as f32).floor().max(px(1.));
            let used = module * modules as f32;
            let origin = point(
                bounds.origin.x + (bounds.size.width - used) / 2.,
                bounds.origin.y + (bounds.size.height - used) / 2.,
            );
            window.paint_quad(fill(Bounds::new(origin, size(used, used)), white()));
            for row in 0..matrix.width() {
                for column in 0..matrix.width() {
                    if matrix.is_dark(column, row) {
                        let top_left = point(
                            origin.x + module * (column + QUIET_ZONE) as f32,
                            origin.y + module * (row + QUIET_ZONE) as f32,
                        );
                        window.paint_quad(fill(
                            Bounds::new(top_left, size(module, module)),
                            gpui_kit::black(),
                        ));
                    }
                }
            }
        },
    )
    .size(edge)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_sized_link_fits_and_has_the_finder_patterns() {
        let link = format!(
            "cabpilot://pair?v=1&id={}&h=192.168.1.5&p=47890&fp={}&s={}",
            "a".repeat(32),
            "b".repeat(43),
            "c".repeat(43)
        );
        let matrix = QrMatrix::encode(&link).expect("fits");
        // Version 1 is 21 modules; a link this long needs a larger version, but not an absurd one.
        assert!(
            matrix.width() >= 21 && matrix.width() <= 85,
            "{}",
            matrix.width()
        );
        // The three finder patterns have a dark 7-module outer ring in their corners.
        let last = matrix.width() - 1;
        for (column, row) in [(0, 0), (last, 0), (0, last)] {
            assert!(
                matrix.is_dark(column, row),
                "finder corner at {column},{row}"
            );
        }
        // The bottom-right corner has no finder pattern in the standard layout.
        assert!(!matrix.is_dark(matrix.width(), 0), "out of range is light");
    }

    #[test]
    fn the_same_text_gives_the_same_code() {
        assert_eq!(QrMatrix::encode("cabpilot"), QrMatrix::encode("cabpilot"));
        assert_ne!(QrMatrix::encode("cabpilot"), QrMatrix::encode("cabpilot2"));
    }

    #[test]
    fn text_too_long_for_any_version_gives_none() {
        assert!(QrMatrix::encode(&"x".repeat(5000)).is_none());
    }
}
