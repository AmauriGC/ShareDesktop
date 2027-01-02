use std::{error::Error, net::SocketAddr, process::ExitCode, time::Duration};

use sharedesktop_control::{Controls, Event, Reporter, Role};
use sharedesktop_receiver::{LOCAL_HOST, Options, pair, run, run_windowed};
use sharedesktop_security::{Code, Store, computer_name, data_dir};
use sharedesktop_transport::parse_address;

const MAX_SECONDS: u64 = 86_400;
const USAGE: &str = "Uso: sharedesktop-receiver [OPCIONES]
  --conectar DIRECCIÓN  host de la red local (este mismo equipo si no se indica)
  --emparejar           pide el código que muestra el host y termina
  --segundos N          se despide al cumplirse el tiempo
  --pantalla-completa   el video ocupa toda la pantalla; se cambia con F11
  --control             lo maneja otro programa: eventos y órdenes en JSON
  --sin-ventana         recibe y mide sin mostrar el video
  --medida ANCHOxALTO   dice que la pantalla de este equipo mide eso; para pruebas
  --listar-equipos      muestra los equipos emparejados y termina
  --olvidar HUELLA      olvida un equipo y termina";

#[derive(Debug, PartialEq)]
struct Args {
    action: Action,
    host: SocketAddr,
    duration: Option<Duration>,
    headless: bool,
    fullscreen: bool,
    screen: Option<(u16, u16)>,
    control: bool,
}

#[derive(Debug, PartialEq)]
enum Action {
    Show,
    Pair,
    ListPeers,
    Forget(String),
}

fn main() -> ExitCode {
    // Se mira antes que nada: hasta un error en las opciones debe salir como evento.
    let reporter = if std::env::args().skip(1).any(|arg| arg == "--control") {
        Reporter::Control
    } else {
        Reporter::Console
    };
    reporter.console(&format!(
        "{} {}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    ));
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            if reporter.is_control() {
                fail(&reporter, &message);
            } else {
                eprintln!("{message}\n{USAGE}");
            }
            return ExitCode::from(2);
        }
    };
    match execute(&args, &reporter) {
        Ok(motivo) => {
            reporter.event(Event::End { motivo });
            ExitCode::SUCCESS
        }
        Err(error) => {
            if reporter.is_control() {
                fail(&reporter, &error.to_string());
            } else {
                eprintln!("El receptor se detuvo: {error}");
            }
            ExitCode::FAILURE
        }
    }
}

fn fail(reporter: &Reporter, message: &str) {
    reporter.event(Event::Error {
        mensaje: message.into(),
    });
    reporter.event(Event::End {
        motivo: "error".into(),
    });
}

/// Devuelve por qué terminó.
fn execute(args: &Args, reporter: &Reporter) -> Result<String, Box<dyn Error>> {
    let controls = if args.control {
        Controls::from_stdin(reporter)?
    } else {
        Controls::default()
    };
    let store = Store::open(data_dir()?)?;
    match &args.action {
        Action::ListPeers => println!("{}", store.describe_peers()?),
        Action::Forget(fingerprint) => {
            let peer = store.forget(fingerprint)?;
            println!("Olvidado: {:?}", peer.name);
        }
        Action::Pair => {
            let code = if args.control {
                match wait_code(reporter, &controls)? {
                    Some(code) => code,
                    None => return Ok("se canceló el emparejamiento".into()),
                }
            } else {
                ask_code()?
            };
            let name = pair(args.host, &store, &code, &computer_name())?;
            reporter.console(&format!(
                "Emparejado con {name:?}. Ya puedes conectarte sin --emparejar"
            ));
            reporter.event(Event::Paired { nombre: name });
        }
        Action::Show => {
            reporter.console(&format!("Conectando con {}", args.host));
            reporter.event(Event::Ready {
                papel: Role::Receiver,
                direccion: args.host.to_string(),
                ancho: None,
                alto: None,
            });
            let options = Options {
                duration: args.duration,
                fullscreen: args.fullscreen,
                screen: args.screen,
                reporter: reporter.clone(),
                controls,
            };
            let summary = if args.headless {
                run(args.host, &store, &options)?
            } else {
                run_windowed(args.host, &store, &options)?
            };
            reporter.console(&summary.to_string());
            return Ok(summary.reason);
        }
    }
    Ok("terminó".into())
}

