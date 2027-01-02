use std::{error::Error, net::TcpListener, process::ExitCode};

use sharedesktop_control::{Controls, Event, PairingCode, Reporter, Role};
use sharedesktop_host::{
    Codec, DEFAULT_IN_FLIGHT, Memory, Options, Pattern, Reach, choose_address, hz_help,
    is_valid_hz, is_valid_mbps, local_network, mbps_help, pair, screen_capture, serve,
};
use sharedesktop_security::{ATTEMPTS, CODE_LIFETIME, Capture, Store, computer_name, data_dir};
use sharedesktop_transport::{PairingError, parse_address};
use sharedesktop_video::{Content, FrameSource, SourceError, Wanted, check_size};

const USAGE: &str = "Uso: sharedesktop-host [OPCIONES]
  --resolucion ANCHOxALTO  patrón de prueba de ese tamaño (1280x720 si no se indica)
  --pantalla N             envía la pantalla N; en Linux, `elegir`, que se marca en el
                           diálogo del sistema, o `nueva`, que se añade al escritorio
                           del tamaño de la del receptor
  --recordar-permiso       con `--pantalla elegir` o `nueva`, no volver a preguntar
  --red [DIRECCIÓN]        escucha en la red local, no solo en este equipo
  --emparejar              muestra un código para un equipo nuevo; con --pantalla o
                           --resolucion, comparte al terminar
  --codificador CUÁL       auto (la GPU si funciona), gpu o cpu; auto si no se indica
  --en-vuelo N             cuadros sin confirmar antes de omitir, de 1 a 60; para medir
  --mbps N                 Mbps que se intentan no superar, de 5 a 60
  --hz N                   30 o 60 cuadros por segundo
  --control                lo maneja otro programa: eventos y órdenes en JSON
  --diagnostico            muestra los mensajes internos del códec
  --listar-pantallas       muestra las pantallas y termina
  --listar-equipos         muestra los equipos emparejados y termina
  --olvidar HUELLA         olvida un equipo y termina";

const MAX_IN_FLIGHT: usize = 60;

const DEFAULT_SOURCE: Source = Source::Pattern {
    width: 1280,
    height: 720,
};

