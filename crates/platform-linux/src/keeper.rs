//! Conserva la captura mientras dure lo que la persona pidió.
//!
//! GNOME cierra todas las capturas al bloquear la sesión, igual que cuando se retira el
//! permiso. Aquí se distingue un caso del otro: tras un bloqueo se vuelve a pedir, y tras
//! retirar el permiso no se pide nunca más.

use std::{
    future::poll_fn,
    pin::{Pin, pin},
    sync::{Arc, mpsc as std_mpsc},
    task::{Context, Poll},
    time::Duration,
};

use sharedesktop_video::SourceError;
use tokio::sync::mpsc;

use crate::{capture::Remember, shared::Shared};

pub const WITHDRAWN: &str = "se retiró el permiso para compartir la pantalla";
/// Sin diálogo, el sistema contesta antes. Si tarda más, está preguntando.
const SILENT: Duration = Duration::from_millis(1500);
/// Lo que se espera al aviso del portal cuando el de PipeWire llegó antes.
const CLOSING: Duration = Duration::from_millis(100);

/// El portal. Las pruebas ponen aquí otro.
pub trait Desktop {
    type Remote;

    /// Pide la captura, con el permiso de la vez anterior si lo hay. Devuelve el permiso
    /// para la siguiente.
    async fn open(&mut self, token: Option<&str>) -> Result<Option<String>, SourceError>;

    /// Una conexión nueva con la captura abierta.
    async fn remote(&mut self) -> Result<Self::Remote, String>;

    /// Espera a que el sistema la cierre.
    async fn closed(&mut self);

    /// La cierra, y con ella el diálogo que esté a la vista.
    async fn close(&mut self);
}

/// El permiso para no volver a preguntar.
pub enum Memory {
    /// Solo mientras dure el programa.
    Here(Option<String>),
    Saved(Box<dyn Remember>),
}

impl Memory {
    fn take(&mut self) -> Option<String> {
        match self {
            Self::Here(token) => token.take(),
            Self::Saved(remember) => remember.take(),
        }
    }

    fn save(&mut self, token: Option<String>) {
        match (self, token) {
            (Self::Here(saved), token) => *saved = token,
            (Self::Saved(remember), Some(token)) => remember.save(&token),
            (Self::Saved(_), None) => {}
        }
    }
}

/// Quien pide una conexión espera la respuesta aquí.
pub type Order<R> = std_mpsc::Sender<Result<R, String>>;

/// Dejaron de compartir.
struct Stopped;

enum Retry {
    Reopened,
    /// Se bloqueó otra vez antes de conseguirla.
    Locked,
    Failed(String),
}

pub struct Keeper<D: Desktop> {
    desktop: D,
    shared: Arc<Shared>,
    memory: Memory,
    orders: mpsc::UnboundedReceiver<Order<D::Remote>>,
}

impl<D: Desktop> Keeper<D> {
    pub fn new(
        desktop: D,
        shared: Arc<Shared>,
        memory: Memory,
        orders: mpsc::UnboundedReceiver<Order<D::Remote>>,
    ) -> Self {
        Self {
            desktop,
            shared,
            memory,
            orders,
        }
    }

    /// Hasta que dejen de compartir, se retire el permiso o falle.
    pub async fn run(mut self, ready: &std_mpsc::Sender<Result<(), SourceError>>) {
        let token = self.memory.take();
        match self.desktop.open(token.as_deref()).await {
            Ok(token) => {
                self.memory.save(token);
                let _ = ready.send(Ok(()));
                if let Ok(reason) = self.keep().await {
                    self.shared.end(reason);
                }
            }
            Err(error) => {
                let _ = ready.send(Err(error));
            }
        }
        self.desktop.close().await;
    }

    /// Devuelve por qué terminó.
    async fn keep(&mut self) -> Result<String, Stopped> {
        loop {
            let mut is_closed = self.attend().await?;
            if !unless_stopped(&mut self.orders, self.shared.was_locked()).await? {
                is_closed |= tokio::time::timeout(CLOSING, self.desktop.closed())
                    .await
                    .is_ok();
                return Ok(if is_closed {
                    WITHDRAWN.into()
                } else {
                    self.shared.cut_reason()
                });
            }
            loop {
                let unlocked = self.shared.until(Shared::is_unlocked);
                unless_stopped(&mut self.orders, unlocked).await?;
                match self.retry().await? {
                    Retry::Reopened => break,
                    Retry::Locked => {}
                    Retry::Failed(reason) => return Ok(reason),
                }
            }
        }
    }

