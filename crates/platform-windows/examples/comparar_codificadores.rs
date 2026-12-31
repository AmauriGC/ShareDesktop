//! Compara OpenH264 con la GPU usando las mismas imágenes, generadas en memoria.
//!
//! `cargo run --release -p sharedesktop-platform-windows --example comparar_codificadores`
//!
//! No captura la pantalla ni guarda nada: dibuja texto con Windows en una imagen que
//! nunca se muestra, y solo imprime números.

#[cfg(windows)]
#[path = "comparar_codificadores/run.rs"]
mod run;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    run::main()
}

#[cfg(not(windows))]
fn main() {
    println!("Solo funciona en Windows.");
}
