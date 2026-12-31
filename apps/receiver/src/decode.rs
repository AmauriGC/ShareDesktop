use std::{sync::Arc, time::Instant};

use sharedesktop_protocol::VideoFrame;
use sharedesktop_transport::{latency_us, now_us};
use sharedesktop_video::{Decoder, OpenH264Decoder, VideoError};

use crate::{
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
}

impl VideoPipeline {
    pub fn new(
        size: (usize, usize),
        stats: SharedWindow,
        output: Option<Output>,
    ) -> Result<Self, VideoError> {
        Ok(Self {
            size,
            tracker: SequenceTracker::default(),
            decoder: new_decoder(size)?,
            image: Image::default(),
            stats,
            output,
        })
    }

    /// Procesa un cuadro. Devuelve `true` si hay que pedir un cuadro clave.
    pub fn on_frame(&mut self, frame: &VideoFrame) -> Result<bool, VideoError> {
        let transport_us = latency_us(frame.sent_us, now_us());
        let step = self.tracker.on_frame(frame.sequence, frame.keyframe);
        {
            let mut stats = self.stats.lock();
            stats.record_frame(frame.data.len(), &step);
            stats.record(Stage::Transport, transport_us);
        }
        if !step.usable {
            return Ok(step.request_keyframe);
        }

        let start = Instant::now();
        let decoded = self.decoder.decode(&frame.data, &mut self.image.frame);
        let decode_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
        if !matches!(decoded, Ok(true)) {
            // Un cuadro dañado no cierra la sesión: se espera al próximo clave.
            self.stats.lock().record_decode_error();
            self.tracker.lose_sync();
            self.decoder = new_decoder(self.size)?;
            return Ok(true);
        }

        self.image.timestamp_us = frame.timestamp_us;
        let mut replaced = false;
        if let Some(output) = &self.output {
            let image = std::mem::take(&mut self.image);
            (self.image, replaced) = output.latest.publish(image);
            // Si reemplazó a otra, el aviso anterior sigue pendiente.
            if !replaced {
                (output.notify)();
            }
        }
        let mut stats = self.stats.lock();
        stats.record(Stage::Decode, decode_us);
        if replaced {
            stats.record_replaced();
        }
        if self.output.is_none() {
            stats.record(Stage::Total, latency_us(frame.timestamp_us, now_us()));
        }
        Ok(step.request_keyframe)
    }
}

fn new_decoder((width, height): (usize, usize)) -> Result<Box<dyn Decoder>, VideoError> {
    Ok(Box::new(OpenH264Decoder::new(width, height)?))
}