    /// Entrega conexiones hasta que se corte la captura. Dice si la cerró el portal.
    async fn attend(&mut self) -> Result<bool, Stopped> {
        enum Next<R> {
            Closed,
            Cut,
            Order(Option<Order<R>>),
        }
        loop {
            let next = {
                let mut closed = pin!(self.desktop.closed());
                let mut cut = pin!(self.shared.until(Shared::is_cut));
                poll_fn(|context| {
                    if closed.as_mut().poll(context).is_ready() {
                        return Poll::Ready(Next::Closed);
                    }
                    if cut.as_mut().poll(context).is_ready() {
                        return Poll::Ready(Next::Cut);
                    }
                    self.orders.poll_recv(context).map(Next::Order)
                })
                .await
            };
            match next {
                Next::Closed => {
                    self.shared.cut(self.shared.session(), WITHDRAWN);
                    return Ok(true);
                }
                Next::Cut => return Ok(false),
                Next::Order(None) => return Err(Stopped),
                Next::Order(Some(reply)) => {
                    let _ = reply.send(self.desktop.remote().await);
                }
            }
        }
    }

    /// Pide la captura otra vez. Si entretanto se bloquea, lo deja.
    async fn retry(&mut self) -> Result<Retry, Stopped> {
        self.desktop.close().await;
        self.shared.retrying();
        let token = self.memory.take();
        let opened = {
            let silent = if token.is_some() {
                SILENT
            } else {
                Duration::ZERO
            };
            let mut asking = pin!(tokio::time::sleep(silent));
            let mut is_asking = false;
            let mut open = pin!(self.desktop.open(token.as_deref()));
            let mut locked = pin!(self.shared.until(|shared| !shared.is_unlocked()));
            let shared = &self.shared;
            let opening = poll_fn(|context| {
                if let Poll::Ready(opened) = open.as_mut().poll(context) {
                    return Poll::Ready(Some(opened));
                }
                if !is_asking && asking.as_mut().poll(context).is_ready() {
                    is_asking = true;
                    shared.set_asking(true);
                }
                locked.as_mut().poll(context).map(|()| None)
            });
            unless_stopped(&mut self.orders, opening).await?
        };
        self.shared.set_asking(false);
        Ok(match opened {
            None => {
                // Que no quede un diálogo detrás del bloqueo.
                self.desktop.close().await;
                Retry::Locked
            }
            Some(Ok(token)) => {
                self.memory.save(token);
                self.shared.reopened();
                Retry::Reopened
            }
            Some(Err(SourceError::Denied)) => {
                Retry::Failed("no se dio permiso para volver a compartir la pantalla".into())
            }
            // Mientras empieza un bloqueo, GNOME rechaza las capturas nuevas.
            Some(Err(error)) => {
                if unless_stopped(&mut self.orders, self.shared.was_locked()).await? {
                    Retry::Locked
                } else {
                    Retry::Failed(error.to_string())
                }
            }
        })
    }
}

/// Espera sin captura: a quien pida una se le dice que no, y si dejan de compartir se
/// abandona.
async fn unless_stopped<R, F: Future>(
    orders: &mut mpsc::UnboundedReceiver<Order<R>>,
    future: F,
) -> Result<F::Output, Stopped> {
    let mut future = pin!(future);
    poll_fn(|context| {
        if is_stopped(orders, context) {
            return Poll::Ready(Err(Stopped));
        }
        Pin::as_mut(&mut future).poll(context).map(Ok)
    })
    .await
}

