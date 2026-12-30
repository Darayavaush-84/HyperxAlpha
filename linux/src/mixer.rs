//! PipeWire's Pulse server exposes KDE's volume scale and the real USB nodes.
//! Never address a default device, a monitor or an effect node.
use crate::{Snapshot, Status};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::Read,
    process::{Child, ChildStdout, Command, Stdio},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Endpoint {
    #[serde(skip)]
    name: String,
    pub serial: String,
    pub percent: u16,
    pub muted: bool,
    #[serde(skip)]
    channels: Vec<u64>,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mixer {
    pub output: Option<Endpoint>,
    pub input: Option<Endpoint>,
}

#[derive(Debug, Copy, Clone, Deserialize)]
#[serde(
    tag = "control",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Mix {
    Output(u8),
    Input(u8),
    SystemMute(bool),
}

impl Mix {
    pub(crate) fn mic(self) -> bool {
        !matches!(self, Self::Output(_))
    }

    fn validate(self, endpoint: &Endpoint, state: &Snapshot) -> Result<(), &'static str> {
        if matches!(self, Self::Output(101..) | Self::Input(101..)) {
            return Err("Volume fuori intervallo.");
        }
        if self.mic() {
            if state.headset.boom != Some(true) || state.headset.muted.is_none() {
                return Err("Controlla l’asta e il mute del microfono.");
            }
            // USB microphone volume may replay the USB mute bit on the radio.
            if !matches!(self, Self::SystemMute(true)) && state.headset.muted != Some(false) {
                return Err("Prima riattiva il microfono sulla cuffia.");
            }
            if matches!(self, Self::Input(_)) && endpoint.muted {
                return Err("Il microfono è silenziato in Linux.");
            }
        }
        Ok(())
    }

    fn command(self, ep: &Endpoint) -> Vec<String> {
        let op = match self {
            Self::Output(_) => "set-sink-volume",
            Self::Input(_) => "set-source-volume",
            Self::SystemMute(_) => "set-source-mute",
        };
        let mut args = vec![op.into(), ep.name.clone()];
        match self {
            Self::SystemMute(active) => args.push(u8::from(active).to_string()),
            Self::Output(n) | Self::Input(n) => {
                // Keep L/R balance instead of resetting both channels to the same value.
                let max = ep.channels.iter().max().copied().unwrap_or_default();
                let target = (65536 * u64::from(n) + 50) / 100;
                for v in &ep.channels {
                    args.push(
                        (target * v + max / 2)
                            .checked_div(max)
                            .unwrap_or(target)
                            .to_string(),
                    );
                }
            }
        }
        args
    }
}

fn pactl(args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("/usr/bin/timeout")
        .args(["-k", "0.3", "1.5", "/usr/bin/pactl"])
        .env("LC_ALL", "C")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}
fn endpoint(bytes: &[u8], mic: bool) -> Option<Endpoint> {
    let nodes: Vec<Value> = serde_json::from_slice(bytes).ok()?;
    let (prefix, class, stream) = if mic {
        ("alsa_input.usb-", "Audio/Source", "capture")
    } else {
        ("alsa_output.usb-", "Audio/Sink", "playback")
    };
    let mut matching = nodes.iter().filter(|n| {
        let p = &n["properties"];
        p["alsa.components"] == "USB03f0:098d"
            && p["device.bus"] == "usb"
            && p["device.class"] == "sound"
            && p["media.class"] == class
            && p["api.alsa.pcm.stream"] == stream
            && n["name"] == p["node.name"]
            && n["name"]
                .as_str()
                .is_some_and(|s| s.starts_with(prefix) && !s.ends_with(".monitor"))
    });
    let node = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let serial = node["properties"]["object.serial"].as_str()?;
    serial.parse::<u64>().ok()?;
    // Use the advertised channel order, never JSON object iteration order.
    let channels = node["channel_map"]
        .as_str()?
        .split(',')
        .map(|key| node["volume"][key.trim()]["value"].as_u64())
        .collect::<Option<Vec<_>>>()?;
    let max = *channels.iter().max()?;
    if channels.len() != if mic { 1 } else { 2 } || max > 0x7fff_ffff {
        return None;
    }
    Some(Endpoint {
        name: node["name"].as_str()?.to_owned(),
        serial: serial.to_owned(),
        percent: ((max * 100 + 32768) / 65536).min(u16::MAX as u64) as u16,
        muted: node["mute"].as_bool()?,
        channels,
    })
}
fn read(mic: bool) -> Option<Endpoint> {
    endpoint(
        &pactl(&["-f", "json", "list", if mic { "sources" } else { "sinks" }])?,
        mic,
    )
}

