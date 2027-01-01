//! Comprueba qué entrega el portal de pantalla en este equipo.
//!
//! `cargo run -p sharedesktop-platform-linux --example ver_portal`
//! `cargo run --release -p sharedesktop-platform-linux --example ver_portal -- fluidez`
//!
//! Abre el diálogo de permiso del sistema y cuenta los cuadros y las posiciones del cursor.
//! `fluidez` muestra una animación y compara cuántas imágenes llegan con cada límite.
//! No lee los píxeles, no guarda nada, no usa la red y se cierra sola.

#[cfg(target_os = "linux")]
#[path = "ver_portal/animation.rs"]
mod animation;
#[cfg(target_os = "linux")]
#[path = "ver_portal/run.rs"]
mod run;
#[cfg(target_os = "linux")]
#[path = "ver_portal/stream.rs"]
mod stream;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    run::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    println!("Solo funciona en Linux.");
}
