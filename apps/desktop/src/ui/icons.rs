//! Icons that are not in GPUI Kit's default set: small line drawings embedded in the program (see `assets/ui/README.md`).

use gpui_kit::component::Icon;

use crate::shell::Page;

/// The icon of a page's entry in the sidebar.
pub fn of(page: Page) -> Icon {
    let svg: &'static [u8] = match page {
        Page::Overview => include_bytes!("../../assets/ui/layout-dashboard.svg"),
        Page::Maps => include_bytes!("../../assets/ui/map.svg"),
        Page::Devices => include_bytes!("../../assets/ui/smartphone.svg"),
        Page::Settings => include_bytes!("../../assets/ui/settings.svg"),
    };
    Icon::default().data(svg)
}

/// Make the window fill the screen.
pub fn expand() -> Icon {
    Icon::default().data(include_bytes!("../../assets/ui/expand.svg"))
}

/// Leave the full screen.
pub fn shrink() -> Icon {
    Icon::default().data(include_bytes!("../../assets/ui/shrink.svg"))
}

/// The icon of the Quit button.
pub fn quit() -> Icon {
    Icon::default().data(include_bytes!("../../assets/ui/power.svg"))
}
