use std::{error::Error, net::SocketAddr, process::ExitCode, time::Duration};

use sharedesktop_receiver::{LOCAL_HOST, Options, pair, run, run_windowed};
use sharedesktop_security::{Code, Store, computer_name, data_dir};
use sharedesktop_transport::parse_address;

const MAX_SECONDS: u64 = 86_400;
const USAGE: &str = "Uso: sharedesktop-receiver [OPCIONES]
  --conectar DIRECCIÓN  host de la red local (este mismo equipo si no se indica)
  --emparejar           pide el código que muestra el host y termina
  --segundos N          se despide al cumplirse el tiempo
  --sin-ventana         recibe y mide sin mostrar el video
  --listar-equipos      muestra los equipos emparejados y termina
  --olvidar HUELLA      olvida un equipo y termina";

#[derive(Debug, PartialEq)]
struct Args {
    action: Action,
    host: SocketAddr,
    duration: Option<Duration>,
    headless: bool,
}

#[derive(Debug, PartialEq)]
enum Action {
    Show,
    Pair,
    ListPeers,
    Forget(String),
}

fn main() -> ExitCode {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match execute(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("El receptor se detuvo: {error}");
            ExitCode::FAILURE
        }
    }
}

fn execute(args: &Args) -> Result<(), Box<dyn Error>> {
    let store = Store::open(data_dir()?)?;
    match &args.action {
        Action::ListPeers => println!("{}", store.describe_peers()?),
        Action::Forget(fingerprint) => {
            let peer = store.forget(fingerprint)?;
            println!("Olvidado: {:?}", peer.name);
        }
        Action::Pair => {
            let code = ask_code()?;
            let name = pair(args.host, &store, &code, &computer_name())?;
            println!("Emparejado con {name:?}. Ya puedes conectarte sin --emparejar");
        }
        Action::Show => {
            println!("Conectando con {}", args.host);
            let options = Options {
                duration: args.duration,
            };
            let summary = if args.headless {
                run(args.host, &store, &options)?
            } else {
                run_windowed(args.host, &store, &options)?
            };
            println!("{summary}");
        }
    }
    Ok(())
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
    };
    while let Some(flag) = args.next() {
        let action = match flag.as_str() {
            "--sin-ventana" => {
                parsed.headless = true;
                continue;
            }
            "--conectar" => {
                let address = args.next().ok_or("--conectar necesita una dirección")?;
                parsed.host = parse_address(&address)?;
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
                "--conectar",
                "192.168.0.10"
            ]),
            Ok(Args {
                action: Action::Show,
                host: "192.168.0.10:7420".parse().unwrap(),
                duration: Some(Duration::from_secs(60)),
                headless: true
            })
        );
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
            &["--conectar", "8.8.8.8"],
            &["--olvidar"],
            &["--emparejar", "--listar-equipos"],
            // El código nunca se acepta como argumento.
            &["--emparejar", "123456"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
