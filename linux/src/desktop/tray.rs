use super::badge::Badge;
use hyperx_alpha::{Change, Mode, Monitor, Status, Update, i18n::Language, studio::Studio};
use std::sync::Mutex;
use tauri::{
    AppHandle, Manager, Wry,
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
};

type Item = MenuItem<Wry>;

pub(super) struct Tray {
    icon: tauri::tray::TrayIcon,
    menu: Menu<Wry>,
    show: Item,
    quit: Item,
    last: Mutex<Option<Display>>,
    status: Item,
    microphone: Item,
    voice: Item,
    sidetone: Item,
    timer: Submenu<Wry>,
    choices: Vec<Item>,
}

const TIMES: [u8; 4] = [0, 10, 20, 30];

fn minutes(n: u8, lang: Language) -> String {
    if n == 0 {
        lang.text("never").into()
    } else {
        lang.text("minutes").replace("{n}", &n.to_string())
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Display {
    lang: Language,
    badge: Option<Badge>,
    status: String,
    mic: &'static str,
    voice: Option<bool>,
    sidetone: Option<bool>,
    timer: Option<u8>,
    writable: bool,
}

impl Display {
    fn from_update(u: &Update, lang: Language) -> Self {
        let s = &u.state;
        let h = &s.headset;
        let status = if let Some(error) = u.error {
            lang.text(error).to_owned()
        } else if let Some(n) = h.battery {
            let mut label = lang.text("tray_battery").replace("{level}", &n.to_string());
            if h.charging == Some(true) {
                label.push_str(" · ");
                label.push_str(lang.text("charging"));
            }
            label
        } else {
            lang.text(s.status.message_key()).into()
        };
        let mic = lang.text(match (h.boom, h.muted) {
            (Some(false), _) => "tray_no_mic",
            (_, Some(true)) => "tray_mic_muted",
            (Some(true), Some(false)) if u.mixer.input.as_ref().is_some_and(|e| e.muted) => {
                "tray_mic_linux"
            }
            (Some(true), Some(false)) => "tray_mic_active",
            _ => "tray_mic_unknown",
        });
        let mut badge = Badge::from_headset(h);
        if u.mixer.input.as_ref().is_some_and(|e| e.muted)
            && let Some(icon) = &mut badge
        {
            icon.muted = true;
        }
        Self {
            lang,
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

// Both HID updates and language changes schedule a redraw. Read the
// latest state on the main thread so an older event cannot undo a switch.
pub(super) fn refresh(app: &AppHandle) {
    if app.try_state::<Tray>().is_none() {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let (Some(tray), Some(monitor), Some(studio)) = (
            handle.try_state::<Tray>(),
            handle.try_state::<Monitor>(),
            handle.try_state::<Studio>(),
        ) {
            tray.sync(Display::from_update(
                &monitor.current(),
                studio.current().language,
            ));
        }
    });
}

impl Tray {
    // The Linux status notifier caches submenu titles. Reinsert the same
    // submenu at its current position so the exported label updates too.
    fn relabel_timer(&self, lang: Language) -> tauri::Result<()> {
        self.timer.set_text(lang.text("auto_off"))?;
        if let Some(index) = self
            .menu
            .items()?
            .iter()
            .position(|item| item.id() == self.timer.id())
        {
            self.menu.remove(&self.timer)?;
            self.menu
                .insert(&self.timer, index)
                .or_else(|_| self.menu.append(&self.timer))?;
        }
        Ok(())
    }

    fn sync(&self, d: Display) {
        let mut previous = self.last.lock().unwrap();
        if previous.as_ref() == Some(&d) {
            return;
        }
        let lang = d.lang;
        if previous.as_ref().is_some_and(|old| old.lang != lang) {
            let _ = self.show.set_text(lang.text("open"));
            let _ = self.quit.set_text(lang.text("quit"));
            let _ = self.relabel_timer(lang);
        }
        if previous.as_ref().and_then(|last| last.badge) != d.badge {
            let image = d
                .badge
                .map(Badge::image)
                .or_else(|| self.status.app_handle().default_window_icon().cloned());
            let _ = self.icon.set_icon(image);
        }
        let _ = self.status.set_text(&d.status);
        let _ = self.microphone.set_text(d.mic);
        for (item, enable, disable, flag) in [
            (&self.voice, "voice_enable", "voice_disable", d.voice),
            (
                &self.sidetone,
                "sidetone_enable",
                "sidetone_disable",
                d.sidetone,
            ),
        ] {
            let _ = item.set_text(lang.text(if flag == Some(true) { disable } else { enable }));
            let _ = item.set_enabled(d.writable && flag.is_some());
        }
        let _ = self.timer.set_enabled(d.writable && d.timer.is_some());
        for (item, n) in self.choices.iter().zip(TIMES) {
            let mark = if d.timer == Some(n) { "✓  " } else { "" };
            let _ = item.set_text(format!("{mark}{}", minutes(n, lang)));
        }
        *previous = Some(d);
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

pub(super) fn create(app: &AppHandle, lang: Language) -> tauri::Result<Tray> {
    let item =
        |id: &str, label: &str, enabled| MenuItem::with_id(app, id, label, enabled, None::<&str>);
    let show = item("show", lang.text("open"), true)?;
    let quit = item("quit", lang.text("quit"), true)?;
    let status = item("status", lang.text("reading"), false)?;
    let microphone = item("microphone", lang.text("microphone"), false)?;
    let voice = item("voice", lang.text("voice_prompts"), false)?;
    let sidetone = item("sidetone", lang.text("sidetone"), false)?;
    let timer = Submenu::new(app, lang.text("auto_off"), false)?;
    let mut choices = Vec::new();
    for n in TIMES {
        let entry = item(&format!("timer-{n}"), &minutes(n, lang), true)?;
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
                .expect("embedded app icon")
                .clone(),
        )
        .menu(&menu)
        .on_menu_event(|app, event| handle(app, event.id().as_ref()))
        .build(app)?;
    Ok(Tray {
        icon,
        menu,
        show,
        quit,
        last: Mutex::new(None),
        status,
        microphone,
        voice,
        sidetone,
        timer,
        choices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyperx_alpha::{Mixer, battery::Notice, demo, i18n::catalogs};

    #[test]
    fn tray_and_alerts_follow_the_same_language() {
        let mut u = Update {
            version: "test",
            mode: Mode::Live,
            revision: 1,
            completed: 0,
            state: demo(),
            mixer: Mixer::default(),
            error: None,
        };
        for code in catalogs().keys() {
            let lang = Language::choice(code).unwrap();
            let d = Display::from_update(&u, lang);
            assert!(d.status.contains("75"));
            assert_eq!(d.mic, lang.text("tray_mic_active"));
            assert_eq!(minutes(0, lang), lang.text("never"));
            assert!(minutes(30, lang).contains("30"));
            assert!(Notice::Low(9).body(lang).contains('9'));
            assert!(!Notice::Low(9).body(lang).contains('{'));
            assert!(Notice::Full.body(lang).contains("100"));
            u.error = Some("err_link");
            assert_eq!(Display::from_update(&u, lang).status, lang.text("err_link"));
            u.error = None;
        }
    }
}
