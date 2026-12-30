//! One fixed bus. Changing modes never detaches a running player.
use super::{Names, Target};
use crate::dsp::{CENTERS_HZ, Q, RATE_HZ, RenderPlan, Spatial};
use serde_json::{Value, json};

pub(super) const KEMAR: &str = "/usr/share/libmysofa/MIT_KEMAR_normal_pinna.sofa";
pub(super) const LIMITER: &str = "/usr/lib/ladspa/fast_lookahead_limiter_1913.so";
pub(super) const PORTS: [&str; 8] = ["FL", "FR", "FC", "LFE", "RL", "RR", "SL", "SR"];
const SURROUND: [&str; 4] = ["RL", "RR", "SL", "SR"];
// First arrival and diffusion delay, in frames at RATE_HZ, in SURROUND order.
// Tuned with centered and uncorrelated signals through the KEMAR responses.
const DELAYS: [(u16, u16); 4] = [(486, 193), (676, 272), (352, 103), (213, 139)];
const FEEDBACK: f64 = 0.60;

fn seconds(frames: u16) -> f64 {
    // The delay node truncates to whole frames after converting to f32.
    (f64::from(frames) + 0.25) / f64::from(RATE_HZ)
}

pub(super) fn channels(mode: Spatial) -> u8 {
    match mode {
        Spatial::Stereo => 2,
        Spatial::Surround51 => 6,
        Spatial::Surround71 => 8,
    }
}

// Discrete rear and side channels use KEMAR regardless of the ambience knob.
// The front pair also supplies a separate, optional early reflection field.
struct Mix {
    angles: [u16; 4],
    speaker: [f64; 2],
    reflection: [f64; 2],
    direct: [f64; 7],
}
impl Mix {
    fn new(plan: &RenderPlan) -> Self {
        let amount = f64::from(plan.ambience) / 100.;
        let (angles, speaker, room, energy) = match plan.spatial {
            Spatial::Stereo => ([110, 250, 110, 250], [0.53, 0.53], [0., 0.], 0.),
            Spatial::Surround51 => ([110, 250, 110, 250], [0.53, 0.53], [0.75, 0.], 1.03),
            Spatial::Surround71 => ([150, 210, 90, 270], [0.90, 0.48], [0.50, 0.89], 2.00),
        };
        // Approximate constant power where the room contributes. Subtract
        // only a fraction of the band-pass signal from the direct front, so
        // bass, treble and the discrete channels don't get a broadband cut.
        let dry = (1. + energy * amount * amount).sqrt().recip();
        let stereo = plan.spatial == Spatial::Stereo;
        let fold = if stereo { 0.5 } else { 0. };
        Self {
            angles,
            speaker,
            reflection: room.map(|gain| gain * amount * dry),
            // Same front, room band, center, LFE, rear, side, spatial bus.
            direct: [
                1.,
                dry - 1.,
                std::f64::consts::FRAC_1_SQRT_2,
                0.35,
                fold,
                fold,
                if stereo { 0. } else { 1. },
            ],
        }
    }

    fn feed(&self, pair: usize) -> [f64; 3] {
        // Explicit all-pass mix. The feedback-only delay is z^-d/(1-a*z^-d).
        // Adding the early tap gives (z^-d - a)/(1 - a*z^-d).
        let gain = self.reflection[pair];
        [
            self.speaker[pair],
            -gain * FEEDBACK,
            gain * (1. - FEEDBACK * FEEDBACK),
        ]
    }
}

fn scale(plan: &RenderPlan) -> f64 {
    10.0_f64.powf(plan.preamp_db / 20.)
}

