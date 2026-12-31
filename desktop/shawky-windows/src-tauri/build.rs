fn main() {
    // Listing the commands makes them refused everywhere except where a capability allows them:
    // only our own two windows (capabilities/), never the site.
    let commands = tauri_build::AppManifest::new().commands(&["load_settings", "save_settings", "update_state", "update_answer"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands)).expect("failed to run tauri-build");
}