impl Mixer {
    pub(crate) fn read() -> Self {
        Self {
            output: read(false),
            input: read(true),
        }
    }
    pub(crate) fn demo() -> Self {
        let ep = |percent, serial: &str| {
            Some(Endpoint {
                name: "demo".into(),
                percent,
                serial: serial.into(),
                muted: false,
                channels: vec![],
            })
        };
        Self {
            output: ep(70, "1"),
            input: ep(90, "2"),
        }
    }
    pub(crate) fn validate(
        &self,
        change: Mix,
        serial: &str,
        generation: u64,
        state: &Snapshot,
    ) -> Result<(), &'static str> {
        if state.status != Status::Connected || state.generation != generation {
            return Err("Collegamento cambiato. Ricontrolla le cuffie.");
        }
        let ep = if change.mic() {
            &self.input
        } else {
            &self.output
        };
        let ep = ep
            .as_ref()
            .filter(|e| e.serial == serial)
            .ok_or("Dispositivo audio cambiato. Aggiorna il pannello.")?;
        change.validate(ep, state)
    }
    // Refresh Linux first. The caller must then drain radio events and recheck
    // the physical mute immediately before the single write.
    pub(crate) fn prepare(&mut self, change: Mix) -> Result<(), &'static str> {
        let slot = if change.mic() {
            &mut self.input
        } else {
            &mut self.output
        };
        let previous = slot.clone();
        *slot = read(change.mic());
        if slot.is_none() || *slot != previous {
            return Err("Il mixer è cambiato. Verifica i valori prima di riprovare.");
        }
        Ok(())
    }
    pub(crate) fn apply(
        &mut self,
        change: Mix,
        state: &Snapshot,
        demo: bool,
    ) -> Result<(), &'static str> {
        let mic = change.mic();
        let slot = if mic {
            &mut self.input
        } else {
            &mut self.output
        };
        let old = slot.as_mut().ok_or("Dispositivo audio non disponibile.")?;
        if demo {
            match change {
                Mix::SystemMute(b) => old.muted = b,
                Mix::Input(n) | Mix::Output(n) => old.percent = n.into(),
            }
            return Ok(());
        }
        let previous = slot.clone();
        let ep = slot.as_ref().ok_or("Dispositivo audio non disponibile.")?;
        change.validate(ep, state)?;
        let args = change.command(ep);
        let sent = pactl(&args.iter().map(String::as_str).collect::<Vec<_>>()).is_some();
        *slot = read(mic);
        let confirmed = previous
            .as_ref()
            .zip(slot.as_ref())
            .is_some_and(|(before, after)| {
                before.serial == after.serial
                    && match change {
                        Mix::SystemMute(b) => after.muted == b,
                        Mix::Input(n) | Mix::Output(n) => {
                            after.percent == u16::from(n) && after.muted == before.muted
                        }
                    }
            });
        if !sent || !confirmed {
            return Err("Modifica non confermata da Linux. Controlla il mixer.");
        }
        Ok(())
    }
}

