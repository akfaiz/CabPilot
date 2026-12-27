//! Colours, spacing and sizes in one place, so screens never hard-code them. The colours are the brand kit's:
//! Cab Navy and Ice White for the surfaces, Navigation Teal for what is live and for the main action (the darker
//! teal where it carries words on a light page).

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, Window, rgb};

use crate::settings::ThemePreference;

pub const SPACING: f32 = 12.0;
pub const SPACING_SMALL: f32 = 6.0;
pub const SPACING_LARGE: f32 = 24.0;
pub const PAGE_PADDING: f32 = 24.0;
pub const SIDEBAR_WIDTH: f32 = 208.0;
pub const TITLE_SIZE: f32 = 20.0;
pub const SECTION_TITLE_SIZE: f32 = 16.0;
pub const BODY_TEXT: f32 = 14.0;
/// How round a card is.
pub const CARD_RADIUS: f32 = 12.0;
pub const CARD_PADDING: f32 = 16.0;
/// How round a button in the sidebar and a choice in a row of choices are.
pub const CONTROL_RADIUS: f32 = 8.0;
/// The narrowest and widest a settings row's words go.
pub const CONTENT_WIDTH: f32 = 680.0;

/// The colours of one theme as 0xRRGGBB.
#[derive(Debug)]
pub struct Palette {
    pub background: u32,
    pub sidebar: u32,
    pub card: u32,
    /// The groove a row of choices sits in.
    pub track: u32,
    pub switch_off: u32,
    pub border: u32,
    pub button: u32,
    pub button_hover: u32,
    pub button_active: u32,
    pub text: u32,
    /// Text that explains rather than says.
    pub quiet: u32,
    /// Behind what is chosen or under the pointer.
    pub soft: u32,
    /// Words on `soft`.
    pub soft_text: u32,
    /// The main button's fill, under the pointer and pressed, and the words on it.
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_active: u32,
    pub on_accent: u32,
    /// Something running: the game is talking to the app.
    pub live: u32,
    /// A failure (as words).
    pub danger: u32,
}

pub const LIGHT: Palette = Palette {
    background: 0xf5fbff, // Ice White
    sidebar: 0xffffff,
    card: 0xffffff,
    track: 0xe3eef5,
    switch_off: 0x6a8191,
    border: 0xd3e2ec,
    button: 0xffffff,
    button_hover: 0xeaf4fa,
    button_active: 0xdbeaf3,
    text: 0x142d3c, // Ink
    quiet: 0x4f6573,
    soft: 0xd6f4ef,
    soft_text: 0x055f57,
    accent: 0x087d73, // the teal that is readable on light
    accent_hover: 0x066a61,
    accent_active: 0x055850,
    on_accent: 0xffffff,
    live: 0x087d73,
    danger: 0xb42318,
};

pub const DARK: Palette = Palette {
    background: 0x0d1c2a,
    sidebar: 0x112536, // Cab Navy
    card: 0x15304a,
    track: 0x0d1c2a,
    switch_off: 0x6b8799,
    border: 0x264660,
    button: 0x1b3a55,
    button_hover: 0x234964,
    button_active: 0x2b5775,
    text: 0xf5fbff, // Ice White
    quiet: 0xa9bdca,
    soft: 0x14484c,
    soft_text: 0x6ff0dc,
    accent: 0x32ddc3, // Navigation Teal
    accent_hover: 0x5ae8d2,
    accent_active: 0x22c4ab,
    on_accent: 0x112536,
    live: 0x32ddc3,
    danger: 0xff9a8f,
};

/// The fill of a button that removes. White words are readable on all three.
pub const DANGER_FILL: u32 = 0xb83b39;
pub const DANGER_FILL_HOVER: u32 = 0xa63331;
pub const DANGER_FILL_ACTIVE: u32 = 0x932b2a;

pub fn colour(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// Whether the theme in use is the dark one.
pub fn is_dark(cx: &App) -> bool {
    cx.theme().is_dark()
}

/// The palette of the theme in use.
pub fn palette(cx: &App) -> &'static Palette {
    if cx.theme().is_dark() { &DARK } else { &LIGHT }
}

