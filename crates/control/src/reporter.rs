use std::io::Write;

use crate::{Event, message::encode};

/// Adónde van los mensajes de un programa.
#[derive(Debug, Clone, Default)]
pub enum Reporter {
    /// Texto para una persona en la terminal.
    #[default]
    Console,
    /// Una línea JSON por evento, para otro programa.
    Control,
    /// Para pruebas.
    Silent,
}

impl Reporter {
    pub fn is_control(&self) -> bool {
        matches!(self, Self::Control)
    }

    /// Mensaje normal.
    pub fn say(&self, text: &str) {
        match self {
            Self::Console => println!("{text}"),
            Self::Control => self.event(Event::Notice {
                mensaje: text.into(),
            }),
            Self::Silent => {}
        }
    }

    /// Algo salió mal, pero el programa sigue.
    pub fn warn(&self, text: &str) {
        match self {
            Self::Console => eprintln!("{text}"),
            _ => self.say(text),
        }
    }

    /// Solo para la terminal: quien controla ya recibe lo mismo como evento.
    pub fn console(&self, text: &str) {
        if matches!(self, Self::Console) {
            println!("{text}");
        }
    }

    /// Solo para quien controla.
    pub fn event(&self, event: Event) {
        if let Self::Control = self
            && let Some(line) = encode(&event)
        {
            let mut out = std::io::stdout().lock();
            // Si ya no lee nadie, la entrada también se cerró y el programa termina.
            let _ = out.write_all(line.as_bytes());
            let _ = out.flush();
        }
    }
}
