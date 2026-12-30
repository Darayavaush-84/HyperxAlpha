use super::badge::Badge;
use hyperx_alpha::{Change, Mode, Monitor, Status, Update};
use tauri::{
    AppHandle, Manager, Wry,
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
};

type Item = MenuItem<Wry>;

pub(super) struct Tray {
    icon: tauri::tray::TrayIcon,
    status: Item,
    microphone: Item,
    voice: Item,
    sidetone: Item,
    timer: Submenu<Wry>,
    choices: Vec<Item>,
}

const TIMES: [u8; 4] = [0, 10, 20, 30];

fn minutes(n: u8) -> String {
    if n == 0 {
        "Mai".into()
    } else {
        format!("{n} minuti")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Display {
    badge: Option<Badge>,
    status: String,
    mic: &'static str,
    voice: Option<bool>,
    sidetone: Option<bool>,
    timer: Option<u8>,
    writable: bool,
}

impl Display {
    pub(super) fn from_update(u: &Update) -> Self {
        let s = &u.state;
        let h = &s.headset;
        let status = if let Some(error) = u.error {
            error.to_owned()
        } else if let Some(n) = h.battery {
            let charge = if h.charging == Some(true) {
                " · In carica"
            } else {
                ""
            };
            format!("Batteria {n}%{charge}")
        } else {
            s.status.label().into()
        };
        let mic = match (h.boom, h.muted) {
            (Some(false), _) => "Microfono non inserito",
            (_, Some(true)) => "Microfono silenziato",
            (Some(true), Some(false)) if u.mixer.input.as_ref().is_some_and(|e| e.muted) => {
                "Microfono silenziato in Linux"
            }
            (Some(true), Some(false)) => "Microfono attivo sulla cuffia",
            _ => "Microfono non disponibile",
        };
        let mut badge = Badge::from_headset(h);
        if u.mixer.input.as_ref().is_some_and(|e| e.muted)
            && let Some(icon) = &mut badge
        {
            icon.muted = true;
        }
        Self {
            badge,
            status,
            mic,
            voice: h.voice,
            sidetone: h.sidetone,
            timer: h.timer,
            writable: u.mode == Mode::Live && s.status == Status::Connected,
        }
    }
}

impl Tray {
    pub(super) fn sync(&self, d: &Display, previous: Option<&Display>) {
        if previous.and_then(|last| last.badge) != d.badge {
            let image = d
                .badge
                .map(Badge::image)
                .or_else(|| self.status.app_handle().default_window_icon().cloned());
            let _ = self.icon.set_icon(image);
        }
        let _ = self.status.set_text(&d.status);
        let _ = self.microphone.set_text(d.mic);
        for (item, label, flag) in [
            (&self.voice, "annunci vocali", d.voice),
            (&self.sidetone, "ritorno voce", d.sidetone),
        ] {
            let action = if flag == Some(true) {
                "Disattiva"
            } else {
                "Attiva"
            };
            let _ = item.set_text(format!("{action} {label}"));
            let _ = item.set_enabled(d.writable && flag.is_some());
        }
        let _ = self.timer.set_enabled(d.writable && d.timer.is_some());
        for (item, n) in self.choices.iter().zip(TIMES) {
            let mark = if d.timer == Some(n) { "✓  " } else { "" };
            let _ = item.set_text(format!("{mark}{}", minutes(n)));
        }
    }
}

fn handle(app: &AppHandle, id: &str) {
    match id {
        "show" => {
            let _ = super::show(app);
            return;
        }
        "quit" => {
            app.exit(0);
            return;
        }
        _ => {}
    }
    let Some(monitor) = app.try_state::<Monitor>() else {
        return;
    };
    let state = monitor.current().state;
    let setting = match id {
        "voice" => state.headset.voice.map(|v| Change::Voice(!v)),
        "sidetone" => state.headset.sidetone.map(|v| Change::Sidetone(!v)),
        _ => id
            .strip_prefix("timer-")
            .and_then(|v| v.parse().ok())
            .map(Change::Timer),
    };
    if let Some(v) = setting
        && monitor.change(v, state.generation).is_err()
    {
        let _ = super::show(app);
    }
}

pub(super) fn create(app: &AppHandle) -> tauri::Result<Tray> {
    let item =
        |id: &str, label: &str, enabled| MenuItem::with_id(app, id, label, enabled, None::<&str>);
    let show = item("show", "Apri HyperX Alpha", true)?;
    let quit = item("quit", "Esci", true)?;
    let status = item("status", "Lettura in corso…", false)?;
    let microphone = item("microphone", "Microfono", false)?;
    let voice = item("voice", "Annunci vocali", false)?;
    let sidetone = item("sidetone", "Ritorno voce", false)?;
    let timer = Submenu::new(app, "Spegnimento automatico", false)?;
    let mut choices = Vec::new();
    for n in TIMES {
        let entry = item(&format!("timer-{n}"), &minutes(n), true)?;
        timer.append(&entry)?;
        choices.push(entry);
    }
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &PredefinedMenuItem::separator(app)?,
            &status,
            &microphone,
            &PredefinedMenuItem::separator(app)?,
            &voice,
            &sidetone,
            &timer,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let icon = TrayIconBuilder::with_id("alpha")
        .icon(
            app.default_window_icon()
                .expect("Icona incorporata")
                .clone(),
        )
        .menu(&menu)
        .on_menu_event(|app, event| handle(app, event.id().as_ref()))
        .build(app)?;
    Ok(Tray {
        icon,
        status,
        microphone,
        voice,
        sidetone,
        timer,
        choices,
    })
}
