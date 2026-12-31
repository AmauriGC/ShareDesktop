use tauri_build::{AppManifest, Attributes};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Con la lista, cada orden necesita permiso en `capabilities`.
    let manifest = AppManifest::new().commands(&["conectar", "pedir", "foto", "licencias"]);
    Ok(tauri_build::try_build(
        Attributes::new().app_manifest(manifest),
    )?)
}
