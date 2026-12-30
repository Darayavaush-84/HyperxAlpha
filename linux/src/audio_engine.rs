//! Playback effects owned by the long-lived studio worker. A WirePlumber
//! smart filter follows streams already targeting the receiver. No global
//! default, stream preference or mixer setting needs to be changed/restored.
mod graph;
mod pipewire;

use crate::dsp::{AudioSettings, RenderPlan};
use serde::Serialize;
use std::{
    path::Path,
    process::{self, Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct EngineStatus {
    pub active: bool,
    pub channels: u8,
    pub source_channels: Option<u8>,
    pub target: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, PartialEq)]
struct Target {
    id: u64,
    name: String,
    serial: u64,
}

struct Names {
    input: String,
    output: String,
}

impl Names {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let base = format!("hyperx-alpha.{}.{id}", process::id());
        Self {
            input: format!("{base}.input"),
            output: format!("{base}.output"),
        }
    }
}

struct Filter {
    child: Child,
    names: Names,
    target: Target,
    plan: RenderPlan,
    source_channels: Option<u8>,
}

impl Filter {
    fn start(plan: RenderPlan) -> Result<Self, String> {
        if !Path::new(graph::KEMAR).is_file() {
            return Err("Modello audio spaziale MIT KEMAR assente. Controlla libmysofa.".into());
        }
        if !Path::new(graph::LIMITER).is_file() {
            return Err("Limitatore non disponibile. Controlla swh-plugins.".into());
        }
        let objects = pipewire::snapshot()?;
        let target = pipewire::discover(&objects)?;
        if objects
            .iter()
            .any(|o| o["info"]["props"]["filter.smart.name"] == "hyperx-alpha")
        {
            return Err("È già attivo un filtro HyperX Alpha.".into());
        }
        let names = Names::new();
        // -m keeps the module inside the client. A crash of the owning worker
        // also kills this child, so no persistent server module can be orphaned.
        let child = Command::new("/usr/bin/setpriv")
            .args([
                "--pdeathsig",
                "KILL",
                "--",
                "/usr/bin/pw-cli",
                "-m",
                "load-module",
                "libpipewire-module-filter-chain",
            ])
            .arg(graph::config(&plan, &target, &names))
            .env("LC_ALL", "C")
            .env_remove("PIPEWIRE_NODE")
            .env_remove("PIPEWIRE_PROPS")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Impossibile avviare il filtro PipeWire.")?;
        let mut filter = Self {
            child,
            names,
            target,
            plan,
            source_channels: None,
        };
        filter.verify(Duration::from_secs(3))?;
        Ok(filter)
    }

    fn verify(&mut self, timeout: Duration) -> Result<(), String> {
        let until = Instant::now() + timeout;
        loop {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return Err("Il filtro PipeWire si è chiuso.".into());
            }
            let objects = pipewire::snapshot()?;
            if pipewire::discover(&objects)? != self.target {
                return Err("L’uscita HyperX è cambiata.".into());
            }
            if pipewire::routed(&objects, &self.names, &self.target, &self.plan) {
                self.source_channels = pipewire::source_channels(&objects, &self.names.input);
                return Ok(());
            }
            if Instant::now() >= until {
                return Err(
                    "Filtro non confermato sull’uscita HyperX. Controlla PipeWire e WirePlumber."
                        .into(),
                );
            }
            thread::sleep(Duration::from_millis(30));
        }
    }

    fn close(&mut self) -> Result<(), String> {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            if self.child.kill().is_err() && !matches!(self.child.try_wait(), Ok(Some(_))) {
                return Err("Impossibile chiudere il filtro PipeWire.".into());
            }
            self.child
                .wait()
                .map_err(|_| "Chiusura del filtro non confermata.")?;
        }
        Ok(())
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[derive(Default)]
pub struct Engine {
    filter: Option<Filter>,
    error: Option<String>,
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply from a single long-lived worker. Linux parent-death notification
    /// is scoped to the thread that starts the filter. Only an explicit stop detaches a running player.
    pub fn apply(&mut self, plan: Option<&RenderPlan>) -> Result<EngineStatus, String> {
        let Some(plan) = plan.copied() else {
            self.stop()?;
            return Ok(self.summary());
        };
        let check = AudioSettings {
            enabled: true,
            spatial: plan.spatial,
            ambience: plan.ambience,
            profile: String::new(),
            gains_db: plan.gains_db,
            ..Default::default()
        };
        if check.plan() != plan {
            return Err("Piano audio non valido o compensazione incoerente.".into());
        }
        if plan.bypass() && self.filter.is_none() {
            self.stop()?;
            return Ok(self.summary());
        }
        if let Err(message) = self.reconfigure(plan) {
            self.filter = None;
            self.error = Some(message.clone());
            return Err(message);
        }
        self.error = None;
        Ok(self.summary())
    }

    fn reconfigure(&mut self, plan: RenderPlan) -> Result<(), String> {
        if let Some(filter) = &mut self.filter {
            if filter.plan != plan {
                pipewire::change(&filter.names, &filter.plan, &plan)?;
                filter.plan = plan;
            }
            return filter.verify(Duration::from_secs(2));
        }
        self.filter = Some(Filter::start(plan)?);
        Ok(())
    }

    fn summary(&self) -> EngineStatus {
        match &self.filter {
            Some(filter) => EngineStatus {
                active: true,
                channels: graph::channels(filter.plan.spatial),
                source_channels: filter.source_channels,
                target: Some(filter.target.name.clone()),
                error: None,
            },
            None => EngineStatus {
                error: self.error.clone(),
                ..Default::default()
            },
        }
    }

    /// A client may remain alive after unplugging destroys its filter nodes.
    /// Check the two actual links and the controls on periodic health checks.
    pub fn status(&mut self) -> EngineStatus {
        if let Some(filter) = &mut self.filter
            && let Err(message) = filter.verify(Duration::from_secs(2))
        {
            self.filter = None;
            self.error = Some(message);
        }
        self.summary()
    }

    pub fn stop(&mut self) -> Result<(), String> {
        if let Some(mut filter) = self.filter.take() {
            filter.close()?;
        }
        self.error = None;
        Ok(())
    }
}
