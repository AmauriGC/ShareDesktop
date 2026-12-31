use std::{net::TcpListener, process::ExitCode};

use sharedesktop_host::{LISTEN_ADDR, Options, serve};
use sharedesktop_video::check_size;

fn main() -> ExitCode {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\nUso: sharedesktop-host [--resolucion ANCHOxALTO]");
            return ExitCode::from(2);
        }
    };
    let listener = match TcpListener::bind(LISTEN_ADDR) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("No se pudo escuchar en {LISTEN_ADDR}: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "Esperando un receptor en {LISTEN_ADDR}, video de {}x{}",
        options.width, options.height
    );
    match serve(&listener, &options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("El host se detuvo: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    while let Some(flag) = args.next() {
        if flag != "--resolucion" {
            return Err(format!("Opción desconocida: {flag}"));
        }
        let value = args.next().unwrap_or_default();
        (options.width, options.height) = value
            .split_once('x')
            .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
            .ok_or("--resolucion necesita un valor como 1920x1080")?;
        check_size(options.width.into(), options.height.into())
            .map_err(|error| format!("{error}. Usa medidas pares, de 64x64 a 3840x2160"))?;
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<(u16, u16), String> {
        parse_args(args.iter().map(ToString::to_string))
            .map(|options| (options.width, options.height))
    }

    #[test]
    fn resolucion() {
        assert_eq!(parse(&[]), Ok((1280, 720)));
        assert_eq!(parse(&["--resolucion", "1920x1080"]), Ok((1920, 1080)));
        for bad in [
            &["--otra"][..],
            &["--resolucion"],
            &["--resolucion", "1920"],
            &["--resolucion", "1921x1080"],
            &["--resolucion", "99999x1080"],
            &["--resolucion", "8000x4000"],
            &["--resolucion", "0x0"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
