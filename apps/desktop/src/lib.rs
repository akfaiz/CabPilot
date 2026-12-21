//! CabPilot desktop manager views. The binary in `main.rs` is only the
//! composition root; views live here so UI integration tests can import them.

rust_i18n::i18n!("locales", fallback = "en");

pub mod features;
pub mod i18n;
pub mod model;
pub mod platform;
pub mod qr;
pub mod settings;
pub mod shell;
pub mod time_text;
pub mod ui;
