//! The game's map icons (gas pump, bed, wrench, ...). They are stored as
//! signed-distance-field textures: each of the four bytes of a pixel is the
//! distance to the edge of one shape, and the material (`ui.sdf.rfx`) gives the
//! color of each shape in its `aux` rows. Drawing an icon means turning every
//! distance into coverage and adding the colors up.
//!
//! How the rows and bytes go together was read from the format notes of other
//! map projects and checked against the game's own pictures; no code is taken
//! from them.

/// What an icon's material says: the texture it names and, for a distance
/// field icon, the four shape colors.
#[derive(Clone, Debug, PartialEq)]
pub struct IconMaterial {
    /// The texture file name as written (`gas_ico.tobj`).
    pub source: String,
    /// Colors of the four distance channels, as RGBA in 0 to 1: rows `aux[1]`
    /// to `aux[4]` (row 0 holds the picture size). Empty for a plain texture.
    pub colors: Vec<[f32; 4]>,
}

/// Reads an icon material: `source : "name.tobj"` and the `aux[n] : { a, b, c, d }`
/// rows. `None` if no texture is named or the name could leave the folder.
pub fn parse_material(text: &str) -> Option<IconMaterial> {
    let mut source = None;
    let mut rows: Vec<(usize, [f32; 4])> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("source")
            && rest.trim_start().starts_with(':')
        {
            source = source.or_else(|| line.split('"').nth(1).map(|s| s.trim().to_owned()));
        } else if let Some(rest) = line.strip_prefix("aux[") {
            let Some((index, values)) = rest.split_once(']') else {
                continue;
            };
            let Ok(index) = index.trim().parse::<usize>() else {
                continue;
            };
            let numbers: Vec<f32> = values
                .split(['{', '}', ','])
                .filter_map(|v| v.trim().trim_start_matches(':').trim().parse().ok())
                .collect();
            if let Ok(row) = <[f32; 4]>::try_from(numbers.as_slice()) {
                rows.push((index, row));
            }
        }
    }
    let source = source?;
    let safe = source.ends_with(".tobj")
        && !source
            .split('/')
            .any(|part| part.is_empty() || part == "..")
        && source
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
    if !safe {
        return None;
    }
    rows.sort_by_key(|(index, _)| *index);
    let colors = (1..=4)
        .map(|wanted| rows.iter().find(|(i, _)| *i == wanted).map(|(_, row)| *row))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default();
    Some(IconMaterial { source, colors })
}

/// How much larger than the texture an icon is drawn. The shapes are distance
/// fields, so they stay sharp when sampled between texels.
pub const SCALE: u32 = 4;

