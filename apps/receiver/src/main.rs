use std::{process::ExitCode, time::Duration};

use sharedesktop_receiver::{HOST_ADDR, Options, run};

const MAX_SECONDS: u64 = 86_400;

fn main() -> ExitCode {
    println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let duration = match parse_args(std::env::args().skip(1)) {
        Ok(duration) => duration,
        Err(message) => {
            eprintln!("{message}\nUso: sharedesktop-receiver [--segundos N]");
            return ExitCode::from(2);
        }
    };
    println!("Conectando con {HOST_ADDR}");
    match run(HOST_ADDR, &Options { duration }) {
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

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Duration>, String> {
    let Some(flag) = args.next() else {
        return Ok(None);
    };
    if flag != "--segundos" {
        return Err(format!("Opción desconocida: {flag}"));
    }
    let seconds = args
        .next()
        .and_then(|value| value.parse().ok())
        .filter(|seconds| (1..=MAX_SECONDS).contains(seconds))
        .ok_or(format!(
            "--segundos necesita un número de 1 a {MAX_SECONDS}"
        ))?;
    match args.next() {
        Some(extra) => Err(format!("Sobra el argumento: {extra}")),
        None => Ok(Some(Duration::from_secs(seconds))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<Duration>, String> {
        parse_args(args.iter().map(ToString::to_string))
    }

    #[test]
    fn argumentos() {
        assert_eq!(parse(&[]), Ok(None));
        assert_eq!(
            parse(&["--segundos", "60"]),
            Ok(Some(Duration::from_secs(60)))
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
