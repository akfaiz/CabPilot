//! Gives `cabpilot.exe` its icon (Explorer, the taskbar, the installer) from the brand kit.

fn main() {
    println!("cargo:rerun-if-changed=assets/cabpilot.rc");
    println!("cargo:rerun-if-changed=assets/cabpilot.ico");
    println!("cargo:rerun-if-changed=locales");
    #[cfg(windows)]
    embed_resource::compile("assets/cabpilot.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("could not embed the application icon");
}
