//! Settings, battery accounting and one long-lived owner of the playback graph.
//! No PipeWire or disk operation runs inside the desktop event loop.
use crate::{
    Mode, Snapshot, Status,
    audio_engine::{Engine, EngineStatus},
    battery::{Alerts, Battery, Ledger, Notice},
    dsp::{AudioChange, AudioSettings, RenderPlan, Spatial},
    i18n::Language,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default, skip_serializing_if = "Language::is_system")]
    language: Language,
    audio: AudioSettings,
    alerts: Alerts,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub revision: u64,
    pub language: Language,
    pub missed_battery: Option<u8>,
    pub audio: AudioSettings,
    pub alerts: Alerts,
    pub remaining_hours: Option<u32>,
    pub engine: EngineStatus,
    pub plan: RenderPlan,
    pub warning: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(
    rename_all = "snake_case",
    tag = "kind",
    content = "value",
    deny_unknown_fields
)]
pub enum Edit {
    Language(String),
    Audio(AudioChange),
    Alerts(Alerts),
    ResetHistory,
    Retry,
}
type Response = Result<View, String>;

enum Message {
    Observe(Snapshot),
    Edit(Edit, SyncSender<Response>),
    Quit,
}

#[derive(Clone)]
pub struct Link(Sender<Message>);
impl Link {
    pub fn observe(&self, state: &Snapshot) {
        let _ = self.0.send(Message::Observe(state.clone()));
    }
    pub fn change(&self, edit: Edit) -> Response {
        let (tx, rx) = mpsc::sync_channel(1);
        self.0
            .send(Message::Edit(edit, tx))
            .map_err(|_| "err_audio_closed")?;
        rx.recv().map_err(|_| "err_audio")?
    }
}

pub struct Studio {
    pub link: Link,
    cache: Arc<Mutex<View>>,
    owner: Mutex<Option<JoinHandle<()>>>,
}

impl Studio {
    pub fn start(mode: Mode, publish: impl Fn(&View) + Send + 'static) -> io::Result<Self> {
        let worker = Worker::new(mode);
        let cache = Arc::new(Mutex::new(worker.view.clone()));
        let current = cache.clone();
        let (tx, rx) = mpsc::channel();
        let owner = thread::Builder::new()
            .name("hyperx-audio".into())
            .spawn(move || {
                worker.run(rx, |view| {
                    *current.lock().unwrap() = view.clone();
                    publish(view);
                });
            })?;
        Ok(Self {
            link: Link(tx),
            cache,
            owner: Mutex::new(Some(owner)),
        })
    }
    pub fn current(&self) -> View {
        self.cache.lock().unwrap().clone()
    }
    pub fn stop(&self) {
        if let Some(thread) = self.owner.lock().unwrap().take() {
            let _ = self.link.0.send(Message::Quit);
            let _ = thread.join();
        }
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.stop();
    }
}

fn location(key: &str, fallback: &str, name: &str) -> Option<PathBuf> {
    let base = env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(fallback))
        })?;
    Some(base.join("hyperx-alpha").join(name))
}