/// Include every variable control in readback, even while the stereo path is selected.
pub(super) fn controls(plan: &RenderPlan) -> Vec<(String, f64)> {
    let mut params = Vec::new();
    let mix = Mix::new(plan);
    for (i, p) in SURROUND.iter().enumerate() {
        params.push((format!("{p}:Azimuth"), mix.angles[i].into()));
        for (port, gain) in mix.feed(i / 2).into_iter().enumerate() {
            params.push((format!("feed{p}:Gain {}", port + 1), gain));
        }
        params.push((format!("early{p}:Delay (s)"), seconds(DELAYS[i].0)));
        params.push((format!("diffuse{p}:Delay (s)"), seconds(DELAYS[i].1)));
        params.push((format!("diffuse{p}:Feedback"), FEEDBACK));
    }
    for side in ['L', 'R'] {
        for (i, v) in mix.direct.iter().enumerate() {
            params.push((format!("bus{side}:Gain {}", i + 1), *v));
        }
        params.push((format!("pre{side}:Mult"), scale(plan)));
        for (i, gain) in plan.gains_db.iter().enumerate() {
            params.push((format!("eq{side}{i}:Gain"), *gain));
        }
    }
    params
}

#[derive(Default)]
struct Graph {
    nodes: Vec<Value>,
    links: Vec<Value>,
    inputs: Vec<String>,
    outputs: Vec<String>,
}
impl Graph {
    fn builtin(&mut self, label: &str, name: &str, control: Value) {
        self.nodes
            .push(json!({"type":"builtin","label":label,"name":name,"control":control}));
    }
    fn connect(&mut self, from: String, to: String) {
        self.links.push(json!({"output":from,"input":to}));
    }
    fn mixer(&mut self, name: &str, ports: &[String], gains: &[f64]) {
        assert_eq!(ports.len(), gains.len());
        let mut control = json!({});
        for (i, (port, gain)) in ports.iter().zip(gains).enumerate() {
            control[format!("Gain {}", i + 1)] = json!(gain);
            self.connect(port.clone(), format!("{name}:In {}", i + 1));
        }
        self.builtin("mixer", name, control);
    }

    fn sources(&mut self, mix: &Mix) {
        for port in PORTS {
            let name = format!("in{port}");
            if port == "LFE" {
                self.builtin(
                    "bq_lowpass",
                    &name,
                    json!({"Freq":120.,"Q":std::f64::consts::FRAC_1_SQRT_2,"Gain":0.}),
                );
            } else {
                self.builtin("copy", &name, json!({}));
            }
            self.inputs.push(format!("{name}:In"));
        }
        // A centered voice is present in both front channels. Don't
        // subtract them here or its spatial cues disappear.
        for side in ['L', 'R'] {
            self.builtin(
                "bq_bandpass",
                &format!("room{side}"),
                json!({"Freq":1100.,"Q":0.16,"Gain":0.}),
            );
            self.connect(format!("inF{side}:Out"), format!("room{side}:In"));
        }
        for (i, p) in SURROUND.iter().enumerate() {
            let side = if i % 2 == 0 { 'L' } else { 'R' };
            // Separate first arrivals at each ear. A short all-pass section
            // spreads each reflection over time without a comb EQ on that path.
            let (delay, spread) = DELAYS[i];
            self.nodes.push(
                json!({"type":"builtin","name":format!("early{p}"),"label":"delay",
                "config":{"max-delay":0.025},"control":{"Delay (s)":seconds(delay)}}),
            );
            self.nodes.push(
                json!({"type":"builtin","name":format!("diffuse{p}"),"label":"delay",
                "config":{"max-delay":0.010},
                "control":{"Delay (s)":seconds(spread),"Feedback":FEEDBACK}}),
            );
            self.connect(format!("room{side}:Out"), format!("early{p}:In"));
            self.connect(format!("early{p}:Out"), format!("diffuse{p}:In"));
            self.mixer(
                &format!("feed{p}"),
                &[
                    format!("in{p}:Out"),
                    format!("early{p}:Out"),
                    format!("diffuse{p}:Out"),
                ],
                &mix.feed(i / 2),
            );
            self.nodes
                .push(json!({"type":"sofa","label":"spatializer","name":p,
                "config":{"filename":KEMAR,"blocksize":128,"gain":1.0},
                "control":{"Azimuth":mix.angles[i],"Elevation":0.0,"Radius":1.4}}));
            self.connect(format!("feed{p}:Out"), format!("{p}:In"));
        }
    }