/// A texture's four distance bytes turned into RGBA pixels, `SCALE` times larger
/// each way: every byte is sampled between texels (bilinear), becomes coverage
/// by a smooth step around the middle (128 is the shape's edge), is multiplied
/// by its shape's color (brightened by gamma 1/2.2, as other map projects'
/// format notes describe) and the four are added. `colors` must hold four rows
/// and `pixels` `width * height * 4` bytes; anything else gives an empty image.
pub fn render_distance_field(
    pixels: &[u8],
    width: u32,
    height: u32,
    colors: &[[f32; 4]],
) -> (u32, u32, Vec<u8>) {
    const SMOOTHNESS: f32 = 0.1;
    let (w, h) = (width as usize, height as usize);
    if colors.len() != 4 || w == 0 || h == 0 || pixels.len() != w * h * 4 {
        return (0, 0, Vec::new());
    }
    let (out_w, out_h) = (w * SCALE as usize, h * SCALE as usize);
    let tint: Vec<[f32; 4]> = colors
        .iter()
        .map(|c| c.map(|v| v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0))
        .collect();
    let texel = |x: usize, y: usize, channel: usize| f32::from(pixels[(y * w + x) * 4 + channel]);
    let mut out = Vec::with_capacity(out_w * out_h * 4);
    for oy in 0..out_h {
        // Texel centers are at +0.5; clamp at the edge.
        let fy = ((oy as f32 + 0.5) / SCALE as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, ty) = (fy.floor() as usize, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for ox in 0..out_w {
            let fx = ((ox as f32 + 0.5) / SCALE as f32 - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, tx) = (fx.floor() as usize, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            let mut sum = [0.0_f32; 4];
            for (channel, color) in tint.iter().enumerate() {
                let top = texel(x0, y0, channel) * (1.0 - tx) + texel(x1, y0, channel) * tx;
                let bottom = texel(x0, y1, channel) * (1.0 - tx) + texel(x1, y1, channel) * tx;
                let distance = (top * (1.0 - ty) + bottom * ty) / 255.0;
                let coverage = smoothstep(0.5 - SMOOTHNESS, 0.5 + SMOOTHNESS, distance);
                for (total, c) in sum.iter_mut().zip(color) {
                    *total += coverage * c;
                }
            }
            out.extend(sum.iter().map(|v| v.clamp(0.0, 255.0).round() as u8));
        }
    }
    (out_w as u32, out_h as u32, out)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAS: &str = r#"effect : "ui.sdf.rfx" {
	aux[0] : { 32.00000, 32.00000, 2.00000, 0.00000 }
	aux[1] : { 0.00000, 0.22323, 0.03434, 1.00000 }
	aux[2] : { 1.00000, 1.00000, 1.00000, 1.00000 }
	aux[3] : { 0.00000, 0.00000, 0.00000, 0.00000 }
	aux[4] : { 0.00000, 0.00000, 0.00000, 0.00000 }
	texture : "texture" {
		source : "gas_ico.tobj"
		u_address : clamp
	}
}"#;

    #[test]
    fn a_distance_field_material_gives_its_texture_and_four_colors() {
        let material = parse_material(GAS).unwrap();
        assert_eq!(material.source, "gas_ico.tobj");
        assert_eq!(material.colors.len(), 4);
        assert_eq!(material.colors[0], [0.0, 0.22323, 0.03434, 1.0]);
        assert_eq!(material.colors[1], [1.0; 4]);
    }

    #[test]
    fn a_plain_material_has_no_colors_and_an_unsafe_source_is_refused() {
        let plain = "effect : \"ui.rfx\" {\n\ttexture : \"texture\" {\n\t\tsource : \"road_a_a1.tobj\"\n\t}\n}";
        let material = parse_material(plain).unwrap();
        assert_eq!(material.source, "road_a_a1.tobj");
        assert!(material.colors.is_empty());
        assert!(parse_material("source : \"../x.tobj\"").is_none());
        assert!(parse_material("source : \"a b.tobj\"").is_none());
        assert!(parse_material("nothing here").is_none());
    }

    #[test]
    fn a_shape_is_solid_inside_clear_outside_and_adds_up_with_another() {
        let white = [1.0; 4];
        let green = [0.0, 1.0, 0.0, 1.0];
        let colors = [green, white, [0.0; 4], [0.0; 4]];
        // Three pixels in a row: far inside the first shape only, far inside
        // both, far outside both. Read each one's middle after scaling.
        let pixels = [255, 0, 0, 0, 255, 255, 0, 0, 0, 0, 0, 0];
        let (w, h, out) = render_distance_field(&pixels, 3, 1, &colors);
        assert_eq!((w, h), (3 * SCALE, SCALE));
        let at = |texel: u32| {
            let x = (texel * SCALE + SCALE / 2) as usize;
            out[x * 4..x * 4 + 4].to_vec()
        };
        assert_eq!(at(0), [0, 255, 0, 255]);
        assert_eq!(at(1), [255, 255, 255, 255]);
        assert_eq!(at(2), [0, 0, 0, 0]);
    }

    #[test]
    fn the_edge_is_between_the_texels_not_a_staircase() {
        let colors = [[1.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]];
        // Inside, on the edge, outside: coverage falls across, with steps between.
        let (w, _, out) =
            render_distance_field(&[255, 0, 0, 0, 128, 0, 0, 0, 0, 0, 0, 0], 3, 1, &colors);
        let row: Vec<u8> = (0..w as usize).map(|x| out[x * 4]).collect();
        assert!(row.windows(2).all(|p| p[0] >= p[1]), "{row:?}");
        assert_eq!(row[0], 255);
        assert_eq!(row[row.len() - 1], 0);
        assert!(row.iter().any(|v| (10..=245).contains(v)), "{row:?}");
    }

    #[test]
    fn a_wrong_size_or_color_count_gives_no_image() {
        let colors = [[1.0; 4]; 4];
        assert_eq!(render_distance_field(&[0; 7], 1, 2, &colors).2.len(), 0);
        assert_eq!(
            render_distance_field(&[0; 4], 1, 1, &colors[..3]).2.len(),
            0
        );
        assert_eq!(render_distance_field(&[], 0, 0, &colors).2.len(), 0);
    }
}

/// Side of the pictures drawn here, in pixels.
const DRAWN_SIZE: u32 = 96;

/// Draws a picture from a signed distance function: `shape(x, y)` is the
/// distance (in pixels, negative inside) of the point to the shape's edge, and
/// the pixel is blended by it for an edge about a pixel wide.
fn draw(colors: impl Fn(f32, f32) -> [f32; 4]) -> Vec<u8> {
    let size = DRAWN_SIZE as usize;
    let mut rgba = Vec::with_capacity(size * size * 4);
    for py in 0..size {
        for px in 0..size {
            let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
            let c = colors(x, y);
            rgba.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    rgba
}

/// Coverage of a shape from its distance to the edge (negative inside).
fn cover(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// Source-over blend of `top` (premultiplied by `alpha`) onto `bottom`.
fn over(bottom: [f32; 4], top: [f32; 3], alpha: f32) -> [f32; 4] {
    let a = alpha + bottom[3] * (1.0 - alpha);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mix = |t: f32, b: f32| (t * alpha + b * bottom[3] * (1.0 - alpha)) / a;
    [
        mix(top[0], bottom[0]),
        mix(top[1], bottom[1]),
        mix(top[2], bottom[2]),
        a,
    ]
}

/// Distance of a point to the segment `a`-`b`.
fn to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0);
    (p[0] - (a[0] + t * ab[0])).hypot(p[1] - (a[1] + t * ab[1]))
}

/// Signed distance to a triangle (negative inside), as the largest of the
/// distances to its three edge lines.
fn triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    let edge = |from: [f32; 2], to: [f32; 2], inside: [f32; 2]| {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = dx.hypot(dy);
        let side = ((p[0] - from[0]) * dy - (p[1] - from[1]) * dx) / length;
        let toward = ((inside[0] - from[0]) * dy - (inside[1] - from[1]) * dx) / length;
        if toward > 0.0 { -side } else { side }
    };
    edge(a, b, c).max(edge(b, c, a)).max(edge(c, a, b))
}

/// A road work sign: a yellow warning triangle with a red border and a dark
/// exclamation mark, as a PNG. Drawn here, not read from the game, which has no
/// such map icon.
pub fn roadwork_icon() -> Option<Vec<u8>> {
    let s = DRAWN_SIZE as f32;
    let (top, left, right) = ([s / 2.0, 6.0], [4.0, s - 12.0], [s - 4.0, s - 12.0]);
    let rgba = draw(|x, y| {
        let p = [x, y];
        let outer = triangle(p, top, left, right);
        let inner = outer + 9.0;
        let mut c = [0.0; 4];
        c = over(c, [0.85, 0.16, 0.12], cover(outer));
        c = over(c, [1.0, 0.82, 0.2], cover(inner));
        let bar = to_segment(p, [s / 2.0, 34.0], [s / 2.0, 58.0]) - 4.5;
        let dot = (x - s / 2.0).hypot(y - 70.0) - 5.0;
        c = over(c, [0.1, 0.1, 0.12], cover(bar.min(dot)));
        c
    });
    map_tiles::encode_png(DRAWN_SIZE, DRAWN_SIZE, &rgba)
}

/// A level crossing sign: a white disc with a red ring and a dark crossbuck,
/// as a PNG.
pub fn railcrossing_icon() -> Option<Vec<u8>> {
    let s = DRAWN_SIZE as f32;
    let rgba = draw(|x, y| {
        let p = [x, y];
        let disc = (x - s / 2.0).hypot(y - s / 2.0) - (s / 2.0 - 4.0);
        let mut c = [0.0; 4];
        c = over(c, [0.85, 0.16, 0.12], cover(disc));
        c = over(c, [1.0, 1.0, 1.0], cover(disc + 8.0));
        let a = to_segment(p, [28.0, 28.0], [s - 28.0, s - 28.0]) - 5.0;
        let b = to_segment(p, [s - 28.0, 28.0], [28.0, s - 28.0]) - 5.0;
        c = over(c, [0.1, 0.1, 0.12], cover(a.min(b)));
        c
    });
    map_tiles::encode_png(DRAWN_SIZE, DRAWN_SIZE, &rgba)
}

/// A traffic light: a dark housing with a white rim and the three lamps, as a
/// PNG. All three are lit, because the map does not know which one is.
pub fn traffic_light_icon() -> Option<Vec<u8>> {
    let middle = DRAWN_SIZE as f32 / 2.0;
    let rgba = draw(|x, y| {
        let housing = to_segment([x, y], [middle, 26.0], [middle, 70.0]);
        let mut c = [0.0; 4];
        c = over(c, [1.0, 1.0, 1.0], cover(housing - 22.0));
        c = over(c, [0.13, 0.15, 0.18], cover(housing - 18.0));
        for (lamp_y, color) in [
            (26.0, [0.93, 0.23, 0.18]),
            (48.0, [1.0, 0.78, 0.16]),
            (70.0, [0.2, 0.75, 0.36]),
        ] {
            let lamp = (x - middle).hypot(y - lamp_y) - 9.0;
            c = over(c, color, cover(lamp));
        }
        c
    });
    map_tiles::encode_png(DRAWN_SIZE, DRAWN_SIZE, &rgba)
}

#[cfg(test)]
mod drawn_tests {
    use super::*;

    #[test]
    fn the_drawn_icons_are_pngs_with_an_opaque_middle_and_clear_corners() {
        for png in [
            roadwork_icon().unwrap(),
            railcrossing_icon().unwrap(),
            traffic_light_icon().unwrap(),
        ] {
            assert_eq!(&png[1..4], b"PNG");
        }
        let rgba = draw(|x, y| {
            let d = (x - 48.0).hypot(y - 48.0) - 20.0;
            over([0.0; 4], [1.0, 0.0, 0.0], cover(d))
        });
        let at = |x: usize, y: usize| rgba[(y * 96 + x) * 4 + 3];
        assert_eq!(at(48, 48), 255);
        assert_eq!(at(0, 0), 0);
    }
}