fn read_file<T: Default + DeserializeOwned>(path: &Path) -> io::Result<T> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() || meta.len() > 128 * 1024 => {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(e),
        _ => {}
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn save(path: &Path, data: &impl Serialize) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| {
        serde_json::to_writer(&mut file, data)?;
        file.flush()?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn saved_language() -> Language {
    location("XDG_CONFIG_HOME", ".config", "settings.json")
        .and_then(|path| read_file::<Settings>(&path).ok())
        .map(|s| s.language)
        .unwrap_or_default()
}

fn notification(n: Notice, language: Language) -> bool {
    Command::new("/usr/bin/timeout")
        .args([
            "-k",
            "0.3",
            "3",
            "/usr/bin/notify-send",
            "--app-name=HyperX Alpha",
            "--icon=local.hyperx.alpha",
            "--hint=boolean:suppress-sound:true",
            "HyperX Cloud Alpha Wireless",
            &n.body(language),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

struct Worker {
    mode: Mode,
    prefs: Option<PathBuf>,
    history: Option<PathBuf>,
    view: View,
    battery: Battery,
    saved: Ledger,
    last_save: Instant,
    retry_notice: Option<Instant>,
    connected: bool,
    applied: Option<RenderPlan>,
}
impl Worker {
    fn new(mode: Mode) -> Self {
        let mut settings = Settings::default();
        let mut ledger = Ledger::default();
        let mut prefs = None;
        let mut history = None;
        let mut warning = None;
        if mode != Mode::Demo {
            prefs = location("XDG_CONFIG_HOME", ".config", "settings.json");
            history = location("XDG_STATE_HOME", ".local/state", "battery.json");
            match prefs
                .as_deref()
                .and_then(|path| read_file::<Settings>(path).ok())
            {
                Some(s) if s.audio.validate().is_ok() => settings = s,
                _ => {
                    prefs = None;
                    warning = Some("err_preferences".into());
                }
            }
            match history
                .as_deref()
                .and_then(|path| read_file::<Ledger>(path).ok())
            {
                Some(s) if s.valid() => ledger = s,
                _ => {
                    history = None;
                    warning = Some("err_history".into());
                }
            }
        }
        let view = View {
            revision: 0,
            language: settings.language,
            missed_battery: None,
            plan: settings.audio.plan(),
            audio: settings.audio,
            alerts: settings.alerts,
            engine: EngineStatus::default(),
            remaining_hours: None,
            warning,
        };
        Self {
            mode,
            prefs,
            history,
            view,
            battery: Battery::new(ledger.clone()),
            saved: ledger,
            last_save: Instant::now(),
            retry_notice: None,
            connected: false,
            applied: None,
        }
    }

    fn flush_history(&mut self, force: bool) {
        if let Some(path) = &self.history
            && self.saved != self.battery.ledger
            && (force || self.last_save.elapsed() >= Duration::from_secs(300))
        {
            if save(path, &self.battery.ledger).is_ok() {
                self.saved = self.battery.ledger.clone();
            } else {
                self.view.warning = Some("err_save_history".into());
            }
            self.last_save = Instant::now();
        }
    }

    fn observe(&mut self, s: &Snapshot) {
        self.connected = s.status == Status::Connected;
        if self.mode != Mode::Live {
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let before = self.battery.ledger.clone();
        let alert = self.battery.observe(s, self.view.alerts, now);
        self.view.remaining_hours = self.battery.hours();
        if let Some(n) = alert {
            if self.retry_notice.is_some_and(|t| Instant::now() < t) {
                self.battery.ledger.restore_alerts(&before);
            } else if notification(n, self.view.language) {
                self.retry_notice = None;
                self.view.missed_battery = None;
            } else {
                self.battery.ledger.restore_alerts(&before);
                self.retry_notice = Some(Instant::now() + Duration::from_secs(25));
                self.view.missed_battery = Some(match n {
                    Notice::Full => 100,
                    Notice::Low(level) => level,
                });
            }
        }
        self.flush_history(!self.connected || alert.is_some());
    }

    fn edit(&mut self, edit: Edit) -> Result<(), String> {
        if self.mode == Mode::ReadOnly {
            return Err("err_read_only".into());
        }
        let mut next = Settings {
            language: self.view.language,
            audio: self.view.audio.clone(),
            alerts: self.view.alerts,
        };
        match edit {
            Edit::Language(code) => {
                next.language = Language::choice(&code).ok_or("err_language")?;
            }
            Edit::Audio(change) => next.audio.apply(change)?,
            Edit::Alerts(alerts) => next.alerts = alerts,
            Edit::ResetHistory => {
                self.battery.reset_history();
                self.view.remaining_hours = None;
                self.flush_history(true);
                return Ok(());
            }
            Edit::Retry => {
                if !self.view.engine.active {
                    self.applied = None;
                }
                return Ok(());
            }
        }
        if let Some(path) = &self.prefs
            && save(path, &next).is_err()
        {
            self.view.warning = Some("err_save_preferences".into());
        }
        self.view.language = next.language;
        self.view.alerts = next.alerts;
        self.view.plan = next.audio.plan();
        self.view.audio = next.audio;
        Ok(())
    }

    fn sync_engine(&mut self, engine: &mut Engine, health: bool) {
        // Do not remove the sink on a return to Stereo. The browser may pause
        // or lose the stream entirely if its current destination disappears.
        let desired = (self.connected && (!self.view.plan.bypass() || self.applied.is_some()))
            .then_some(self.view.plan);
        if self.mode == Mode::Demo {
            self.view.engine = EngineStatus {
                active: desired.is_some(),
                channels: desired.map_or(0, |p| match p.spatial {
                    Spatial::Stereo => 2,
                    Spatial::Surround51 => 6,
                    Spatial::Surround71 => 8,
                }),
                ..Default::default()
            };
            return;
        }
        if self.mode != Mode::Live {
            return;
        }
        if health && self.applied.is_some() {
            self.view.engine = engine.status();
            if !self.view.engine.active {
                self.applied = None;
            }
        }
        if self.applied == desired {
            if desired.is_none() {
                self.view.engine = EngineStatus::default();
            }
            return;
        }
        match engine.apply(desired.as_ref()) {
            Ok(status) => {
                self.applied = if status.active { desired } else { None };
                self.view.engine = status;
            }
            Err(message) => {
                let _ = engine.stop();
                self.applied = None;
                self.view.engine = EngineStatus {
                    error: Some(message),
                    ..Default::default()
                };
            }
        }
    }

    fn run(mut self, rx: Receiver<Message>, publish: impl Fn(&View)) {
        let mut engine = Engine::new();
        let mut health = Instant::now() + Duration::from_secs(4);
        loop {
            let msg = if self.mode == Mode::Live
                && self.connected
                && (!self.view.plan.bypass() || self.applied.is_some())
            {
                rx.recv_timeout(health.saturating_duration_since(Instant::now()))
            } else {
                rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            let old = self.view.clone();
            let mut reply = None;
            match msg {
                Ok(Message::Observe(s)) => self.observe(&s),
                Ok(Message::Edit(edit, tx)) => {
                    if let Err(e) = self.edit(edit) {
                        let _ = tx.send(Err(e));
                        continue;
                    }
                    reply = Some(tx);
                }
                Ok(Message::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let check = Instant::now() >= health;
            self.sync_engine(&mut engine, check);
            if check {
                health = Instant::now() + Duration::from_secs(4);
            }
            if self.view != old {
                self.view.revision += 1;
                publish(&self.view);
            }
            if let Some(tx) = reply {
                let _ = tx.send(Ok(self.view.clone()));
            }
        }
        if self.mode == Mode::Live {
            let _ = engine.stop();
            self.flush_history(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_workers_manage_profiles_without_files_or_devices() {
        let studio = Studio::start(Mode::Demo, |_| {}).unwrap();
        studio.link.observe(&crate::demo());
        let send = |change| studio.link.change(Edit::Audio(change)).unwrap();
        let preset = send(AudioChange::Select {
            name: "Gaming".into(),
        });
        assert!(!preset.engine.active);
        let enabled = send(AudioChange::Enable { enabled: true });
        assert!(enabled.engine.active && enabled.plan.preamp_db < -4.0);
        let s = send(AudioChange::Spatial {
            spatial: Spatial::Surround71,
        });
        assert_eq!(s.engine.channels, 8);
        let s = send(AudioChange::Save {
            name: "RPG".into(),
            overwrite: false,
        });
        assert_eq!(s.audio.custom.len(), 1);
        studio.link.observe(&Snapshot::default());
        let s = studio.link.change(Edit::Retry).unwrap();
        assert!(!s.engine.active);
        assert_eq!(studio.current(), s);
        studio.stop();
        assert!(studio.link.change(Edit::Retry).is_err());
    }
    #[test]
    fn read_only_never_accepts_an_edit() {
        let studio = Studio::start(Mode::ReadOnly, |_| {}).unwrap();
        assert!(studio.link.change(Edit::ResetHistory).is_err());
        assert!(studio.link.change(Edit::Language("de".into())).is_err());
        assert!(
            studio
                .link
                .change(Edit::Audio(AudioChange::Enable { enabled: true }))
                .is_err()
        );
    }
    #[test]
    fn language_changes_preserve_audio_and_alerts() {
        let studio = Studio::start(Mode::Demo, |_| {}).unwrap();
        studio.link.observe(&crate::demo());
        let change = |edit| studio.link.change(edit).unwrap();
        change(Edit::Audio(AudioChange::Select {
            name: "Gaming".into(),
        }));
        change(Edit::Audio(AudioChange::Save {
            name: "Écoute".into(),
            overwrite: false,
        }));
        change(Edit::Audio(AudioChange::Enable { enabled: true }));
        change(Edit::Audio(AudioChange::Spatial {
            spatial: Spatial::Surround71,
        }));
        let original = change(Edit::Audio(AudioChange::Ambience { amount: 43 }));
        for code in crate::i18n::catalogs().keys() {
            let view = change(Edit::Language(code.clone()));
            assert_eq!(view.language.code(), code);
            assert_eq!(view.audio, original.audio);
            assert_eq!(view.alerts, original.alerts);
            assert_eq!(view.plan, original.plan);
            assert_eq!(view.engine, original.engine);
        }
        let current = studio.current();
        assert_eq!(
            studio
                .link
                .change(Edit::Language("../it".into()))
                .unwrap_err(),
            "err_language"
        );
        assert_eq!(studio.current(), current);
        assert!(change(Edit::Language("system".into())).language.is_system());
    }

    #[test]
    fn legacy_settings_and_unknown_language_keep_custom_curves() {
        let mut settings = Settings::default();
        settings
            .audio
            .apply(AudioChange::Save {
                name: "Voce".into(),
                overwrite: false,
            })
            .unwrap();
        settings.audio.ambience = 69;
        let mut data = serde_json::to_value(&settings).unwrap();
        assert!(data.get("language").is_none());
        assert_eq!(
            serde_json::from_value::<Settings>(data.clone()).unwrap(),
            settings
        );
        data["language"] = "xx".into();
        assert_eq!(serde_json::from_value::<Settings>(data).unwrap(), settings);
        settings.language = Language::choice("de").unwrap();
        let data = serde_json::to_value(&settings).unwrap();
        assert_eq!(data["language"], "de");
        assert_eq!(serde_json::from_value::<Settings>(data).unwrap(), settings);
    }

    #[test]
    fn settings_are_private_atomic_and_checked() {
        use std::os::unix::fs::PermissionsExt;
        let dir = env::temp_dir().join(format!(
            "hx-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("settings.json");
        let mut data = Settings::default();
        assert_eq!(read_file::<Settings>(&path).unwrap(), data);
        save(&path, &data).unwrap();
        data.audio
            .apply(AudioChange::Select {
                name: "Voice Chat".into(),
            })
            .unwrap();
        save(&path, &data).unwrap();
        assert_eq!(read_file::<Settings>(&path).unwrap(), data);
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
        fs::write(&path, b"{").unwrap();
        assert!(read_file::<Settings>(&path).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