fn is_stopped<R>(
    orders: &mut mpsc::UnboundedReceiver<Order<R>>,
    context: &mut Context<'_>,
) -> bool {
    loop {
        match orders.poll_recv(context) {
            Poll::Ready(Some(reply)) => {
                let _ = reply.send(Err("la captura está cortada".into()));
            }
            Poll::Ready(None) => return true,
            Poll::Pending => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{Mutex, MutexGuard},
        thread::{self, JoinHandle},
        time::Instant,
    };

    use tokio::sync::Notify;

    use super::*;
    use crate::{
        portal::runtime,
        shared::{SHIELD_LAG, Witness},
    };

    const SOON: Duration = Duration::from_secs(4);

    /// Lo que hace el sistema al pedirle la captura.
    enum Answer {
        Gives(&'static str),
        Denies,
        Fails,
        /// El diálogo se queda a la vista.
        Asks,
    }

    #[derive(Default)]
    struct System {
        answers: VecDeque<Answer>,
        /// Con qué permiso se pidió cada vez.
        opened: Vec<Option<String>>,
        closed: usize,
    }

    #[derive(Default)]
    struct Gnome {
        system: Mutex<System>,
        closing: Notify,
    }

    impl Gnome {
        fn system(&self) -> MutexGuard<'_, System> {
            self.system.lock().unwrap()
        }
    }

    struct Fake(Arc<Gnome>);

    impl Desktop for Fake {
        type Remote = ();

        async fn open(&mut self, token: Option<&str>) -> Result<Option<String>, SourceError> {
            let answer = {
                let mut system = self.0.system();
                system.opened.push(token.map(str::to_owned));
                system.answers.pop_front()
            };
            match answer {
                Some(Answer::Gives(token)) => Ok(Some(token.into())),
                Some(Answer::Denies) => Err(SourceError::Denied),
                Some(Answer::Fails) => Err(SourceError::Failed("no se pudo".into())),
                Some(Answer::Asks) => std::future::pending().await,
                None => panic!("se pidió de más"),
            }
        }

        async fn remote(&mut self) -> Result<(), String> {
            Ok(())
        }

        async fn closed(&mut self) {
            self.0.closing.notified().await;
        }

        async fn close(&mut self) {
            self.0.system().closed += 1;
        }
    }

    struct Test {
        gnome: Arc<Gnome>,
        shared: Arc<Shared>,
        orders: Option<mpsc::UnboundedSender<Order<()>>>,
        thread: JoinHandle<()>,
    }

    impl Test {
        fn start(answers: impl IntoIterator<Item = Answer>) -> Self {
            let gnome = Arc::new(Gnome::default());
            gnome.system().answers.extend(answers);
            let shared = Arc::new(Shared::default());
            shared.set_locked(Witness::Lock, Some(false));
            shared.set_locked(Witness::Shield, Some(false));
            let (orders, receiver) = mpsc::unbounded_channel();
            let (ready, opened) = std_mpsc::channel();
            let keeper = Keeper::new(
                Fake(gnome.clone()),
                shared.clone(),
                Memory::Here(None),
                receiver,
            );
            let thread = thread::spawn(move || runtime().unwrap().block_on(keeper.run(&ready)));
            opened.recv().unwrap().unwrap();
            Self {
                gnome,
                shared,
                orders: Some(orders),
                thread,
            }
        }

        /// GNOME cierra la captura, y lo cuenta el portal.
        fn close(&self) {
            self.gnome.closing.notify_one();
        }

        fn lock(&self, locked: bool) {
            self.shared.set_locked(Witness::Lock, Some(locked));
        }

        fn wait(&self, what: &str, is_done: impl Fn(&Self) -> bool) {
            let deadline = Instant::now() + SOON;
            while !is_done(self) {
                assert!(Instant::now() < deadline, "no ocurrió: {what}");
                thread::sleep(Duration::from_millis(5));
            }
        }

        fn wait_session(&self, session: u64) {
            self.wait("recuperar la captura", |test| {
                test.shared.session() == session && !test.shared.is_cut()
            });
        }

        fn opened(&self) -> usize {
            self.gnome.system().opened.len()
        }

        fn stop(mut self) {
            self.orders = None;
            let start = Instant::now();
            self.thread.join().unwrap();
            assert!(start.elapsed() < Duration::from_secs(1), "tardó en parar");
            assert_eq!(self.shared.ended(), None);
            assert!(self.gnome.system().closed > 0);
        }
    }

    #[test]
    fn bloquear_se_recupera_con_los_avisos_en_cualquier_orden() {
        use Answer::Gives;
        let test = Test::start([Gives("a"), Gives("b"), Gives("c"), Gives("d")]);
        // Primero el corte del portal.
        test.close();
        test.wait("cortar", |test| test.shared.is_cut());
        thread::sleep(Duration::from_millis(50));
        test.lock(true);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(test.opened(), 1, "no se pide nada con la sesión bloqueada");
        test.lock(false);
        test.wait_session(1);

        // Primero el bloqueo.
        test.lock(true);
        thread::sleep(Duration::from_millis(50));
        test.close();
        thread::sleep(Duration::from_millis(100));
        assert_eq!(test.opened(), 2);
        test.lock(false);
        test.wait_session(2);

        // Lo cuenta PipeWire, y el portal después.
        test.shared.cut(2, "PipeWire");
        test.lock(true);
        test.close();
        thread::sleep(Duration::from_millis(100));
        test.lock(false);
        test.wait_session(3);
        // Un aviso atrasado de la captura anterior no corta la nueva.
        test.shared.cut(2, "atrasado");
        assert!(!test.shared.is_cut());

        let opened = test.gnome.system().opened.clone();
        let tokens = [None, Some("a"), Some("b"), Some("c")];
        assert_eq!(opened, tokens.map(|token| token.map(String::from)));
        test.stop();
    }

    #[test]
    fn el_protector_de_pantalla_avisa_tarde_y_tambien_vale() {
        let test = Test::start([Answer::Gives("a"), Answer::Gives("b")]);
        test.close();
        thread::sleep(Duration::from_millis(900));
        assert_eq!(test.shared.ended(), None);
        test.shared.set_locked(Witness::Shield, Some(true));
        thread::sleep(Duration::from_millis(50));
        test.shared.set_locked(Witness::Shield, Some(false));
        test.wait_session(1);
        test.stop();
    }

    #[test]
    fn retirar_el_permiso_termina_y_no_se_vuelve_a_pedir() {
        for (by_pipewire, lock_after) in [(false, None), (true, None), (false, Some(700))] {
            let test = Test::start([Answer::Gives("a")]);
            let start = Instant::now();
            if by_pipewire {
                test.shared.cut(0, "el sistema cortó la imagen");
            }
            test.close();
            if let Some(after) = lock_after {
                // Bloquear después no lo convierte en un bloqueo.
                thread::sleep(Duration::from_millis(after));
                test.lock(true);
            }
            test.wait("terminar", |test| test.shared.ended().is_some());
            assert!(start.elapsed() < SHIELD_LAG + Duration::from_secs(1));
            assert_eq!(test.shared.ended().as_deref(), Some(WITHDRAWN));
            test.lock(true);
            test.lock(false);
            test.thread.join().unwrap();
            assert_eq!(test.gnome.system().opened.len(), 1);
        }
    }

    #[test]
    fn detener_durante_el_bloqueo_no_reabre_nada() {
        let test = Test::start([Answer::Gives("a")]);
        test.lock(true);
        test.close();
        test.wait("cortar", |test| test.shared.is_cut());
        thread::sleep(Duration::from_millis(50));
        let (gnome, shared) = (test.gnome.clone(), test.shared.clone());
        test.stop();
        shared.set_locked(Witness::Lock, Some(false));
        thread::sleep(Duration::from_millis(100));
        assert_eq!(gnome.system().opened.len(), 1);
    }

    #[test]
    fn si_hay_dialogo_se_dice_y_bloquear_o_detener_lo_cierran() {
        use sharedesktop_video::Access;
        let test = Test::start([Answer::Gives("a"), Answer::Asks, Answer::Asks]);
        for _ in 0..2 {
            let before = test.opened();
            let closed = test.gnome.system().closed;
            test.lock(true);
            if before == 1 {
                test.close();
                test.wait("cortar", |test| test.shared.is_cut());
            }
            test.wait("dejar el diálogo", |test| {
                matches!(test.shared.access(), Some(Access::Locked { .. }))
            });
            thread::sleep(Duration::from_millis(50));
            if before == 2 {
                assert!(test.gnome.system().closed > closed, "sigue el diálogo");
            }
            test.lock(false);
            test.wait("preguntar", |test| {
                test.shared.access() == Some(Access::Asking)
            });
            assert_eq!(test.opened(), before + 1);
        }
        // El segundo diálogo sale sin permiso guardado: el primero lo gastó.
        assert_eq!(test.gnome.system().opened[2], None);
        test.stop();
    }

    #[test]
    fn cancelar_el_dialogo_al_volver_termina() {
        for (answer, expected) in [
            (Answer::Denies, "no se dio permiso"),
            (Answer::Fails, "no se pudo"),
        ] {
            let test = Test::start([Answer::Gives("a"), answer]);
            test.lock(true);
            test.close();
            test.wait("cortar", |test| test.shared.is_cut());
            test.lock(false);
            test.wait("terminar", |test| test.shared.ended().is_some());
            let reason = test.shared.ended().unwrap();
            assert!(reason.contains(expected), "{reason}");
            test.thread.join().unwrap();
        }
    }

    #[test]
    fn mientras_esta_cortada_no_entrega_conexiones() {
        let test = Test::start([Answer::Gives("a")]);
        let ask = || {
            let (reply, answer) = std_mpsc::channel();
            test.orders.as_ref().unwrap().send(reply).unwrap();
            answer.recv_timeout(SOON).unwrap()
        };
        assert!(ask().is_ok());
        test.lock(true);
        test.close();
        test.wait("cortar", |test| test.shared.is_cut());
        assert!(ask().is_err());
        test.stop();
    }
}