#[derive(Debug, PartialEq)]
enum Command {
    Share {
        /// Sin valor solo se empareja.
        source: Option<Source>,
        reach: Reach,
        pair: bool,
        in_flight: usize,
        diagnostics: bool,
        mbps: Option<u32>,
        hz: Option<u32>,
        control: bool,
        codec: Codec,
        remember: bool,
    },
    ListScreens,
    ListPeers,
    Forget(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Pattern {
        width: usize,
        height: usize,
    },
    Screen(u32),
    /// La marca la persona en el diálogo del sistema.
    Chosen,
    /// Una pantalla que no existía. También pide permiso.
    New,
}

impl Source {
    /// Lo que se abre en el sistema, si este pide permiso, y con qué permiso guardado.
    fn asked(self) -> Option<(Wanted, Capture)> {
        match self {
            Self::Chosen => Some((Wanted::Chosen, Capture::Copy)),
            Self::New => Some((Wanted::New, Capture::NewScreen)),
            Self::Pattern { .. } | Self::Screen(_) => None,
        }
    }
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
    let command = match parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            if reporter.is_control() {
                fail(&reporter, &message);
            } else {
                eprintln!("{message}\n{USAGE}");
            }
            return ExitCode::from(2);
        }
    };
    match execute(command, &reporter) {
        Ok(()) => {
            reporter.event(Event::End {
                motivo: "terminó".into(),
            });
            ExitCode::SUCCESS
        }
        Err(error) => {
            if reporter.is_control() {
                fail(&reporter, &error.to_string());
            } else {
                eprintln!("El host se detuvo: {error}");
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

fn execute(command: Command, reporter: &Reporter) -> Result<(), Box<dyn Error>> {
    if command == Command::ListScreens {
        return Ok(list_screens()?);
    }
    let store = Store::open(data_dir()?)?;
    match command {
        Command::ListScreens => Ok(()),
        Command::ListPeers => {
            println!("{}", store.describe_peers()?);
            Ok(())
        }
        Command::Forget(fingerprint) => {
            let peer = store.forget(&fingerprint)?;
            println!(
                "Olvidado: {:?}. Si está viendo la pantalla, dejará de verla en unos segundos",
                peer.name
            );
            Ok(())
        }
        Command::Share {
            source,
            reach,
            pair,
            in_flight,
            diagnostics,
            mbps,
            hz,
            control,
            codec,
            remember,
        } => {
            let controls = if control {
                Controls::from_stdin(reporter)?
            } else {
                Controls::default()
            };
            let options = Options {
                max_in_flight: in_flight,
                diagnostics,
                mbps,
                hz,
                reporter: reporter.clone(),
                controls,
                codec,
                ..Options::default()
            };
            share(&store, source, reach, pair, remember, options)
        }
    }
}

fn share(
    store: &Store,
    source: Option<Source>,
    reach: Reach,
    pair_first: bool,
    remember: bool,
    mut options: Options,
) -> Result<(), Box<dyn Error>> {
    let listen = choose_address(reach, &*local_network())?;
    let addr = listen.addr;
    let reporter = options.reporter.clone();
    let listener = TcpListener::bind(addr)
        .map_err(|error| format!("no se pudo escuchar en {addr}: {error}"))?;
    for note in &listen.notes {
        reporter.say(note);
    }
    let on_this_computer = addr.ip().is_loopback();
    let connect = if on_this_computer {
        String::new()
    } else {
        format!(" --conectar {addr}")
    };

    // El permiso se pide al empezar, no cuando alguien se conecta. La captura sigue
    // cerrada hasta que haya un receptor.
    let mut chosen = None;
    if let Some((wanted, what)) = source.and_then(Source::asked) {
        let memory = remember.then(|| Memory {
            store: store.clone(),
            reporter: reporter.clone(),
            what,
        });
        chosen = match screen_capture(memory)?.open(wanted) {
            // Cancelar es una respuesta, no un fallo.
            Err(error @ SourceError::Denied) => {
                reporter.say(&error.to_string());
                return Ok(());
            }
            opened => Some(opened?),
        };
    }

    // Nunca a la vez: mientras hay un código a la vista no se comparte nada.
    if pair_first {
        let paired = pair(&listener, store, &computer_name(), &options, |code| {
            // Es el único sitio por el que sale el código.
            reporter.event(Event::Code {
                codigo: PairingCode::new(code.reveal()),
                segundos: CODE_LIFETIME.as_secs(),
                intentos: ATTEMPTS,
                direccion: addr.to_string(),
            });
            reporter.console(&format!(
                "En el otro equipo ejecuta: sharedesktop-receiver{connect} --emparejar\n\n    \
                 Código: {}\n\nVale {} segundos y {ATTEMPTS} intentos",
                code.reveal(),
                CODE_LIFETIME.as_secs()
            ));
        });
        let name = match paired {
            Err(PairingError::Cancelled) => return Ok(()),
            paired => paired?,
        };
        reporter.console(&format!(
            "Emparejado con {name:?}. A partir de ahora puede ver esta pantalla"
        ));
        reporter.event(Event::Paired { nombre: name });
    }
    let Some(source) = source else {
        return Ok(());
    };
    if store.peers()?.iter().all(|peer| !peer.can_view_us) {
        reporter.console(
            "Aviso: todavía no hay equipos emparejados que puedan conectarse; usa --emparejar",
        );
    }

    let is_new_screen = source == Source::New;
    let mut source: Box<dyn FrameSource> = match source {
        Source::Pattern { width, height } => {
            Box::new(Pattern::new(width, height).map_err(SourceError::from)?)
        }
        Source::Screen(number) => {
            options.content = Content::Screen;
            screen_capture(None)?.open(Wanted::Screen(number))?
        }
        Source::Chosen | Source::New => {
            options.content = Content::Screen;
            chosen.ok_or("no se eligió ninguna pantalla")?
        }
    };
    let size = (!is_new_screen).then(|| source.size());
    let what = size.map_or_else(
        || "la pantalla nueva aparecerá cuando se conecte, del tamaño de la suya".into(),
        |(width, height)| format!("video de {width}x{height}"),
    );
    reporter.console(&format!("Esperando un receptor en {addr}, {what}"));
    reporter.event(Event::Ready {
        papel: Role::Host,
        direccion: addr.to_string(),
        ancho: size.and_then(|size| u32::try_from(size.0).ok()),
        alto: size.and_then(|size| u32::try_from(size.1).ok()),
    });
    if !on_this_computer {
        reporter.console(&format!(
            "En el otro equipo ejecuta: sharedesktop-receiver{connect}"
        ));
    }
    Ok(serve(&listener, store, source.as_mut(), &options)?)
}

fn list_screens() -> Result<(), SourceError> {
    let Some(screens) = screen_capture(None)?.screens()? else {
        println!("En este sistema la pantalla se elige al empezar, con --pantalla elegir o nueva.");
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

fn parse_args(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut args = args.peekable();
    let (mut source, mut reach, mut pair, mut alone) = (None, None, false, None);
    let (mut in_flight, mut diagnostics, mut codec) = (None, false, None);
    let (mut mbps, mut hz, mut control) = (None, None, false);
    let mut remember = false;
    let mut count = 0;
    while let Some(flag) = args.next() {
        count += 1;
        let repeated = match flag.as_str() {
            "--pantalla" => {
                let value = args.next().unwrap_or_default();
                let screen = match value.as_str() {
                    "elegir" => Source::Chosen,
                    "nueva" => Source::New,
                    number => Source::Screen(number.parse().map_err(
                        |_| "--pantalla necesita un número, `elegir` o `nueva`; mira --listar-pantallas",
                    )?),
                };
                source.replace(screen).is_some()
            }
            "--resolucion" => source
                .replace(parse_size(&args.next().unwrap_or_default())?)
                .is_some(),
            "--red" => {
                let value = match args.next_if(|value| !value.starts_with("--")) {
                    Some(address) => Reach::Address(parse_address(&address)?),
                    None => Reach::LocalNetwork,
                };
                reach.replace(value).is_some()
            }
            "--recordar-permiso" => std::mem::replace(&mut remember, true),
            "--emparejar" => std::mem::replace(&mut pair, true),
            "--en-vuelo" => {
                let limit = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .filter(|limit| (1..=MAX_IN_FLIGHT).contains(limit))
                    .ok_or(format!(
                        "--en-vuelo necesita un número de 1 a {MAX_IN_FLIGHT}"
                    ))?;
                in_flight.replace(limit).is_some()
            }
            "--mbps" => {
                let value = args.next().and_then(|value| value.parse().ok());
                let value = value
                    .filter(|&mbps| is_valid_mbps(mbps))
                    .ok_or_else(mbps_help)?;
                mbps.replace(value).is_some()
            }
            "--hz" => {
                let value = args.next().and_then(|value| value.parse().ok());
                let value = value.filter(|&hz| is_valid_hz(hz)).ok_or_else(hz_help)?;
                hz.replace(value).is_some()
            }
            "--control" => std::mem::replace(&mut control, true),
            "--codificador" => {
                let value = match args.next().as_deref() {
                    Some("auto") => Codec::Auto,
                    Some("gpu") => Codec::Gpu,
                    Some("cpu") => Codec::Cpu,
                    _ => return Err("--codificador necesita auto, gpu o cpu".into()),
                };
                codec.replace(value).is_some()
            }
            "--diagnostico" => std::mem::replace(&mut diagnostics, true),
            "--listar-pantallas" => alone.replace(Command::ListScreens).is_some(),
            "--listar-equipos" => alone.replace(Command::ListPeers).is_some(),
            "--olvidar" => {
                let help = "--olvidar necesita una huella; mira --listar-equipos";
                let fingerprint = args.next().ok_or(help)?;
                alone.replace(Command::Forget(fingerprint)).is_some()
            }
            _ => return Err(format!("Opción desconocida: {flag}")),
        };
        if repeated {
            return Err(format!(
                "{flag} no se puede combinar con otra igual o parecida"
            ));
        }
    }
    if remember && source.and_then(Source::asked).is_none() {
        return Err("--recordar-permiso solo va con --pantalla elegir o nueva".into());
    }
    match alone {
        Some(command) if count == 1 => Ok(command),
        Some(_) => Err("--listar-pantallas, --listar-equipos y --olvidar van solas".into()),
        None => Ok(Command::Share {
            source: source.or((!pair).then_some(DEFAULT_SOURCE)),
            reach: reach.unwrap_or(Reach::ThisComputer),
            pair,
            in_flight: in_flight.unwrap_or(DEFAULT_IN_FLIGHT),
            diagnostics,
            mbps,
            hz,
            control,
            codec: codec.unwrap_or(Codec::Auto),
            remember,
        }),
    }
}

fn parse_size(value: &str) -> Result<Source, String> {
    let (width, height) = value
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .ok_or("--resolucion necesita un valor como 1920x1080")?;
    check_size(width, height)
        .map_err(|error| format!("{error}. Usa medidas pares, de 64x64 a 3840x2160"))?;
    Ok(Source::Pattern { width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(ToString::to_string))
    }

    fn share(source: Option<Source>, reach: Reach, pair: bool) -> Result<Command, String> {
        Ok(Command::Share {
            source,
            reach,
            pair,
            in_flight: DEFAULT_IN_FLIGHT,
            diagnostics: false,
            mbps: None,
            hz: None,
            control: false,
            codec: Codec::Auto,
            remember: false,
        })
    }

    #[test]
    fn opciones() {
        use Reach::{Address, LocalNetwork, ThisComputer};
        let screen = Some(Source::Screen(2));
        let size = Source::Pattern {
            width: 1920,
            height: 1080,
        };
        for (args, expected) in [
            // Sin --red, solo este equipo.
            (&[][..], share(Some(DEFAULT_SOURCE), ThisComputer, false)),
            (
                &["--resolucion", "1920x1080"],
                share(Some(size), ThisComputer, false),
            ),
            (&["--pantalla", "2"], share(screen, ThisComputer, false)),
            (
                &["--pantalla", "elegir"],
                share(Some(Source::Chosen), ThisComputer, false),
            ),
            (
                &["--pantalla", "nueva"],
                share(Some(Source::New), ThisComputer, false),
            ),
            (&["--emparejar"], share(None, ThisComputer, true)),
            (
                &["--red", "--pantalla", "2"],
                share(screen, LocalNetwork, false),
            ),
            (
                &["--red", "192.168.0.10", "--emparejar", "--pantalla", "2"],
                share(screen, Address("192.168.0.10:7420".parse().unwrap()), true),
            ),
            (
                &[
                    "--en-vuelo",
                    "3",
                    "--diagnostico",
                    "--mbps",
                    "40",
                    "--hz",
                    "30",
                    "--control",
                    "--codificador",
                    "cpu",
                ],
                Ok(Command::Share {
                    source: Some(DEFAULT_SOURCE),
                    reach: ThisComputer,
                    pair: false,
                    in_flight: 3,
                    diagnostics: true,
                    mbps: Some(40),
                    hz: Some(30),
                    control: true,
                    codec: Codec::Cpu,
                    remember: false,
                }),
            ),
            (&["--listar-pantallas"], Ok(Command::ListScreens)),
            (&["--listar-equipos"], Ok(Command::ListPeers)),
            (&["--olvidar", "1a2b"], Ok(Command::Forget("1a2b".into()))),
        ] {
            assert_eq!(parse(args), expected, "{args:?}");
        }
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
            &["--pantalla", "otra"],
            &["--recordar-permiso"],
            &["--pantalla", "1", "--recordar-permiso"],
            &["--pantalla", "1", "--resolucion", "1920x1080"],
            &["--red", "8.8.8.8"],
            &["--red", "0.0.0.0"],
            &["--red", "100.100.1.1"],
            &["--red", "--red"],
            &["--en-vuelo"],
            &["--codificador"],
            &["--codificador", "otro"],
            &["--codificador", "gpu", "--codificador", "cpu"],
            &["--en-vuelo", "0"],
            &["--en-vuelo", "61"],
            &["--diagnostico", "--diagnostico"],
            &["--olvidar"],
            &["--mbps", "61"],
            &["--mbps"],
            &["--hz", "120"],
            &["--listar-equipos", "--control"],
            &["--listar-equipos", "--red"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
