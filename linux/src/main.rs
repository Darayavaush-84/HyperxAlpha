#![forbid(unsafe_code)]
use hyperx_alpha::{Mode, Monitor, Snapshot, Status, scan};
use std::io::{self, Write};
use std::sync::mpsc;
#[cfg(feature = "desktop")]
mod desktop;
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn flag(b: Option<bool>) -> &'static str {
    match b {
        None => "?",
        Some(true) => "sì",
        Some(false) => "no",
    }
}

fn describe(s: &Snapshot) -> String {
    let mut lines = vec![s.status.label().to_string()];
    if let Some(v) = &s.receiver_firmware {
        lines.push(format!("Firmware ricevitore    {v}"));
    }
    if let Some(c) = &s.cable {
        lines.push(format!(
            "Cuffia USB-C           {}  {}",
            c.product,
            c.revision.as_deref().unwrap_or("?")
        ));
    }
    if s.status == Status::Connected {
        let h = &s.headset;
        lines.push(format!(
            "Batteria               {}",
            h.battery
                .map(|b| format!("{b}%"))
                .unwrap_or_else(|| "?".into())
        ));
        lines.push(format!("In carica              {}", flag(h.charging)));
        lines.push(format!("Asta inserita          {}", flag(h.boom)));
        lines.push(format!("Mute fisico            {}", flag(h.muted)));
        lines.push(format!("Ritorno voce           {}", flag(h.sidetone)));
        lines.push(format!(
            "Livello di ritorno     {}",
            h.level.map(|n| n.to_string()).unwrap_or_else(|| "?".into())
        ));
        lines.push(format!("Annunci vocali         {}", flag(h.voice)));
        lines.push(format!(
            "Spegnimento automatico {}",
            match h.timer {
                None => "?".to_string(),
                Some(0) => "Mai".to_string(),
                Some(n) => format!("{n} min"),
            }
        ));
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
    println!(
        "HyperX Alpha {VERSION}
  --status        Leggi una volta lo stato delle cuffie
  --json          Leggi lo stato in JSON
  --watch         Osserva gli stati in JSON finché non premi Ctrl+C
  --version       Mostra la versione"
    );
    #[cfg(feature = "desktop")]
    println!(
        "  senza opzioni   Apri il pannello delle cuffie
  --read-only     Apri il pannello senza comandi di modifica
  --demo          Prova il pannello senza collegarti al dispositivo
  --tray          Avvia nell’area di notifica"
    );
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
                println!("{}", describe(&state));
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
                eprintln!("Impossibile avviare HyperX Alpha. {e}");
                return ExitCode::FAILURE;
            }
        }
        #[cfg(not(feature = "desktop"))]
        [] => help(),
        _ => {
            eprintln!("Opzione non valida. Usa --help.");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
