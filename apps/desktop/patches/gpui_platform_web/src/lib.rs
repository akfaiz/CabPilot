//! Empty on purpose: see `Cargo.toml` beside this folder.
#[cfg(target_family = "wasm")]
compile_error!("CabPilot has no browser build: this crate stands in for GPUI's web platform");
