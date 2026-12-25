//! The pictures of a package (company logos, road shields, facility icons),
//! decoded as tiles first ask for them and kept while the preview is open.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use gpui_kit::{Image, ImageFormat, RenderImage, SvgRenderer};
use map_tiles::PmtilesPackage;

/// Most pictures kept, as the tablet keeps: a map holds about a thousand.
const MAX_PICTURES: usize = 2_000;
/// The longest side of a picture that is decoded: the game's are 128 pixels.
const MAX_SIDE: u32 = 512;

/// The decoded pictures, shared by the tasks that read tiles and the painting.
pub struct Pictures {
    renderer: SvgRenderer,
    /// `None` for a picture the package does not have or that cannot be read.
    cache: Mutex<HashMap<String, Option<Arc<RenderImage>>>>,
}

impl Pictures {
    pub fn new(renderer: SvgRenderer) -> Self {
        Self {
            renderer,
            cache: Mutex::default(),
        }
    }

    /// Reads and decodes the picture `name` unless that was tried before. Not for the UI thread.
    pub fn load(&self, package: &PmtilesPackage, name: &str) {
        {
            let cache = self.lock();
            if cache.contains_key(name) || cache.len() >= MAX_PICTURES {
                return;
            }
        }
        // Decoded without the lock: painting must not wait for it.
        let picture = package
            .image(name)
            .ok()
            .flatten()
            .filter(|png| fits(png))
            .and_then(|png| {
                Image::from_bytes(ImageFormat::Png, png)
                    .to_image_data(self.renderer.clone())
                    .ok()
            });
        self.lock().entry(name.to_owned()).or_insert(picture);
    }

    /// The picture `name`, if it has been loaded.
    pub fn get(&self, name: &str) -> Option<Arc<RenderImage>> {
        self.lock().get(name).cloned().flatten()
    }

    /// How many pictures are decoded.
    pub fn len(&self) -> usize {
        self.lock().values().flatten().count()
    }

    /// Hands over every picture, so that its copy in the window can be let go.
    pub fn take(&self) -> Vec<Arc<RenderImage>> {
        self.lock()
            .drain()
            .filter_map(|(_, picture)| picture)
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Option<Arc<RenderImage>>>> {
        // The map stays good if a holder panicked: entries are inserted whole.
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// True for a PNG whose size, as its header says, is one worth decoding.
fn fits(png: &[u8]) -> bool {
    let side = |at: usize| {
        png.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_be_bytes)
            .filter(|side| (1..=MAX_SIDE).contains(side))
    };
    png.starts_with(b"\x89PNG\r\n\x1a\n") && side(16).is_some() && side(20).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_png_of_a_sensible_size_is_decoded() {
        let png = map_tiles::encode_png(2, 3, &[255; 24]).unwrap();
        assert!(fits(&png));
        let mut huge = png.clone();
        huge[16..20].copy_from_slice(&100_000_u32.to_be_bytes());
        assert!(!fits(&huge));
        assert!(!fits(&png[..20]));
        assert!(!fits(b"not a picture at all, whatever"));
    }
}
