//! El tamaño de la pantalla del receptor llega hasta la fuente del host.

// Las funciones auxiliares no llevan #[test] y clippy.toml no las exime.
#![allow(clippy::unwrap_used)]

mod common;

use std::{thread, time::Duration};

use common::{listen, paired};
use sharedesktop_host::{Options, Pattern, serve_one};
use sharedesktop_receiver::{Options as ReceiverOptions, run};
use sharedesktop_video::{Captured, FrameSource, I420Frame, SourceError, closest_size};

const SIZE: (usize, usize) = (320, 180);

/// Una pantalla nueva toma el tamaño; una que ya existía, no.
struct Screen {
    is_new: bool,
    pattern: Pattern,
    asked: Vec<(usize, usize)>,
}

impl FrameSource for Screen {
    fn size(&self) -> (usize, usize) {
        self.pattern.size()
    }

    fn fit(&mut self, screen: (usize, usize)) {
        self.asked.push(screen);
        if self.is_new {
            let (width, height) = closest_size(screen);
            self.pattern = Pattern::new(width, height).unwrap();
        }
    }

    fn next(&mut self, tick: u64, timeout: Duration) -> Result<Captured, SourceError> {
        assert!(!self.asked.is_empty(), "primero se dice el tamaño");
        self.pattern.next(tick, timeout)
    }

    fn image(&self) -> Option<&I420Frame> {
        self.pattern.image()
    }

    fn discard(&mut self) {
        self.pattern.discard();
    }
}

fn share(test: &str, is_new: bool, screen: (u16, u16)) -> Screen {
    let (listener, addr) = listen();
    let (host_store, store) = paired(test);
    let host = thread::spawn(move || {
        let mut source = Screen {
            is_new,
            pattern: Pattern::new(SIZE.0, SIZE.1).unwrap(),
            asked: Vec::new(),
        };
        serve_one(&listener, &host_store, &mut source, &Options::default()).unwrap();
        source
    });
    let options = ReceiverOptions {
        duration: Some(Duration::from_millis(500)),
        screen: Some(screen),
        ..ReceiverOptions::default()
    };
    let received = run(addr, &store, &options).unwrap();
    let counters = &received.counters;
    assert!(
        counters.frames > 0 && counters.decode_errors == 0,
        "{received}"
    );
    host.join().unwrap()
}

#[test]
fn una_pantalla_nueva_mide_lo_que_la_del_receptor() {
    let source = share("pantalla-nueva", true, (1367, 769));
    assert_eq!(source.asked, [(1367, 769)]);
    assert_eq!(source.size(), (1366, 768));
}

#[test]
fn una_pantalla_que_ya_existe_no_cambia() {
    let source = share("pantalla-existente", false, (1366, 768));
    assert_eq!(source.asked, [(1366, 768)]);
    assert_eq!(source.size(), SIZE);
}