/// A single idle subscription. List commands themselves generate client events,
/// so only sink/source changes trigger a refresh.
pub(crate) struct Subscription {
    child: Child,
    pub pipe: ChildStdout,
    partial: String,
}
impl Subscription {
    pub fn start() -> Option<Self> {
        let mut child = Command::new("/usr/bin/setpriv")
            .args(["--pdeathsig", "TERM", "/usr/bin/pactl", "subscribe"])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let pipe = child.stdout.take()?;
        Some(Self {
            child,
            pipe,
            partial: String::new(),
        })
    }
    pub fn changed(&mut self) -> Option<bool> {
        let mut buf = [0; 4096];
        let n = self.pipe.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        self.partial.push_str(&String::from_utf8_lossy(&buf[..n]));
        if self.partial.len() > 8192 {
            self.partial.clear();
            return Some(true);
        }
        let Some(end) = self.partial.rfind('\n') else {
            return Some(false);
        };
        let changed = self.partial[..end]
            .lines()
            .any(|l| l.contains(" on sink #") || l.contains(" on source #"));
        self.partial.drain(..=end);
        Some(changed)
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn node() -> Value {
        json!({"name":"alsa_output.usb-HyperX","mute":false,
          "channel_map":"front-left,front-right",
          "volume":{"front-right":{"value":16384},"front-left":{"value":32768}},
          "properties":{"alsa.components":"USB03f0:098d","device.bus":"usb","device.class":"sound","media.class":"Audio/Sink","api.alsa.pcm.stream":"playback","node.name":"alsa_output.usb-HyperX","object.serial":"43"}})
    }
    #[test]
    fn exact_target_and_channel_order() {
        let n = node();
        let data = json!([n]).to_string();
        let ep = endpoint(data.as_bytes(), false).unwrap();
        assert_eq!(ep.percent, 50);
        assert!(endpoint(data.as_bytes(), true).is_none());
        assert_eq!(
            Mix::Output(70).command(&ep),
            [
                "set-sink-volume",
                "alsa_output.usb-HyperX",
                "45875",
                "22938"
            ]
        );
        assert!(endpoint(json!([n, n]).to_string().as_bytes(), false).is_none());
        for key in [
            "alsa.components",
            "device.bus",
            "device.class",
            "media.class",
            "api.alsa.pcm.stream",
            "node.name",
            "object.serial",
        ] {
            let mut other = n.clone();
            other["properties"][key] = Value::Null;
            assert!(
                endpoint(json!([other]).to_string().as_bytes(), false).is_none(),
                "{key}"
            );
        }
    }
    #[test]
    fn no_mic_volume_when_muted_unknown_or_removed() {
        let mut s = crate::demo();
        let mut m = Mixer::demo();
        let g = s.generation;
        assert!(m.validate(Mix::Input(100), "2", g, &s).is_ok());
        assert!(m.validate(Mix::Input(101), "2", g, &s).is_err());
        assert!(m.validate(Mix::Input(0), "1", g, &s).is_err());
        assert!(m.validate(Mix::Output(50), "1", g + 1, &s).is_err());
        for value in [Some(true), None] {
            s.headset.muted = value;
            assert!(m.validate(Mix::Input(20), "2", g, &s).is_err());
            assert!(m.validate(Mix::SystemMute(false), "2", g, &s).is_err());
            assert!(m.validate(Mix::Output(20), "1", g, &s).is_ok());
        }
        s.headset.muted = Some(false);
        m.input.as_mut().unwrap().muted = true;
        assert!(m.validate(Mix::Input(20), "2", g, &s).is_err());
        assert!(m.validate(Mix::SystemMute(false), "2", g, &s).is_ok());
        s.headset.boom = Some(false);
        assert!(m.validate(Mix::SystemMute(false), "2", g, &s).is_err());
    }
}

#[test]
#[ignore = "solo nel server Pulse privato di tests/desktop_lab.py"]
fn isolated_mixer() {
    use rustix::event::{PollFd, PollFlags};
    use std::{
        env,
        time::{Duration, Instant},
    };
    let root = env::var("HOME").unwrap();
    assert_eq!(
        env::var("PULSE_SERVER").unwrap(),
        format!("unix:{root}/pulse/native")
    );
    assert_eq!(env::var("PIPEWIRE_REMOTE").unwrap(), "hyperx-alpha-lab");
    assert_eq!(env::var("XDG_RUNTIME_DIR").unwrap(), root);
    let s = crate::demo();
    let mut watch = Subscription::start().unwrap();
    let mut m = Mixer::read();
    assert_eq!(
        m.input.as_ref().unwrap().name,
        "alsa_input.usb-HyperX-test.mono"
    );
    assert_eq!(
        m.output.as_ref().unwrap().name,
        "alsa_output.usb-HyperX-test.stereo"
    );
    for change in [
        Mix::Output(66),
        Mix::Input(37),
        Mix::SystemMute(true),
        Mix::SystemMute(false),
    ] {
        m.prepare(change).unwrap();
        m.apply(change, &s, false).unwrap();
    }
    assert_eq!(m.output.unwrap().percent, 66);
    assert_eq!(m.input.unwrap().percent, 37);
    let end = Instant::now() + Duration::from_secs(2);
    loop {
        let mut fds = [PollFd::new(&watch.pipe, PollFlags::IN)];
        assert_ne!(
            crate::device::wait_for(&mut fds, end.saturating_duration_since(Instant::now()))
                .unwrap(),
            0
        );
        if watch.changed().unwrap() {
            break;
        }
    }
}
