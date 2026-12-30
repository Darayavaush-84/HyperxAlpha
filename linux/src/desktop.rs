mod badge;
mod tray;

use hyperx_alpha::{
    Change, Mix, Mode, Monitor, Update,
    dsp::{self, Profile},
    studio::{Edit, Studio, View},
};
use std::io;
use std::os::{
    linux::net::SocketAddrExt,
    unix::net::{SocketAddr, UnixListener, UnixStream},
};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder};

#[tauri::command]
fn snapshot(monitor: tauri::State<'_, Monitor>) -> Update {
    monitor.current()
}

#[tauri::command]
fn refresh(monitor: tauri::State<'_, Monitor>) -> Result<(), &'static str> {
    monitor.refresh()
}

#[tauri::command]
fn configure(
    monitor: tauri::State<'_, Monitor>,
    setting: Change,
    generation: u64,
) -> Result<(), &'static str> {
    monitor.change(setting, generation)
}

#[tauri::command]
fn mixer(
    monitor: tauri::State<'_, Monitor>,
    setting: Mix,
    serial: String,
    generation: u64,
) -> Result<(), &'static str> {
    monitor.mix(setting, serial, generation)
}

#[tauri::command]
fn studio_snapshot(studio: tauri::State<'_, Studio>) -> (View, Vec<Profile>) {
    (studio.current(), dsp::presets())
}

#[tauri::command]
async fn studio_change(studio: tauri::State<'_, Studio>, edit: Edit) -> Result<View, String> {
    let link = studio.link.clone();
    tauri::async_runtime::spawn_blocking(move || link.change(edit))
        .await
        .map_err(|_| "Servizio audio interrotto.")?
}

#[tauri::command]
fn minimize_to_tray(window: WebviewWindow) -> Result<(), &'static str> {
    if window.app_handle().tray_by_id("alpha").is_none() {
        return Err("Area di notifica non disponibile.");
    }
    // Release the web process when explicitly going to the tray. The normal
    // window close action still quits the app, as does the tray's Exit item.
    let tray_only = window.state::<AtomicBool>();
    tray_only.store(true, Ordering::Release);
    window.destroy().map_err(|_| {
        tray_only.store(false, Ordering::Release);
        "Impossibile ridurre la finestra."
    })
}

fn show(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("main") {
        window.show()?;
        window.unminimize()?;
        window.set_focus()?;
        let _ = window.emit("alpha-state", app.state::<Monitor>().current());
    } else {
        WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?.build()?;
    }
    Ok(())
}

// The socket has no filesystem entry. A second launch only focuses the first
// window. No settings or device requests can be passed over this channel.
fn single_instance(mode: Mode, hidden: bool) -> io::Result<Option<UnixListener>> {
    let uid = rustix::process::getuid().as_raw();
    let address = SocketAddr::from_abstract_name(format!("local.hyperx.alpha.{uid}.{mode:?}"))?;
    match UnixListener::bind_addr(&address) {
        Ok(listener) => Ok(Some(listener)),
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
            if !hidden {
                UnixStream::connect_addr(&address)?;
            }
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

pub fn run(mode: Mode, hidden: bool) -> Result<(), Box<dyn std::error::Error>> {
    let Some(listener) = single_instance(mode, hidden)? else {
        return Ok(());
    };
    tauri::Builder::default()
        .manage(AtomicBool::new(false))
        .invoke_handler(tauri::generate_handler![
            snapshot,
            refresh,
            configure,
            mixer,
            studio_snapshot,
            studio_change,
            minimize_to_tray
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let tray = if mode == Mode::Demo {
                None
            } else {
                Some(tray::create(&handle)?)
            };
            let output = handle.clone();
            let studio = Studio::start(mode, move |view| {
                let _ = output.emit("alpha-studio", view);
            })?;
            let link = studio.link.clone();
            app.manage(studio);
            let mut last = None;
            let monitor = Monitor::desktop(mode, move |update| {
                link.observe(&update.state);
                let _ = handle.emit("alpha-state", update);
                if let Some(t) = &tray {
                    let display = tray::Display::from_update(update);
                    if last.as_ref() != Some(&display) {
                        t.sync(&display, last.as_ref());
                        last = Some(display);
                    }
                }
            })?;
            app.manage(monitor);
            if !hidden {
                show(app.handle())?;
            }
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("hyperx-activation".into())
                .spawn(move || {
                    for request in listener.incoming() {
                        if request.is_err() {
                            break;
                        }
                        let app = handle.clone();
                        if handle
                            .run_on_main_thread(move || {
                                let _ = show(&app);
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })?;
            Ok(())
        })
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit)
                && let Some(studio) = app.try_state::<Studio>()
            {
                studio.stop();
            }
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = event
                && app.state::<AtomicBool>().swap(false, Ordering::AcqRel)
            {
                api.prevent_exit();
            }
        });
    Ok(())
}
