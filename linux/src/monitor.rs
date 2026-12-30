//! Single I/O thread for the desktop and live diagnostics. The thread blocks on
//! the USB file, hotplug events and a local wakeup socket between refreshes.
use crate::{
    device::{Device, discover, map_error, wait_for},
    mixer::{Mix, Mixer, Subscription},
    protocol::{Change, Value},
    session::Session,
    state::{Snapshot, Status},
};
use rustix::{
    event::{PollFd, PollFlags},
    fs::inotify::{self, CreateFlags, WatchFlags},
};
use serde::Serialize;
use std::{
    io::{self, Read, Write},
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Live,
    ReadOnly,
    Demo,
}

#[derive(Clone, Debug, Serialize)]
pub struct Update {
    pub version: &'static str,
    pub mode: Mode,
    pub revision: u64,
    /// Only advances when a user action has completed, never on a radio event.
    pub completed: u64,
    pub state: Snapshot,
    pub mixer: Mixer,
    pub error: Option<&'static str>,
}

#[derive(Debug)]
enum Action {
    Refresh,
    Apply(Change, u64),
    Mix(Mix, String, u64),
}

struct Cache {
    update: Update,
    busy: bool,
}

pub struct Monitor {
    latest: Arc<Mutex<Cache>>,
    actions: SyncSender<Action>,
    wake: UnixStream,
}

impl Monitor {
    pub fn start(mode: Mode, publish: impl FnMut(&Update) + Send + 'static) -> io::Result<Self> {
        Self::start_inner(mode, false, publish)
    }

    pub fn desktop(mode: Mode, publish: impl FnMut(&Update) + Send + 'static) -> io::Result<Self> {
        Self::start_inner(mode, true, publish)
    }

    fn start_inner(
        mode: Mode,
        desktop: bool,
        mut publish: impl FnMut(&Update) + Send + 'static,
    ) -> io::Result<Self> {
        let initial = Update {
            version: env!("CARGO_PKG_VERSION"),
            mode,
            revision: 0,
            completed: 0,
            state: Snapshot::default(),
            mixer: if mode == Mode::Demo {
                Mixer::demo()
            } else {
                Mixer::default()
            },
            error: None,
        };
        let latest = Arc::new(Mutex::new(Cache {
            update: initial.clone(),
            busy: false,
        }));
        let (actions, receive) = mpsc::sync_channel(1);
        let (wake, socket) = UnixStream::pair()?;
        let cache = latest.clone();
        thread::Builder::new()
            .name("hyperx-hid".into())
            .spawn(move || {
                let mut worker = Worker::new(initial);
                worker.run(socket, receive, desktop, |u| {
                    {
                        let mut guard = cache.lock().unwrap();
                        if u.completed != guard.update.completed {
                            guard.busy = false;
                        }
                        guard.update = u.clone();
                    }
                    publish(u);
                });
            })?;
        Ok(Self {
            latest,
            actions,
            wake,
        })
    }

    pub fn current(&self) -> Update {
        self.latest.lock().unwrap().update.clone()
    }

    fn send(&self, action: Action) -> Result<(), &'static str> {
        let mut guard = self.latest.lock().unwrap();
        if guard.busy {
            return Err("Operazione già in corso.");
        }
        self.actions
            .try_send(action)
            .map_err(|_| "Operazione già in corso.")?;
        (&self.wake)
            .write_all(&[1])
            .map_err(|_| "Lettore non disponibile.")?;
        guard.busy = true;
        Ok(())
    }

    pub fn refresh(&self) -> Result<(), &'static str> {
        self.send(Action::Refresh)
    }

    pub fn mix(&self, setting: Mix, serial: String, generation: u64) -> Result<(), &'static str> {
        let latest = self.current();
        if latest.mode == Mode::ReadOnly {
            return Err("Modalità di sola lettura.");
        }
        latest
            .mixer
            .validate(setting, &serial, generation, &latest.state)?;
        self.send(Action::Mix(setting, serial, generation))
    }

    pub fn change(&self, setting: Change, generation: u64) -> Result<(), &'static str> {
        let latest = self.current();
        if latest.mode == Mode::ReadOnly {
            return Err("Modalità di sola lettura.");
        }
        latest.state.validate(setting, generation)?;
        self.send(Action::Apply(setting, generation))
    }
}