    fn render(&mut self, side: char, mix: &Mix, plan: &RenderPlan) {
        let mut prev = format!("wet{side}");
        self.mixer(
            &prev,
            &SURROUND.map(|p| format!("{p}:Out {side}")),
            &[1.; 4],
        );
        // Compensation for the distributed MIT KEMAR model only.
        for (i, (kind, hz, q, gain)) in [
            ("bq_lowshelf", 75., 0.707, 16.),
            ("bq_lowshelf", 1000., 0.707, 8.),
            ("bq_peaking", 2250., 2.4, -12.),
            ("bq_peaking", 3500., 2.6, -6.5),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("shape{side}{i}");
            self.builtin(kind, &name, json!({"Freq":hz,"Q":q,"Gain":gain}));
            self.connect(format!("{prev}:Out"), format!("{name}:In"));
            prev = name;
        }
        self.mixer(
            &format!("bus{side}"),
            &[
                format!("inF{side}:Out"),
                format!("room{side}:Out"),
                "inFC:Out".into(),
                "inLFE:Out".into(),
                format!("inR{side}:Out"),
                format!("inS{side}:Out"),
                format!("{prev}:Out"),
            ],
            &mix.direct,
        );
        prev = format!("pre{side}");
        self.builtin("linear", &prev, json!({"Mult":scale(plan),"Add":0.}));
        self.connect(format!("bus{side}:Out"), format!("{prev}:In"));
        for (i, hz) in CENTERS_HZ.into_iter().enumerate() {
            let name = format!("eq{side}{i}");
            self.builtin(
                "bq_peaking",
                &name,
                json!({"Freq":hz,"Gain":plan.gains_db[i],"Q":Q}),
            );
            self.connect(format!("{prev}:Out"), format!("{name}:In"));
            prev = name;
        }
        let ch = if side == 'L' { 1 } else { 2 };
        self.connect(format!("{prev}:Out"), format!("limit:Input {ch}"));
        let guard = format!("ceiling{side}");
        self.builtin("clamp", &guard, json!({"Min":-0.98,"Max":0.98}));
        self.connect(format!("limit:Output {ch}"), format!("{guard}:In"));
        self.outputs.push(format!("{guard}:Out"));
    }

    fn build(plan: &RenderPlan) -> Value {
        let mut graph = Self::default();
        let mix = Mix::new(plan);
        graph.sources(&mix);
        // Stereo-linked lookahead catches sums without a permanent gain cut.
        graph.nodes.push(json!({"type":"ladspa","name":"limit","plugin":LIMITER,
            "label":"fastLookaheadLimiter","control":{"Input gain (dB)":0.0,"Limit (dB)":-0.2,"Release time (s)":0.12}}));
        graph.render('L', &mix, plan);
        graph.render('R', &mix, plan);
        json!({"nodes":graph.nodes,"links":graph.links,"inputs":graph.inputs,"outputs":graph.outputs})
    }
}

pub(super) fn config(plan: &RenderPlan, target: &Target, names: &Names) -> String {
    json!({
        "node.description":"HyperX Alpha","media.name":"HyperX Alpha","audio.rate":RATE_HZ,
        "filter.graph":Graph::build(plan),
        "capture.props":{
            "node.name":names.input,"media.class":"Audio/Sink","audio.channels":PORTS.len(),"audio.position":PORTS,
            "filter.smart":true,"filter.smart.name":"hyperx-alpha","filter.smart.targetable":false,
            "filter.smart.target":{"node.name":target.name,"object.serial":target.serial},"priority.session":1
        },
        "playback.props":{
            "node.name":names.output,"audio.channels":2,"audio.position":["FL","FR"],
            "target.object":target.serial,"node.passive":true,"node.dont-fallback":true,"node.dont-move":true,
            "node.dont-reconnect":true,"stream.dont-remix":true
        }
    }).to_string()
}
