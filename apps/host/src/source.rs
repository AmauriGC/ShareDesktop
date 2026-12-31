use sharedesktop_protocol::{Message, VideoFrame};

const FRAME_LEN: usize = 40_000;
const KEYFRAME_LEN: usize = 200_000;
const KEYFRAME_INTERVAL: u64 = 60;

/// Genera cuadros ficticios de unos 20 Mbps a 60 por segundo.
pub struct FrameSource {
    /// Se reutiliza para no reservar memoria en cada cuadro.
    message: Message,
    next_sequence: u64,
    since_keyframe: u64,
    keyframe_requested: bool,
}

impl FrameSource {
    pub fn new() -> Self {
        Self {
            message: Message::RequestKeyframe,
            next_sequence: 0,
            since_keyframe: 0,
            keyframe_requested: true,
        }
    }

    pub fn generated(&self) -> u64 {
        self.next_sequence
    }

    pub fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }

    pub fn next_frame(&mut self, timestamp_us: u64) -> &Message {
        let keyframe = self.keyframe_requested || self.since_keyframe >= KEYFRAME_INTERVAL;
        if keyframe {
            self.keyframe_requested = false;
            self.since_keyframe = 0;
        }
        self.since_keyframe += 1;

        let mut data = match std::mem::replace(&mut self.message, Message::RequestKeyframe) {
            Message::VideoFrame(frame) => frame.data,
            _ => Vec::with_capacity(KEYFRAME_LEN),
        };
        data.resize(if keyframe { KEYFRAME_LEN } else { FRAME_LEN }, 0xA5);
        self.message = Message::VideoFrame(VideoFrame {
            sequence: self.next_sequence,
            timestamp_us,
            keyframe,
            data,
        });
        self.next_sequence += 1;
        &self.message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(source: &mut FrameSource) -> (u64, bool, usize) {
        match source.next_frame(0) {
            Message::VideoFrame(frame) => (frame.sequence, frame.keyframe, frame.data.len()),
            other => panic!("se esperaba un cuadro: {other:?}"),
        }
    }

    #[test]
    fn cuadro_clave_cada_60_o_a_peticion() {
        let mut source = FrameSource::new();
        for sequence in 0..=120 {
            let keyframe = sequence % 60 == 0;
            let len = if keyframe { KEYFRAME_LEN } else { FRAME_LEN };
            assert_eq!(next(&mut source), (sequence, keyframe, len));
        }
        source.request_keyframe();
        assert_eq!(next(&mut source), (121, true, KEYFRAME_LEN));
        assert_eq!(next(&mut source), (122, false, FRAME_LEN));
    }
}
