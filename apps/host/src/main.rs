use std::{net::TcpListener, process::ExitCode};

use sharedesktop_host::{LISTEN_ADDR, Options, serve};

fn main() -> ExitCode {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let listener = match TcpListener::bind(LISTEN_ADDR) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("No se pudo escuchar en {LISTEN_ADDR}: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("Esperando un receptor en {LISTEN_ADDR}");
    match serve(&listener, &Options::default()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("El host se detuvo: {error}");
            ExitCode::FAILURE
        }
    }
}
