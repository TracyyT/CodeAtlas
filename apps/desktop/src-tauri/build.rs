fn main() {
    // Listing the commands makes each one subject to the capability file.
    const COMMANDS: &[&str] = &[
        "request",
        "cancel",
        "pick_folder",
        "sample_path",
        "reveal",
        "open_in_editor",
    ];
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        println!("cargo::error={error:#}");
    }
}
