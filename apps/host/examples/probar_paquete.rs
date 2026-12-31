//! Prueba los programas ya instalados, desde fuera. La usa el flujo de los paquetes.
//!
//! ```text
//! probar_paquete emparejar|reconectar PROGRAMAS DATOS [--ventana]
//! probar_paquete nasm PROGRAMA OBJETO
//! ```
//!
//! Solo usa 127.0.0.1 y la carpeta de datos que se le indica.

use std::{
    collections::HashSet,
    error::Error,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use sharedesktop_control::{Command, Event, Launch, Program};

type Outcome<T> = Result<T, Box<dyn Error>>;

const LIMIT: Duration = Duration::from_secs(30);
/// Trozo de código que se busca. Es largo para que no coincida por casualidad.
const CHUNK: usize = 64;
const MIN_CHUNKS: usize = 20;

struct Installed {
    programs: PathBuf,
    data: PathBuf,
    windowed: bool,
}

fn main() -> Outcome<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let (step, first, second, options) = match args.as_slice() {
        [step, first, second, options @ ..] => (*step, *first, *second, options),
        _ => return Err("faltan opciones: están al principio de este ejemplo".into()),
    };
    if step == "nasm" {
        return check_nasm(first.as_ref(), second.as_ref());
    }
    let installed = Installed {
        programs: first.into(),
        data: std::path::absolute(second)?,
        windowed: options == ["--ventana"],
    };
    match step {
        "emparejar" => {
            installed.pair()?;
            installed.watch()
        }
        "reconectar" => installed.watch(),
        _ => Err(format!("paso desconocido: {step}").into()),
    }
}

impl Installed {
    fn program(&self, name: &str) -> PathBuf {
        self.programs
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }

    /// Cada papel, con su propia identidad.
    fn data(&self, role: &str) -> Outcome<PathBuf> {
        let dir = self.data.join(role);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn launch(&self, name: &str, role: &str) -> Outcome<Launch> {
        let data = self.data(role)?;
        Ok(Launch::new(self.program(name))
            .env("LOCALAPPDATA", &data)
            .env("XDG_DATA_HOME", &data))
    }

    fn host(&self) -> Outcome<Launch> {
        let launch = self.launch("sharedesktop-host", "host")?;
        Ok(launch.arg("--resolucion").arg("1280x720"))
    }

    fn pair(&self) -> Outcome<()> {
        let host = self.host()?.arg("--emparejar").start()?;
        let code = wait_for(&host, "el código", |event| match event {
            Event::Code { codigo, .. } => Some(codigo.clone()),
            _ => None,
        })?;
        let mut receiver = self
            .launch("sharedesktop-receiver", "receptor")?
            .arg("--emparejar")
            .start()?;
        wait_for(&receiver, "la petición del código", |event| {
            matches!(event, Event::CodeNeeded).then_some(())
        })?;
        receiver.send(&Command::Code { codigo: code })?;
        for program in [&receiver, &host] {
            wait_for(program, "el emparejamiento", |event| {
                matches!(event, Event::Paired { .. }).then_some(())
            })?;
        }
        println!("Emparejados");
        Ok(())
    }

    /// Se conecta sin código y recibe video.
    fn watch(&self) -> Outcome<()> {
        let host = self.host()?.start()?;
        wait_for(&host, "que el host esté listo", |event| {
            matches!(event, Event::Ready { .. }).then_some(())
        })?;
        let mut receiver = self.launch("sharedesktop-receiver", "receptor")?;
        if !self.windowed {
            receiver = receiver.arg("--sin-ventana");
        }
        let receiver = receiver.start()?;
        // El primer segundo incluye el arranque.
        let mut status = None;
        for _ in 0..3 {
            status = Some(wait_for(&receiver, "el estado", |event| match event {
                Event::Status(status) => Some(status.clone()),
                _ => None,
            })?);
        }
        let status = status.ok_or("sin estado")?;
        let encoder = wait_for(&host, "el codificador", |event| match event {
            Event::Encoder { nombre, .. } => Some(nombre.clone()),
            _ => None,
        })?;
        if status.cuadros_por_segundo < 5.0 || status.errores > 0 {
            return Err(format!("el video no llega bien: {status:?}").into());
        }
        println!(
            "Conectados sin código: {:.0} cuadros por segundo con {encoder}",
            status.cuadros_por_segundo
        );
        Ok(())
    }
}

/// Busca en el programa el código que NASM generó para `object`. El enlazador solo lo
/// incluye si OpenH264 lo usa.
fn check_nasm(program: &Path, object: &Path) -> Outcome<()> {
    let object = std::fs::read(object)?;
    // Los trozos repetitivos, como el relleno, no demuestran nada.
    let chunks: HashSet<_> = object
        .as_chunks::<CHUNK>()
        .0
        .iter()
        .filter(|chunk| chunk.iter().collect::<HashSet<_>>().len() > CHUNK / 4)
        .collect();
    let program = std::fs::read(program)?;
    let found: HashSet<_> = program
        .array_windows::<CHUNK>()
        .filter(|window| chunks.contains(window))
        .collect();
    if found.len() < MIN_CHUNKS {
        return Err(format!(
            "el programa no lleva las rutinas de NASM: {} trozos de {}",
            found.len(),
            chunks.len()
        )
        .into());
    }
    println!(
        "Lleva las rutinas de NASM: {} trozos de {}",
        found.len(),
        chunks.len()
    );
    Ok(())
}

/// Espera el evento que `pick` reconozca.
fn wait_for<T>(program: &Program, what: &str, pick: impl Fn(&Event) -> Option<T>) -> Outcome<T> {
    let deadline = Instant::now() + LIMIT;
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        match program.wait(Duration::from_millis(100)) {
            Ok(Some(event)) => {
                if let Some(value) = pick(&event) {
                    return Ok(value);
                }
                seen.push(event);
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    Err(format!("no llegó {what}; antes: {seen:?}").into())
}
