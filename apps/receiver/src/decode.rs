use std::{sync::Arc, time::Instant};

use sharedesktop_protocol::VideoFrame;
use sharedesktop_video::{Decoder, OpenH264Decoder, VideoError};

use crate::{
    done::Confirmations,
    latest::{Image, Latest},
    sequence::SequenceTracker,
    stats::{SharedWindow, Stage},
};

/// Destino de las imágenes cuando hay ventana.
pub struct Output {
    pub latest: Arc<Latest>,
    /// Avisa de que hay una imagen nueva.
    pub notify: Box<dyn Fn() + Send>,
}

/// Decodifica todos los cuadros en orden, en el hilo de lectura.
pub struct VideoPipeline {
    size: (usize, usize),
    tracker: SequenceTracker,
    decoder: Box<dyn Decoder>,
    /// Búfer para la siguiente imagen.
    image: Image,
    stats: SharedWindow,
    output: Option<Output>,
    confirmations: Confirmations,
}

impl VideoPipeline {
    pub fn new(
        size: (usize, usize),
        stats: SharedWindow,
        output: Option<Output>,
        confirmations: Confirmations,
    ) -> Result<Self, VideoError> {
        Ok(Self {
            size,
            tracker: SequenceTracker::default(),
            decoder: new_decoder(size)?,
            image: Image::default(),
            stats,
            output,
            confirmations,
        })
    }

    /// Procesa un cuadro. Devuelve `true` si hay que pedir un cuadro clave.
    pub fn on_frame(&mut self, frame: &VideoFrame) -> Result<bool, VideoError> {
        let received = Instant::now();
        let step = self.tracker.on_frame(frame.sequence, frame.keyframe);
        self.stats.lock().record_frame(frame.data.len(), &step);
        if !step.usable {
            self.confirmations.done(frame.sequence, false, received);
            return Ok(step.request_keyframe);
        }

        let start = Instant::now();
        let decoded = self.decoder.decode(&frame.data, &mut self.image.frame);
        let decode_us = micros(start);
        if !matches!(decoded, Ok(true)) {
            // Un cuadro dañado no cierra la sesión: se espera al próximo clave.
            self.stats.lock().record_decode_error();
            self.tracker.lose_sync();
            self.confirmations.done(frame.sequence, false, received);
            self.decoder = new_decoder(self.size)?;
            return Ok(true);
        }

        self.image.sequence = frame.sequence;
        self.image.received = Some(received);
        let mut replaced = false;
        if let Some(output) = &self.output {
            let image = std::mem::take(&mut self.image);
            self.confirmations.handed_over(frame.sequence, received);
            (self.image, replaced) = output.latest.publish(image);
            if let (true, Some(unseen)) = (replaced, self.image.received) {
                self.confirmations.done(self.image.sequence, false, unseen);
            }
            // Si reemplazó a otra, el aviso anterior sigue pendiente.
            if !replaced {
                (output.notify)();
            }
        } else {
            self.confirmations.done(frame.sequence, true, received);
        }
        let mut stats = self.stats.lock();
        stats.record(Stage::Decode, decode_us);
        if replaced {
            stats.record_replaced();
        }
        if self.output.is_none() {
            stats.record(Stage::Receiver, micros(received));
        }
        Ok(step.request_keyframe)
    }
}

fn micros(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn new_decoder((width, height): (usize, usize)) -> Result<Box<dyn Decoder>, VideoError> {
    Ok(Box::new(OpenH264Decoder::new(width, height)?))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sharedesktop_video::{Content, Encoded, Encoder, I420Frame, OpenH264Encoder};

    use super::*;

    #[test]
    fn minimizada_confirma_todos_los_cuadros() {
        let size = (320, 180);
        let confirmations = Confirmations::default();
        // Nadie recoge las imágenes, como con la ventana minimizada.
        let output = Output {
            latest: Arc::default(),
            notify: Box::new(|| {}),
        };
        let stats = SharedWindow::default();
        let mut pipeline =
            VideoPipeline::new(size, stats, Some(output), confirmations.clone()).unwrap();
        let mut encoder = OpenH264Encoder::new(size.0, size.1, 60.0, Content::Camera).unwrap();
        let mut image = I420Frame::new(size.0, size.1).unwrap();
        for sequence in 0..6 {
            image.planes_mut().y.fill(50 + sequence as u8);
            let mut data = Vec::new();
            let encoded = encoder.encode(&image, &mut data).unwrap();
            let frame = VideoFrame {
                sequence,
                keyframe: encoded == Encoded::Frame { keyframe: true },
                data,
            };
            assert!(!pipeline.on_frame(&frame).unwrap());
        }
        let later = Instant::now() + Duration::from_millis(200);
        let done = confirmations.take(later);
        let done: Vec<_> = done.iter().map(|d| (d.sequence, d.shown)).collect();
        assert_eq!(done, (0..6).map(|n| (n, false)).collect::<Vec<_>>());
    }
}