fn watch_devices() -> Option<OwnedFd> {
    let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).ok()?;
    inotify::add_watch(
        &fd,
        "/dev",
        WatchFlags::CREATE
            | WatchFlags::DELETE
            | WatchFlags::MOVED_TO
            | WatchFlags::MOVED_FROM
            | WatchFlags::ATTRIB,
    )
    .ok()?;
    Some(fd)
}

fn changed(watch: &OwnedFd) -> bool {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut reader = inotify::Reader::new(watch, &mut buffer);
    let mut relevant = false;
    while let Ok(event) = reader.next() {
        relevant |= event
            .file_name()
            .is_none_or(|name| name.to_bytes().starts_with(b"hidraw"));
    }
    relevant
}

struct Worker {
    update: Update,
    device: Option<Device>,
    watch: Option<OwnedFd>,
    next: Instant,
}

impl Worker {
    fn new(update: Update) -> Self {
        let watch = if update.mode == Mode::Demo {
            None
        } else {
            watch_devices()
        };
        Self {
            update,
            device: None,
            watch,
            next: Instant::now(),
        }
    }

    fn later(&mut self, secs: u64) {
        self.next = Instant::now() + Duration::from_secs(secs);
    }

    fn lost(&mut self, error: io::Error) {
        self.device = None;
        self.update.state.transition(map_error(error));
        self.later(2);
    }

