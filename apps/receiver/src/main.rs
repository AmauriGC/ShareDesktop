use std::{process::ExitCode, time::Duration};

use sharedesktop_receiver::{HOST_ADDR, Options, run, run_windowed};

const MAX_SECONDS: u64 = 86_400;

#[derive(Debug, Default, PartialEq)]
struct Args {
    duration: Option<Duration>,
    headless: bool,
}

fn main() -> ExitCode {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\nUso: sharedesktop-receiver [--segundos N] [--sin-ventana]");
            return ExitCode::from(2);
        }
    };
    println!("Conectando con {HOST_ADDR}");
    let options = Options {
        duration: args.duration,
    };
    let result = if args.headless {
        run(HOST_ADDR, &options)
    } else {
        run_windowed(HOST_ADDR, &options)
    };
    match result {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("El receptor se detuvo: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args::default();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--sin-ventana" => parsed.headless = true,
            "--segundos" => {
                let seconds = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .filter(|seconds| (1..=MAX_SECONDS).contains(seconds))
                    .ok_or(format!(
                        "--segundos necesita un número de 1 a {MAX_SECONDS}"
                    ))?;
                parsed.duration = Some(Duration::from_secs(seconds));
            }
            _ => return Err(format!("Opción desconocida: {flag}")),
        }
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
        assert_eq!(parse(&[]), Ok(Args::default()));
        assert_eq!(
            parse(&["--segundos", "60", "--sin-ventana"]),
            Ok(Args {
                duration: Some(Duration::from_secs(60)),
                headless: true
            })
        );
        for bad in [
            &["--otra"][..],
            &["--segundos"],
            &["--segundos", "0"],
            &["--segundos", "x"],
            &["--segundos", "5", "6"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
