use std::{net::TcpListener, process::ExitCode};

use sharedesktop_host::{LISTEN_ADDR, Options, Pattern, screen_capture, serve};
use sharedesktop_video::{Content, FrameSource, SourceError, check_size};

const USAGE: &str = "Uso: sharedesktop-host [OPCIÓN]
  --resolucion ANCHOxALTO  patrón de prueba de ese tamaño (1280x720 si no se indica)
  --pantalla N             envía la pantalla N
  --listar-pantallas       muestra las pantallas y termina";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Pattern { width: usize, height: usize },
    Screen(u32),
    List,
}

fn main() -> ExitCode {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let command = match parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let opened = match command {
        Command::List => list_screens().map(|()| None),
        Command::Pattern { width, height } => open_pattern(width, height).map(Some),
        Command::Screen(number) => screen_capture()
            .and_then(|mut capture| capture.open(Some(number)))
            .map(Some),
    };
    let mut source = match opened {
        Ok(Some(source)) => source,
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("No se pudo empezar: {error}");
            return ExitCode::FAILURE;
        }
    };
    let listener = match TcpListener::bind(LISTEN_ADDR) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("No se pudo escuchar en {LISTEN_ADDR}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut options = Options::default();
    if matches!(command, Command::Screen(_)) {
        options.content = Content::Screen;
        println!(
            "Aviso: cualquier programa de este equipo puede ver la pantalla mientras el host esté abierto."
        );
    }
    let (width, height) = source.size();
    println!("Esperando un receptor en {LISTEN_ADDR}, video de {width}x{height}");
    match serve(&listener, source.as_mut(), &options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("El host se detuvo: {error}");
            ExitCode::FAILURE
        }
    }
}

fn open_pattern(width: usize, height: usize) -> Result<Box<dyn FrameSource>, SourceError> {
    Ok(Box::new(Pattern::new(width, height)?))
}

fn list_screens() -> Result<(), SourceError> {
    let Some(screens) = screen_capture()?.screens()? else {
        println!("En este sistema la pantalla se elige al empezar a compartir.");
        return Ok(());
    };
    if screens.is_empty() {
        println!("No hay pantallas conectadas.");
    }
    for screen in screens {
        let ((width, height), (x, y)) = (screen.size, screen.position);
        println!(
            "{}: {} | {width}x{height} | posición {x},{y}",
            screen.number, screen.name
        );
    }
    Ok(())
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut command = None;
    while let Some(flag) = args.next() {
        let new = match flag.as_str() {
            "--listar-pantallas" => Command::List,
            "--pantalla" => args
                .next()
                .and_then(|value| value.parse().ok())
                .map(Command::Screen)
                .ok_or("--pantalla necesita un número; mira --listar-pantallas")?,
            "--resolucion" => parse_size(&args.next().unwrap_or_default())?,
            _ => return Err(format!("Opción desconocida: {flag}")),
        };
        if command.replace(new).is_some() {
            return Err("Usa una sola opción".into());
        }
    }
    Ok(command.unwrap_or(Command::Pattern {
        width: 1280,
        height: 720,
    }))
}

fn parse_size(value: &str) -> Result<Command, String> {
    let (width, height) = value
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .ok_or("--resolucion necesita un valor como 1920x1080")?;
    check_size(width, height)
        .map_err(|error| format!("{error}. Usa medidas pares, de 64x64 a 3840x2160"))?;
    Ok(Command::Pattern { width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(ToString::to_string))
    }

    #[test]
    fn opciones() {
        assert_eq!(
            parse(&[]),
            Ok(Command::Pattern {
                width: 1280,
                height: 720
            })
        );
        assert_eq!(
            parse(&["--resolucion", "1920x1080"]),
            Ok(Command::Pattern {
                width: 1920,
                height: 1080
            })
        );
        assert_eq!(parse(&["--pantalla", "2"]), Ok(Command::Screen(2)));
        assert_eq!(parse(&["--listar-pantallas"]), Ok(Command::List));
        for bad in [
            &["--otra"][..],
            &["--resolucion"],
            &["--resolucion", "1920"],
            &["--resolucion", "1921x1080"],
            &["--resolucion", "99999x1080"],
            &["--resolucion", "8000x4000"],
            &["--resolucion", "0x0"],
            &["--pantalla"],
            &["--pantalla", "-1"],
            &["--pantalla", "1", "--resolucion", "1920x1080"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
