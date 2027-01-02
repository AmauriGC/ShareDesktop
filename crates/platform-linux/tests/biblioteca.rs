//! Comprueba que PipeWire compila y se enlaza, también con la versión de Ubuntu 24.04.
#![cfg(target_os = "linux")]

use pipewire::main_loop::MainLoopRc;

#[test]
fn pipewire_se_enlaza_y_crea_un_bucle() {
    pipewire::init();
    MainLoopRc::new(None).expect("PipeWire no creó el bucle");
}