    fn refresh(&mut self) {
        let state = &mut self.update.state;
        if self.update.mode == Mode::Demo {
            if state.status == Status::Searching {
                *state = demo();
            }
            state.last_sync = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|t| t.as_secs());
            self.later(3600);
            return;
        }
        let inventory = discover();
        state.cable = inventory.cable;
        let id = match inventory.receiver {
            Ok(id) => id,
            Err(status) => {
                self.device = None;
                state.transition(status);
                self.later(if self.watch.is_some() && status == Status::NoDongle {
                    60
                } else {
                    5
                });
                return;
            }
        };
        if self.device.as_ref().is_none_or(|d| d.identity != id) {
            self.device = None;
            state.transition(Status::Searching);
            match Device::open(id) {
                Ok(d) => self.device = Some(d),
                Err(status) => {
                    state.transition(status);
                    self.later(5);
                    return;
                }
            }
        }
        let device = self.device.as_mut().unwrap();
        if let Err(e) = (Session { device, state }).refresh() {
            self.lost(e);
            return;
        }
        let connected = state.status == Status::Connected;
        if state.status == Status::Timeout {
            // Close the fd so a late reply cannot be reused by the next session.
            self.device = None;
        }
        self.later(if connected { 30 } else { 5 });
    }

    fn apply(&mut self, setting: Change, generation: u64) {
        let state = &mut self.update.state;
        self.update.error = match self.update.mode {
            Mode::ReadOnly => Some("Modalità di sola lettura."),
            Mode::Demo => state
                .validate(setting, generation)
                .map(|_| state.headset.set(setting))
                .err(),
            Mode::Live => {
                let Some(device) = self.device.as_mut() else {
                    self.update.error = Some("Ricevitore non disponibile.");
                    return;
                };
                match (Session { device, state }).change(setting, generation) {
                    Ok(result) => result.err(),
                    Err(e) => {
                        self.lost(e);
                        Some("Comunicazione interrotta. Verifica lo stato delle cuffie.")
                    }
                }
            }
        };
    }

    fn mix(
        &mut self,
        change: Mix,
        serial: String,
        generation: u64,
    ) -> io::Result<Result<(), &'static str>> {
        let demo = self.update.mode == Mode::Demo;
        if self.update.mode == Mode::ReadOnly {
            return Ok(Err("Modalità di sola lettura."));
        }
        if !demo && let Err(e) = self.update.mixer.prepare(change) {
            return Ok(Err(e));
        }
        let state = &mut self.update.state;
        let mut session = self.device.as_mut().map(|device| Session { device, state });
        if !demo
            && !match &mut session {
                Some(link) => link.check_mixer(change.mic(), generation)?,
                None => false,
            }
        {
            return Ok(Err("Collegamento non confermato."));
        }
        let state = &self.update.state;
        if let Err(e) = self
            .update
            .mixer
            .validate(change, &serial, generation, state)
        {
            return Ok(Err(e));
        }
        let result = self.update.mixer.apply(change, state, demo);
        if change.mic()
            && let Some(device) = self.device.as_mut()
        {
            let mut session = Session {
                device,
                state: &mut self.update.state,
            };
            if !session.check_mixer(true, generation)?
                || (matches!(change, Mix::Input(_)) && session.state.headset.muted != Some(false))
            {
                return Ok(Err("Verifica il microfono sulla cuffia."));
            }
        }
        Ok(result)
    }

    fn receive_hid(&mut self) {
        let Some(device) = self.device.as_mut() else {
            return;
        };
        let state = &mut self.update.state;
        let previous = state.generation;
        if let Err(err) = (Session { device, state }).events() {
            self.lost(err);
        } else if previous != state.generation {
            self.later(0);
        }
    }

    fn run(
        &mut self,
        mut socket: UnixStream,
        actions: Receiver<Action>,
        desktop: bool,
        mut publish: impl FnMut(&Update),
    ) {
        let mut last = None;
        let monitor_mixer = desktop && self.update.mode != Mode::Demo;
        let mut subscription: Option<Subscription> = None;
        let mut mixer_due = None;
        loop {
            let mut fds = vec![PollFd::new(&socket, PollFlags::IN)];
            if let Some(watch) = &self.watch {
                fds.push(PollFd::new(watch, PollFlags::IN));
            }
            if let Some(device) = &self.device {
                fds.push(PollFd::new(device, PollFlags::IN));
            }
            let mixer_index = fds.len();
            if let Some(sub) = &subscription {
                fds.push(PollFd::new(&sub.pipe, PollFlags::IN));
            }
            let delay = mixer_due
                .map_or(self.next, |due| self.next.min(due))
                .saturating_duration_since(Instant::now());
            if let Err(e) = wait_for(&mut fds, delay) {
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                self.lost(e);
                thread::sleep(Duration::from_millis(250));
                continue;
            }
            let control = fds[0].revents();
            let hotplug = self.watch.is_some() && !fds[1].revents().is_empty();
            let radio = if self.device.is_some() {
                fds[mixer_index - 1].revents()
            } else {
                PollFlags::empty()
            };
            let mixer_event = fds
                .get(mixer_index)
                .is_some_and(|fd| !fd.revents().is_empty());
            if mixer_event {
                match subscription.as_mut().and_then(Subscription::changed) {
                    Some(true) => {
                        mixer_due.get_or_insert(Instant::now() + Duration::from_millis(90));
                    }
                    Some(false) => {}
                    None => {
                        subscription = None;
                        mixer_due = Some(Instant::now() + Duration::from_secs(3));
                    }
                }
            }
            if control.intersects(PollFlags::HUP | PollFlags::ERR) {
                return;
            }
            if hotplug && self.watch.as_ref().is_some_and(changed) {
                // Debounce creation, udev permissions and USB interface enumeration.
                self.next = Instant::now() + Duration::from_millis(180);
            }
            if radio.intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL) {
                self.lost(io::ErrorKind::NotConnected.into());
            } else if radio.contains(PollFlags::IN) {
                self.receive_hid();
            }
            let user_action = control.contains(PollFlags::IN);
            if user_action {
                if socket.read_exact(&mut [0]).is_err() {
                    return;
                }
                let Ok(action) = actions.try_recv() else {
                    return;
                };
                self.update.error = None;
                self.update.completed += 1;
                match action {
                    Action::Refresh => self.later(0),
                    Action::Apply(setting, generation) => self.apply(setting, generation),
                    Action::Mix(change, serial, generation) => match self
                        .mix(change, serial, generation)
                    {
                        Ok(result) => self.update.error = result.err(),
                        Err(e) => {
                            self.lost(e);
                            self.update.error = Some("Controlla il collegamento al ricevitore.");
                        }
                    },
                }
            }
            let refresh = Instant::now() >= self.next;
            if refresh {
                self.refresh();
            }
            if monitor_mixer {
                if self.update.state.status != Status::Connected {
                    subscription = None;
                    mixer_due = None;
                    self.update.mixer = Mixer::default();
                } else if refresh || mixer_due.is_some_and(|due| Instant::now() >= due) {
                    if subscription.is_none() {
                        subscription = Subscription::start();
                    }
                    self.update.mixer = Mixer::read();
                    mixer_due = None;
                }
            }
            let current = (&self.update.state, &self.update.mixer);
            if user_action || last.as_ref().map(|(s, m)| (s, m)) != Some(current) {
                self.update.revision += 1;
                last = Some((self.update.state.clone(), self.update.mixer.clone()));
                publish(&self.update);
                self.update.error = None;
            }
        }
    }
}

