//! H.264 con la GPU, mediante el codificador que el controlador registra en Media
//! Foundation.

use std::{
    sync::{
        Mutex, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use sharedesktop_video::{Encoded, Encoder, EncoderSettings, I420Frame, VideoError, check_size};

use crate::media::Transform;

/// Lo que puede tardar en prepararse. La primera vez se carga el controlador.
const START_TIMEOUT: Duration = Duration::from_secs(3);
/// Plazo para un cuadro. Se cumple solo si la GPU dejó de responder.
const FRAME_TIMEOUT: Duration = Duration::from_millis(500);

/// Hilos que no contestaron a tiempo y siguen dentro del controlador.
static STUCK: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Codificador por hardware.
///
/// Media Foundation corre en un hilo propio: si el controlador se queda esperando,
/// quien codifica recibe un error al cumplirse el plazo y puede seguir con otro.
pub struct HardwareEncoder {
    jobs: SyncSender<Job>,
    results: Receiver<Result<Job, String>>,
    worker: Option<JoinHandle<()>>,
    size: (usize, usize),
    /// Se reutiliza para no reservar memoria en cada cuadro.
    nv12: Vec<u8>,
    keyframe_requested: bool,
    failed: bool,
    name: String,
}

/// Un cuadro que va al hilo y vuelve con el resultado.
struct Job {
    nv12: Vec<u8>,
    data: Vec<u8>,
    /// Al ir, si debe ser clave; al volver, si lo fue.
    keyframe: bool,
}

/// Lo que se ejecuta en el hilo. Las pruebas ponen aquí uno que no responde.
trait Backend {
    fn name(&self) -> &str;
    fn encode(&mut self, nv12: &[u8], keyframe: bool, out: &mut Vec<u8>) -> Result<bool, String>;
}

impl Backend for Transform {
    fn name(&self) -> &str {
        self.name()
    }

    fn encode(&mut self, nv12: &[u8], keyframe: bool, out: &mut Vec<u8>) -> Result<bool, String> {
        self.encode(nv12, keyframe, out)
    }
}

impl HardwareEncoder {
    /// Falla si no hay ninguna GPU que codifique H.264 o no acepta estos ajustes.
    pub fn new(settings: &EncoderSettings) -> Result<Self, VideoError> {
        let copy = *settings;
        Self::start((settings.width, settings.height), move || {
            Transform::open(&copy)
        })
    }

    fn start<B: Backend>(
        (width, height): (usize, usize),
        open: impl FnOnce() -> Result<B, String> + Send + 'static,
    ) -> Result<Self, VideoError> {
        check_size(width, height)?;
        if is_stuck() {
            return Err(codec("la GPU dejó de responder y no se ha recuperado"));
        }
        let (jobs, job_queue) = sync_channel::<Job>(1);
        let (result_queue, results) = sync_channel(1);
        let (ready_sender, ready) = sync_channel(1);
        let worker = thread::Builder::new()
            .name("codificador-gpu".into())
            .spawn(move || {
                let mut transform = match open() {
                    Ok(transform) => transform,
                    Err(error) => {
                        let _ = ready_sender.send(Err(error));
                        return;
                    }
                };
                if ready_sender.send(Ok(transform.name().to_string())).is_err() {
                    return;
                }
                for mut job in job_queue {
                    let result = transform
                        .encode(&job.nv12, job.keyframe, &mut job.data)
                        .map(|keyframe| {
                            job.keyframe = keyframe;
                            job
                        });
                    if result_queue.send(result).is_err() {
                        return;
                    }
                }
            })
            .map_err(|error| codec(&error.to_string()))?;
        let mut worker = Some(worker);
        let name = match ready.recv_timeout(START_TIMEOUT) {
            Ok(result) => result.map_err(|error| codec(&error))?,
            Err(error) => return Err(give_up(error, &mut worker)),
        };
        Ok(Self {
            jobs,
            results,
            worker,
            size: (width, height),
            nv12: vec![0; width * height * 3 / 2],
            keyframe_requested: false,
            failed: false,
            name,
        })
    }

    /// Nombre que le da el controlador.
    pub fn name(&self) -> &str {
        &self.name
    }

    fn exchange(&mut self, out: &mut Vec<u8>) -> Result<Encoded, VideoError> {
        let job = Job {
            nv12: std::mem::take(&mut self.nv12),
            data: std::mem::take(out),
            keyframe: self.keyframe_requested,
        };
        self.jobs
            .send(job)
            .map_err(|_| codec("el hilo de la GPU terminó"))?;
        let job = match self.results.recv_timeout(FRAME_TIMEOUT) {
            Ok(result) => result.map_err(|error| codec(&error))?,
            Err(error) => return Err(give_up(error, &mut self.worker)),
        };
        self.nv12 = job.nv12;
        *out = job.data;
        if job.keyframe {
            self.keyframe_requested = false;
        }
        Ok(Encoded::Frame {
            keyframe: job.keyframe,
        })
    }
}

impl Encoder for HardwareEncoder {
    fn encode(&mut self, frame: &I420Frame, out: &mut Vec<u8>) -> Result<Encoded, VideoError> {
        out.clear();
        let actual = (frame.width(), frame.height());
        if actual != self.size {
            return Err(VideoError::WrongSize {
                expected: self.size,
                actual,
            });
        }
        // Tras un fallo no se sabe a qué cuadro correspondería la siguiente salida.
        if self.failed {
            return Err(codec("la GPU ya había fallado"));
        }
        to_nv12(frame, &mut self.nv12);
        let result = self.exchange(out);
        self.failed = result.is_err();
        result
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }
}

/// Queda algún hilo sin contestar. Los que ya terminaron se olvidan.
fn is_stuck() -> bool {
    let mut stuck = STUCK.lock().unwrap_or_else(PoisonError::into_inner);
    stuck.retain(|worker| !worker.is_finished());
    !stuck.is_empty()
}

/// Deja atrás un hilo que no contesta. No se puede detener desde fuera.
fn give_up(error: RecvTimeoutError, worker: &mut Option<JoinHandle<()>>) -> VideoError {
    if error == RecvTimeoutError::Timeout {
        let mut stuck = STUCK.lock().unwrap_or_else(PoisonError::into_inner);
        stuck.extend(worker.take());
        codec("la GPU no respondió a tiempo")
    } else {
        codec("el hilo de la GPU terminó")
    }
}

fn codec(message: &str) -> VideoError {
    VideoError::Codec(message.into())
}

/// Mismo contenido con el color intercalado, que es lo que admiten las GPU.
fn to_nv12(frame: &I420Frame, out: &mut [u8]) {
    let planes = frame.planes();
    let (luma, color) = out.split_at_mut(planes.y.len());
    luma.copy_from_slice(planes.y);
    let pairs = color.as_chunks_mut().0.iter_mut();
    for ((pair, &u), &v) in pairs.zip(planes.u).zip(planes.v) {
        *pair = [u, v];
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    struct Fake {
        delay: Duration,
    }

    impl Backend for Fake {
        fn name(&self) -> &str {
            "falsa"
        }

        fn encode(&mut self, _: &[u8], _: bool, out: &mut Vec<u8>) -> Result<bool, String> {
            thread::sleep(self.delay);
            out.push(1);
            Ok(true)
        }
    }

    #[test]
    fn una_gpu_que_no_responde_no_bloquea() {
        let open = |delay| HardwareEncoder::start((64, 64), move || Ok(Fake { delay }));
        let frame = I420Frame::new(64, 64).unwrap();
        let mut out = Vec::new();
        let mut encoder = open(FRAME_TIMEOUT * 3).unwrap();
        let start = Instant::now();
        assert!(encoder.encode(&frame, &mut out).is_err());
        assert!(start.elapsed() < FRAME_TIMEOUT * 2);
        // Lo que llegue tarde no se confunde con el cuadro siguiente.
        assert!(encoder.encode(&frame, &mut out).is_err());
        drop(encoder);
        // Mientras el hilo siga atascado no se crean más; cuando termina, sí.
        assert!(open(Duration::ZERO).is_err());
        let deadline = Instant::now() + FRAME_TIMEOUT * 6;
        while is_stuck() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        let mut encoder = open(Duration::ZERO).unwrap();
        assert!(encoder.encode(&frame, &mut out).is_ok());
    }

    #[test]
    fn intercala_el_color() {
        let mut frame = I420Frame::new(64, 64).unwrap();
        let planes = frame.planes_mut();
        planes.y.fill(1);
        planes.u.fill(2);
        planes.v.fill(3);
        let mut out = vec![0; 64 * 64 * 3 / 2];
        to_nv12(&frame, &mut out);
        assert!(out[..64 * 64].iter().all(|&value| value == 1));
        assert!(out[64 * 64..].chunks(2).all(|pair| pair == [2, 3]));
    }
}