/// Paints the palette over the library's theme for the current light or dark mode. Call it again whenever the mode
/// changes (the library resets its colours then).
pub fn apply(cx: &mut App) {
    let colors = if Theme::global(cx).is_dark() {
        &DARK
    } else {
        &LIGHT
    };
    Theme::update(cx, |theme| {
        theme.background = colour(colors.background);
        theme.foreground = colour(colors.text);
        theme.popover = colour(colors.card);
        theme.popover_foreground = colour(colors.text);
        theme.border = colour(colors.border);
        theme.input = colour(colors.border);
        theme.ring = colour(colors.soft_text);
        theme.muted = colour(colors.background);
        theme.muted_foreground = colour(colors.quiet);
        theme.accent = colour(colors.soft);
        theme.accent_foreground = colour(colors.soft_text);
        theme.primary = colour(colors.accent);
        theme.primary_hover = colour(colors.accent_hover);
        theme.primary_active = colour(colors.accent_active);
        theme.primary_foreground = colour(colors.on_accent);
        theme.secondary = colour(colors.card);
        theme.secondary_foreground = colour(colors.text);
        // The library keeps separate colours for buttons, which do not follow the ones above.
        theme.button = colour(colors.button);
        theme.button_hover = colour(colors.button_hover);
        theme.button_active = colour(colors.button_active);
        theme.button_foreground = colour(colors.text);
        theme.button_primary = colour(colors.accent);
        theme.button_primary_hover = colour(colors.accent_hover);
        theme.button_primary_active = colour(colors.accent_active);
        theme.button_primary_foreground = colour(colors.on_accent);
        theme.button_danger = colour(DANGER_FILL);
        theme.button_danger_hover = colour(DANGER_FILL_HOVER);
        theme.button_danger_active = colour(DANGER_FILL_ACTIVE);
        theme.button_danger_foreground = colour(0xffffff);
        theme.danger = colour(DANGER_FILL);
        theme.progress_bar = colour(colors.accent);
        // The bar is painted from here, not from the colour above.
        theme.tokens.progress_bar = colour(colors.accent).into();
        theme.danger_foreground = colour(0xffffff);
        theme.success = colour(colors.live);
        theme.sidebar = colour(colors.sidebar);
        theme.sidebar_foreground = colour(colors.text);
        theme.sidebar_border = colour(colors.border);
        theme.secondary_active = colour(colors.soft);
        theme.switch = colour(colors.switch_off);
        theme.switch_thumb = colour(0xffffff);
        theme.sidebar_accent = colour(colors.soft);
        theme.sidebar_accent_foreground = colour(colors.soft_text);
    });
}

/// The preference in force, kept so that a change of the system's setting can tell whether it matters.
struct Chosen(ThemePreference);

impl Global for Chosen {}

/// Paints the app in the colours `preference` asks for, now and in every open window. `window` is the one to ask
/// for the system's setting, if there is one at hand.
pub fn set(preference: ThemePreference, mut window: Option<&mut Window>, cx: &mut App) {
    cx.set_global(Chosen(preference));
    match preference {
        ThemePreference::System => Theme::sync_system_appearance(window.as_deref_mut(), cx),
        ThemePreference::Light => Theme::change(ThemeMode::Light, window.as_deref_mut(), cx),
        ThemePreference::Dark => Theme::change(ThemeMode::Dark, window.as_deref_mut(), cx),
    }
    apply(cx);
    // The title bar is the system's, so it is told too.
    if let Some(window) = window {
        super::title_bar::follow(window, is_dark(cx));
    }
}

/// The system's light or dark setting changed. It only matters while the preference is to follow it.
pub fn system_changed(window: &mut Window, cx: &mut App) {
    if !matches!(
        cx.try_global::<Chosen>(),
        Some(Chosen(ThemePreference::Light | ThemePreference::Dark))
    ) {
        set(ThemePreference::System, Some(window), cx);
    }
}

/// The WCAG contrast of two colours: from 1 (the same) to 21 (black on white).
pub fn contrast(a: u32, b: u32) -> f64 {
    let luminance = |c: u32| {
        let channel = |shift: u32| {
            let v = f64::from((c >> shift) & 0xff) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_colour_is_readable_on_what_is_behind_it() {
        for (theme, c) in [("light", &LIGHT), ("dark", &DARK)] {
            for fill in [c.background, c.sidebar, c.card] {
                for (name, text) in [
                    ("text", c.text),
                    ("quiet", c.quiet),
                    ("live", c.live),
                    ("danger", c.danger),
                    ("soft_text", c.soft_text),
                ] {
                    let ratio = contrast(text, fill);
                    assert!(ratio >= 4.5, "{theme} {name} on {fill:06x}: {ratio:.2}");
                }
            }
            let ratio = contrast(c.soft_text, c.soft);
            assert!(ratio >= 4.5, "{theme} soft_text on soft: {ratio:.2}");
            let ratio = contrast(c.text, c.soft);
            assert!(ratio >= 4.5, "{theme} text on soft: {ratio:.2}");
            let ratio = contrast(c.quiet, c.track);
            assert!(ratio >= 4.5, "{theme} quiet on track: {ratio:.2}");
            for fill in [c.button, c.button_hover, c.button_active] {
                let ratio = contrast(c.text, fill);
                assert!(
                    ratio >= 4.5,
                    "{theme} text on button {fill:06x}: {ratio:.2}"
                );
            }
            for fill in [c.accent, c.accent_hover, c.accent_active] {
                let ratio = contrast(c.on_accent, fill);
                assert!(
                    ratio >= 4.5,
                    "{theme} words on accent {fill:06x}: {ratio:.2}"
                );
            }
            let ratio = contrast(c.switch_off, c.card);
            assert!(ratio >= 3.0, "{theme} off switch on card: {ratio:.2}");
        }
        for fill in [DANGER_FILL, DANGER_FILL_HOVER, DANGER_FILL_ACTIVE] {
            let ratio = contrast(0xffffff, fill);
            assert!(ratio >= 4.5, "white on {fill:06x}: {ratio:.2}");
        }
    }
}