pub fn demo() -> Snapshot {
    let mut s = Snapshot::default();
    for reading in [
        Value::Link(true),
        Value::Firmware([4, 1, 0, 7]),
        Value::Battery(75),
        Value::Charging(false),
        Value::Boom(true),
        Value::Mute(false),
        Value::Setting(Change::Sidetone(false)),
        Value::Setting(Change::Level(-4)),
        Value::Setting(Change::Timer(30)),
        Value::Setting(Change::Voice(true)),
    ] {
        s.apply(reading);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_handles_user_requests_without_attaching_to_hardware() {
        let (send, recv) = mpsc::channel();
        let m = Monitor::start(Mode::Demo, move |u| {
            let _ = send.send(u.clone());
        })
        .unwrap();
        let read = || recv.recv_timeout(Duration::from_secs(2)).unwrap();
        let u = read();
        let g = u.state.generation;
        assert_eq!(u.state.status, Status::Connected);
        assert!(m.change(Change::Timer(7), g).is_err());
        assert!(m.change(Change::Level(6), g).is_err());
        assert!(m.change(Change::Timer(0), g + 1).is_err());
        m.change(Change::Timer(0), g).unwrap();
        let confirmed = read();
        assert_eq!(confirmed.completed, 1);
        assert_eq!(confirmed.state.headset.timer, Some(0));
        m.change(Change::Sidetone(true), g).unwrap();
        assert_eq!(read().state.headset.sidetone, Some(true));
        m.change(Change::Level(-3), g).unwrap();
        assert_eq!(read().state.headset.level, Some(-3));
        m.refresh().unwrap();
        let reread = read();
        assert_eq!(reread.completed, 4);
        assert_eq!(reread.state.headset.level, Some(-3));
        drop(m);
        assert_eq!(
            recv.recv_timeout(Duration::from_secs(2)).unwrap_err(),
            mpsc::RecvTimeoutError::Disconnected
        );
    }
    #[test]
    fn read_only_worker_refuses_controls() {
        let update = Update {
            version: "test",
            mode: Mode::ReadOnly,
            state: demo(),
            mixer: Mixer::demo(),
            revision: 0,
            completed: 0,
            error: None,
        };
        let g = update.state.generation;
        let mut w = Worker {
            update,
            device: None,
            watch: None,
            next: Instant::now(),
        };
        w.apply(Change::Voice(false), g);
        assert_eq!(w.update.state.headset.voice, Some(true));
        assert!(w.update.error.is_some());
    }
}
