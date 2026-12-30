#![forbid(unsafe_code)]
use hyperx_alpha::{Mode, Monitor, Snapshot, Status, i18n::Language, scan, studio::saved_language};
use std::io::{self, Write};
use std::sync::mpsc;
#[cfg(feature = "desktop")]
mod desktop;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn describe(s: &Snapshot, lang: Language) -> String {
    let flag = |value| {
        lang.text(match value {
            Some(true) => "yes",
            Some(false) => "no",
            None => "na",
        })
    };
    let mut lines = vec![lang.text(s.status.message_key()).to_owned()];
    let mut line = |key: &str, value: &str| lines.push(format!("{:<26} {value}", lang.text(key)));
    if let Some(v) = &s.receiver_firmware {
        line("firmware", v);
    }
    if let Some(c) = &s.cable {
        line(
            "usb_headset",
            &format!("{}  {}", c.product, c.revision.as_deref().unwrap_or("?")),
        );
    }
    if s.status == Status::Connected {
        let h = &s.headset;
        line(
            "battery",
            &h.battery
                .map(|n| format!("{n}%"))
                .unwrap_or_else(|| "?".into()),
        );
        line("charging", flag(h.charging));
        line("boom", flag(h.boom));
        line("physical_mute", flag(h.muted));
        line("sidetone", flag(h.sidetone));
        line(
            "sidetone_level",
            &h.level.map(|n| n.to_string()).unwrap_or_else(|| "?".into()),
        );
        line("voice_prompts", flag(h.voice));
        line(
            "auto_off",
            &match h.timer {
                None => "?".into(),
                Some(0) => lang.text("never").to_owned(),
                Some(n) => lang.text("minutes").replace("{n}", &n.to_string()),
            },
        );
    }
    lines.join("\n")
}

fn watch() -> io::Result<()> {
    let (tx, rx) = mpsc::sync_channel(4);
    let _monitor = Monitor::start(Mode::ReadOnly, move |u| {
        let _ = tx.send(u.state.clone());
    })?;
    let mut out = io::stdout().lock();
    for state in rx {
        writeln!(out, "{}", serde_json::to_string(&state)?)?;
    }
    Ok(())
}

fn help() {
    let lang = saved_language();
    println!("HyperX Alpha {VERSION}");
    for (flag, key) in [
        ("--status", "cli_status"),
        ("--json", "cli_json"),
        ("--watch", "cli_watch"),
        ("--version", "cli_version"),
        #[cfg(feature = "desktop")]
        ("", "cli_open"),
        #[cfg(feature = "desktop")]
        ("--read-only", "desktop_readonly"),
        #[cfg(feature = "desktop")]
        ("--demo", "cli_demo"),
        #[cfg(feature = "desktop")]
        ("--tray", "desktop_tray"),
    ] {
        println!("  {flag:<16}{}", lang.text(key));
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--version"] => println!("HyperX Alpha {VERSION}"),
        ["--status"] | ["--json"] => {
            let state = scan();
            if args[0] == "--json" {
                println!("{}", serde_json::to_string(&state).unwrap());
            } else {
                println!("{}", describe(&state, saved_language()));
            }
            if !matches!(state.status, Status::Connected | Status::Disconnected) {
                return ExitCode::FAILURE;
            }
        }
        ["--help"] | ["-h"] => help(),
        ["--watch"] => {
            if let Err(e) = watch()
                && e.kind() != io::ErrorKind::BrokenPipe
            {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
        }
        #[cfg(feature = "desktop")]
        [] | ["--demo"] | ["--read-only"] | ["--tray"] => {
            let mode = match args.first() {
                Some(&"--demo") => Mode::Demo,
                Some(&"--read-only") => Mode::ReadOnly,
                _ => Mode::Live,
            };
            if let Err(e) = desktop::run(mode, args == ["--tray"]) {
                eprintln!("{} {e}", saved_language().text("cli_launch"));
                return ExitCode::FAILURE;
            }
        }
        #[cfg(not(feature = "desktop"))]
        [] => help(),
        _ => {
            eprintln!("{}", saved_language().text("cli_invalid"));
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
