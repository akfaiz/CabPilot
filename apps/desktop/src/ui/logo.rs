//! The CabPilot mark from the brand kit, shown in the sidebar.

use std::sync::{Arc, OnceLock};

use gpui_kit::{Image, ImageFormat, IntoElement, Styled as _, img, px};

const MARK: &[u8] = include_bytes!("../../assets/icons/app-128.png");

/// The mark `points` to a side.
pub fn logo(points: f32) -> impl IntoElement {
    static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    let image = IMAGE
        .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Png, MARK.to_vec())))
        .clone();
    img(image).size(px(points)).flex_none()
}