/// Lo escribe el usuario en la interfaz. `None` si pidieron parar.
fn wait_code(reporter: &Reporter, controls: &Controls) -> Result<Option<Code>, Box<dyn Error>> {
    for _ in 0..3 {
        reporter.event(Event::CodeNeeded);
        let Some(code) = controls.wait_code() else {
            return Ok(None);
        };
        match Code::parse(code.reveal()) {
            Ok(code) => return Ok(Some(code)),
            Err(error) => reporter.warn(&error.to_string()),
        }
    }
    Err("no se escribió ningún código válido".into())
}

/// Se escribe por teclado: como opción quedaría en el historial de la terminal.
fn ask_code() -> Result<Code, Box<dyn Error>> {
    for _ in 0..3 {
        println!("Escribe el código de 6 dígitos que muestra el host:");
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line)? == 0 {
            break;
        }
        match Code::parse(&line) {
            Ok(code) => return Ok(code),
            Err(error) => eprintln!("{error}"),
        }
    }
    Err("no se escribió ningún código válido".into())
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args {
        action: Action::Show,
        host: LOCAL_HOST,
        duration: None,
        headless: false,
        fullscreen: false,
        screen: None,
        control: false,
    };
    while let Some(flag) = args.next() {
        let action = match flag.as_str() {
            "--sin-ventana" => {
                parsed.headless = true;
                continue;
            }
            "--pantalla-completa" => {
                parsed.fullscreen = true;
                continue;
            }
            "--control" => {
                parsed.control = true;
                continue;
            }
            "--conectar" => {
                let address = args.next().ok_or("--conectar necesita una dirección")?;
                parsed.host = parse_address(&address)?;
                continue;
            }
            "--medida" => {
                let size = args.next().and_then(|value| {
                    let (width, height) = value.split_once('x')?;
                    Some((width.parse().ok()?, height.parse().ok()?))
                });
                parsed.screen = Some(size.ok_or("--medida necesita un valor como 1920x1080")?);
                continue;
            }
            "--segundos" => {
                let seconds = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .filter(|seconds| (1..=MAX_SECONDS).contains(seconds))
                    .ok_or(format!(
                        "--segundos necesita un número de 1 a {MAX_SECONDS}"
                    ))?;
                parsed.duration = Some(Duration::from_secs(seconds));
                continue;
            }
            "--emparejar" => Action::Pair,
            "--listar-equipos" => Action::ListPeers,
            "--olvidar" => {
                let help = "--olvidar necesita una huella; mira --listar-equipos";
                Action::Forget(args.next().ok_or(help)?)
            }
            _ => return Err(format!("Opción desconocida: {flag}")),
        };
        if parsed.action != Action::Show {
            return Err("Usa solo una: --emparejar, --listar-equipos u --olvidar".into());
        }
        parsed.action = action;
    }
    if parsed.control && matches!(parsed.action, Action::ListPeers | Action::Forget(_)) {
        return Err("--control solo sirve para ver una pantalla o emparejarse".into());
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        parse_args(args.iter().map(ToString::to_string))
    }

    #[test]
    fn argumentos() {
        let default = parse(&[]).unwrap();
        assert!(default.host.ip().is_loopback());
        assert_eq!(default.action, Action::Show);
        assert_eq!(
            parse(&[
                "--segundos",
                "60",
                "--sin-ventana",
                "--medida",
                "1280x800",
                "--conectar",
                "192.168.0.10"
            ]),
            Ok(Args {
                action: Action::Show,
                host: "192.168.0.10:7420".parse().unwrap(),
                duration: Some(Duration::from_secs(60)),
                headless: true,
                fullscreen: false,
                screen: Some((1280, 800)),
                control: false
            })
        );
        let controlled = parse(&["--control", "--pantalla-completa"]).unwrap();
        assert!(controlled.control && controlled.fullscreen);
        let pairing = parse(&["--conectar", "10.0.0.2:9000", "--emparejar"]).unwrap();
        assert_eq!(pairing.action, Action::Pair);
        assert_eq!(pairing.host.port(), 9000);
        for bad in [
            &["--otra"][..],
            &["--segundos"],
            &["--segundos", "0"],
            &["--segundos", "x"],
            &["--segundos", "5", "6"],
            &["--conectar"],
            &["--medida"],
            &["--medida", "1280"],
            &["--medida", "99999x1"],
            &["--conectar", "8.8.8.8"],
            &["--olvidar"],
            &["--control", "--listar-equipos"],
            &["--emparejar", "--listar-equipos"],
            // El código nunca se acepta como argumento.
            &["--emparejar", "123456"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
