use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command as Process, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel},
    thread,
    time::{Duration, Instant},
};

use crate::{
    Command, Event, MAX_LINE_BYTES,
    message::{decode, encode},
};

/// Lo que se espera a que se despida antes de cortarlo.
const STOP_LIMIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(20);

/// Cómo arrancar el host o el receptor. `--control` se añade solo.
#[derive(Debug, Clone)]
pub struct Launch {
    pub path: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
}

impl Launch {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            args: Vec::new(),
            env: Vec::new(),
        }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn env(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    pub fn start(&self) -> io::Result<Program> {
        let mut process = Process::new(&self.path);
        process
            .arg("--control")
            .args(&self.args)
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Sin esto se abriría una terminal junto a la ventana.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            process.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = process.spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(io::Error::other("no se pudo hablar con el programa"));
        };
        let (sender, events) = channel();
        // Si este hilo no se crea, `Program` ya existe y corta el programa al soltarse.
        let program = Program {
            child,
            input: Some(input),
            events,
        };
        thread::Builder::new()
            .name("eventos".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                while let Some(event) = next_event(&mut output) {
                    if sender.send(event).is_err() {
                        break;
                    }
                }
            })?;
        Ok(program)
    }
}

/// Siguiente evento, o `None` cuando el programa terminó.
fn next_event(output: &mut dyn BufRead) -> Option<Event> {
    let mut line = Vec::new();
    let limit = MAX_LINE_BYTES as u64;
    let read = Read::take(&mut *output, limit).read_until(b'\n', &mut line);
    if !matches!(read, Ok(1..)) {
        return None;
    }
    let text = String::from_utf8_lossy(&line);
    Some(decode(text.trim()).unwrap_or_else(|mensaje| Event::Notice { mensaje }))
}

/// Un host o un receptor en marcha. Al soltarlo, termina.
#[derive(Debug)]
pub struct Program {
    child: Child,
    input: Option<ChildStdin>,
    events: Receiver<Event>,
}

impl Program {
    pub fn send(&mut self, command: &Command) -> io::Result<()> {
        let line = encode(command).ok_or_else(|| io::Error::other("orden no válida"))?;
        let input = self.input.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        input.write_all(line.as_bytes())?;
        input.flush()
    }

    /// Siguiente evento, sin esperar. `Err` si el programa terminó y no quedan más.
    pub fn poll(&self) -> Result<Option<Event>, Ended> {
        match self.events.try_recv() {
            Ok(event) => Ok(Some(event)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Ended),
        }
    }

    /// Siguiente evento, o `None` si se agota el tiempo.
    pub fn wait(&self, timeout: Duration) -> Result<Option<Event>, Ended> {
        match self.events.recv_timeout(timeout) {
            Ok(event) => Ok(Some(event)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(Ended),
        }
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Le pide que termine y espera. Si no obedece a tiempo, lo corta.
    pub fn stop(&mut self) {
        let _ = self.send(&Command::Stop);
        // Cerrar la entrada también significa parar.
        self.input = None;
        let deadline = Instant::now() + STOP_LIMIT;
        while self.is_running() {
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return;
            }
            thread::sleep(POLL);
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.stop();
    }
}

/// El programa terminó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ended;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_eventos_aunque_haya_lineas_malas() {
        let mut output = &b"{\"v\":1,\"evento\":\"falta_codigo\"}\nbasura\n"[..];
        assert_eq!(next_event(&mut output), Some(Event::CodeNeeded));
        assert!(matches!(
            next_event(&mut output),
            Some(Event::Notice { .. })
        ));
        assert_eq!(next_event(&mut output), None);
    }

    #[test]
    fn un_programa_que_no_existe_da_un_error() {
        assert!(Launch::new("no-existe-este-programa").start().is_err());
    }
}
