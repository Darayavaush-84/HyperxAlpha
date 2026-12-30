//! Device-independent playback settings. Names never enter the PipeWire graph.
//! Only a numeric RenderPlan crosses the boundary to the audio backend.
use serde::{Deserialize, Serialize};

pub const CENTERS_HZ: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const Q: f64 = std::f64::consts::SQRT_2;
pub const RATE_HZ: u32 = 48_000;
pub const MAX_PROFILES: usize = 32;
pub const MAX_NAME_CHARS: usize = 40;
pub type Gains = [f64; 10];
type Check = Result<(), &'static str>;

// Cloud Alpha Wireless, NGENUITY Legacy 2.39.0.0. The helper truncates
// normalized gain * 100. The GEQ float control uses 0.1 per integer step.
// Linux uses those values as dB. Acoustic equivalence is unverified.
#[rustfmt::skip]
const FACTORY: [(&str, Gains); 8] = [
    ("Flat",         [0.0; 10]),
    ("Balanced",     [0.0, 0.0, 0.0, 0.0, 0.0, 4.3, 0.0, 4.3, 0.0, 0.0]),
    ("Gaming",       [1.0, -1.4, -1.4, 0.8, 2.0, 3.4, 4.3, 2.5, 0.0, -2.7]),
    ("Voice Chat",   [-8.4, -4.4, -1.0, 3.9, 7.1, 10.0, 5.6, 1.3, -7.4, -8.8]),
    ("Bass Boost",   [4.0, 4.0, 1.7, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Bass Cut",     [-3.8, -3.8, -1.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble Boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.8, 4.5, 4.7, 2.2]),
    ("Treble Cut",   [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -2.1, -4.8, -4.8, -2.5]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub gains_db: Gains,
}

pub fn presets() -> Vec<Profile> {
    FACTORY
        .iter()
        .map(|&(name, gains_db)| Profile {
            name: name.into(),
            gains_db,
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spatial {
    #[default]
    #[serde(rename = "stereo")]
    Stereo,
    #[serde(rename = "5.1")]
    Surround51,
    #[serde(rename = "7.1")]
    Surround71,
}

// Also used when opening an existing configuration from 0.2.2 or earlier.
fn default_ambience() -> u8 {
    70
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioSettings {
    /// Equalization and spatial audio can be enabled independently.
    pub enabled: bool,
    pub spatial: Spatial,
    #[serde(default = "default_ambience")]
    pub ambience: u8,
    /// Empty when the curve has been edited but not saved.
    pub profile: String,
    pub gains_db: Gains,
    pub custom: Vec<Profile>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            spatial: Spatial::Stereo,
            ambience: default_ambience(),
            profile: "Flat".into(),
            gains_db: [0.0; 10],
            custom: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum AudioChange {
    Enable {
        enabled: bool,
    },
    Spatial {
        spatial: Spatial,
    },
    Ambience {
        amount: u8,
    },
    Select {
        name: String,
    },
    Gains {
        gains_db: Gains,
    },
    Save {
        name: String,
        #[serde(default)]
        overwrite: bool,
    },
    Rename {
        name: String,
        new_name: String,
    },
    Delete {
        name: String,
    },
}

fn valid_gains(gains: &Gains) -> bool {
    gains.iter().all(|db| (-10.0..=10.0).contains(db))
}

fn same_curve(a: Gains, b: Gains) -> bool {
    // Decimal JSON round trips may shift a decimal value by an ulp.
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
}

fn check_name(name: &str) -> Check {
    if name.is_empty()
        || name != name.trim()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(|c| c.is_control() || matches!(c,
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
    {
        return Err("Usa un nome da 1 a 40 caratteri su una sola riga.");
    }
    if FACTORY.iter().any(|(s, _)| s.eq_ignore_ascii_case(name)) {
        return Err("Scegli un nome diverso dai profili predefiniti.");
    }
    Ok(())
}

impl AudioSettings {
    fn lookup(&self, name: &str) -> Result<Gains, &'static str> {
        FACTORY
            .iter()
            .find(|p| p.0 == name)
            .map(|p| p.1)
            .or_else(|| {
                self.custom
                    .iter()
                    .find(|p| p.name == name)
                    .map(|p| p.gains_db)
            })
            .ok_or("Profilo non trovato.")
    }

    fn custom_index(&self, name: &str) -> Result<usize, &'static str> {
        self.custom
            .iter()
            .position(|p| p.name == name)
            .ok_or("Seleziona un profilo personale.")
    }

    pub fn validate(&self) -> Check {
        if self.ambience > 100 {
            return Err("L’intensità dell’ambiente deve essere tra 0 e 100%.");
        }
        if self.custom.len() > MAX_PROFILES {
            return Err("Puoi salvare fino a 32 profili personali.");
        }
        if !valid_gains(&self.gains_db) {
            return Err("Guadagno fuori dall’intervallo da −10 a +10 dB.");
        }
        let mut names = std::collections::BTreeSet::new();
        for p in &self.custom {
            check_name(&p.name)?;
            if !valid_gains(&p.gains_db) {
                return Err("Profilo con guadagno fuori intervallo.");
            }
            if !names.insert(p.name.to_lowercase()) {
                return Err("Esiste già un profilo con questo nome.");
            }
        }
        if !self.profile.is_empty() && !same_curve(self.gains_db, self.lookup(&self.profile)?) {
            return Err("Le bande non corrispondono al profilo selezionato.");
        }
        Ok(())
    }

    /// An error keeps the previous sound, selection and profile list intact.
    pub fn apply(&mut self, change: AudioChange) -> Check {
        let mut next = self.clone();
        match change {
            AudioChange::Enable { enabled } => next.enabled = enabled,
            AudioChange::Spatial { spatial } => next.spatial = spatial,
            AudioChange::Ambience { amount } => next.ambience = amount,
            AudioChange::Select { name } => {
                next.gains_db = self.lookup(&name)?;
                next.profile = name;
            }
            AudioChange::Gains { gains_db } => {
                if !same_curve(self.gains_db, gains_db) {
                    next.gains_db = gains_db;
                    next.profile.clear();
                }
            }
            AudioChange::Save { name, overwrite } => {
                let name = name.trim().to_owned();
                check_name(&name)?;
                if let Ok(index) = self.custom_index(&name) {
                    if !overwrite {
                        return Err("Esiste già un profilo con questo nome.");
                    }
                    next.custom[index].gains_db = self.gains_db;
                } else {
                    next.custom.push(Profile {
                        name: name.clone(),
                        gains_db: self.gains_db,
                    });
                }
                next.profile = name;
            }
            AudioChange::Rename { name, new_name } => {
                let new_name = new_name.trim().to_owned();
                next.custom[self.custom_index(&name)?].name = new_name.clone();
                if name == self.profile {
                    next.profile = new_name;
                }
            }
            AudioChange::Delete { name } => {
                next.custom.remove(self.custom_index(&name)?);
                if name == self.profile {
                    // A delete must not cause a jump in gain during playback.
                    next.profile.clear();
                }
            }
        }
        next.validate()?;
        *self = next;
        Ok(())
    }

    pub fn plan(&self) -> RenderPlan {
        if self.validate().is_err() {
            return RenderPlan::default();
        }
        let gains_db = if self.enabled {
            self.gains_db
        } else {
            [0.0; 10]
        };
        RenderPlan {
            gains_db,
            preamp_db: preamp_db(gains_db),
            spatial: self.spatial,
            ambience: if self.spatial == Spatial::Stereo {
                0
            } else {
                self.ambience
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct RenderPlan {
    pub gains_db: Gains,
    /// EQ only. Spatial mixing headroom belongs to the multichannel renderer.
    pub preamp_db: f64,
    pub spatial: Spatial,
    pub ambience: u8,
}

impl RenderPlan {
    pub fn bypass(&self) -> bool {
        self.spatial == Spatial::Stereo && self.gains_db == [0.0; 10] && self.preamp_db == 0.0
    }
}

/// Bound the peak of the full 48 kHz cascade, including band overlap. The
/// squared magnitude of a peaking biquad is monotone on either side of its
/// center. Split at every center, bound each factor by its larger endpoint
/// and multiply. Subdivision reduces overestimation without missing peaks.
/// This covers steady tones. A final output guard handles transient peaks.
fn preamp_db(gains: Gains) -> f64 {
    if gains.iter().all(|&g| g <= 0.0) {
        return 0.0;
    }
    let omega = |f| std::f64::consts::TAU * f / RATE_HZ as f64;
    let filters: [_; 10] = std::array::from_fn(|i| {
        let (s, c) = omega(CENTERS_HZ[i] as f64).sin_cos();
        let alpha_sq = (s / (2.0 * Q)).powi(2);
        let amp_sq = 10.0_f64.powf(gains[i] / 20.0);
        (c, alpha_sq * amp_sq, alpha_sq / amp_sq)
    });
    const STEPS: usize = 128;
    let mut peak_sq = 1.0_f64;
    let mut previous = [1.0_f64; 10];
    let mut start = 0.0;
    for end in CENTERS_HZ.into_iter().chain([RATE_HZ / 2]) {
        for j in 1..=STEPS {
            let hz = start + (end as f64 - start) * j as f64 / STEPS as f64;
            let (s, c) = omega(hz).sin_cos();
            let mut product = 1.0;
            for ((center, num, den), last) in filters.iter().zip(&mut previous) {
                let x = (c - center).powi(2);
                let curr = (x + num * s * s) / (x + den * s * s);
                product *= curr.max(*last);
                *last = curr;
            }
            peak_sq = peak_sq.max(product);
        }
        start = end as f64;
    }
    // Reserve 1 dB and round attenuation up to the nearest 0.1 dB.
    -(100.0 * peak_sq.log10() + 10.0).ceil() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use AudioChange::{Delete, Enable, Rename, Save, Select};

    fn select(name: &str) -> AudioChange {
        Select { name: name.into() }
    }

    fn save(name: &str) -> AudioChange {
        Save {
            name: name.into(),
            overwrite: false,
        }
    }

    fn reject(s: &mut AudioSettings, c: AudioChange) {
        let before = s.clone();
        assert!(s.apply(c).is_err());
        assert_eq!(*s, before);
    }

    #[test]
    fn flat_and_disabled_use_no_eq_or_attenuation() {
        let mut s = AudioSettings::default();
        assert!(s.plan().bypass());
        s.apply(Enable { enabled: true }).unwrap();
        assert!(s.plan().bypass());
        s.apply(select("Balanced")).unwrap();
        assert!(!s.plan().bypass());
        assert_eq!(s.plan().gains_db[5], 4.3);
        s.apply(Enable { enabled: false }).unwrap();
        assert_eq!(s.plan(), RenderPlan::default());
        for mode in ["5.1", "7.1", "stereo"] {
            let change =
                serde_json::from_value(serde_json::json!({"action":"spatial","spatial":mode}))
                    .unwrap();
            s.apply(change).unwrap();
            assert_eq!(serde_json::to_value(s.plan()).unwrap()["spatial"], mode);
            assert_eq!(s.plan().bypass(), mode == "stereo");
            assert_eq!(s.plan().preamp_db, 0.0);
        }
        assert_eq!(s.profile, "Balanced");
    }

    #[test]
    fn older_settings_keep_their_profile_and_use_the_new_room_default() {
        let mut saved = AudioSettings::default();
        saved.apply(select("Gaming")).unwrap();
        saved.apply(save("Serata")).unwrap();
        saved.enabled = true;
        saved.spatial = Spatial::Surround51;
        let mut legacy = serde_json::to_value(&saved).unwrap();
        legacy.as_object_mut().unwrap().remove("ambience");
        let mut s: AudioSettings = serde_json::from_value(legacy).unwrap();
        assert_eq!(s, saved);
        assert_eq!(s.plan().ambience, 70);
        for amount in [0, 100, 46] {
            s.apply(AudioChange::Ambience { amount }).unwrap();
            assert_eq!(s.plan().ambience, amount);
            assert_eq!(s.plan().gains_db, saved.gains_db);
        }
        reject(&mut s, AudioChange::Ambience { amount: 101 });
        s.apply(AudioChange::Spatial {
            spatial: Spatial::Stereo,
        })
        .unwrap();
        assert_eq!(s.plan().ambience, 0);
        assert_eq!(s.ambience, 46);
        s.apply(AudioChange::Spatial {
            spatial: Spatial::Surround71,
        })
        .unwrap();
        assert_eq!(s.plan().ambience, 46);
        assert_eq!(s.profile, "Serata");
        assert_eq!(s.custom, saved.custom);
    }

    #[test]
    fn factory_profiles_are_immutable_and_survive_serialization() {
        let mut s = AudioSettings::default();
        assert_eq!(presets().len(), 8);
        for p in presets() {
            s.apply(select(&p.name)).unwrap();
            assert_eq!(s.gains_db, p.gains_db);
            let text = serde_json::to_string(&s).unwrap();
            let copy: AudioSettings = serde_json::from_str(&text).unwrap();
            assert!(copy.validate().is_ok());
            reject(
                &mut s,
                Delete {
                    name: p.name.clone(),
                },
            );
            reject(
                &mut s,
                Rename {
                    name: p.name.clone(),
                    new_name: "Test".into(),
                },
            );
            reject(
                &mut s,
                Save {
                    name: p.name.to_uppercase(),
                    overwrite: true,
                },
            );
        }
        assert!(s.custom.is_empty());
    }

    #[test]
    fn drafts_do_not_mutate_saved_curves_and_delete_does_not_change_sound() {
        let mut s = AudioSettings::default();
        s.apply(Enable { enabled: true }).unwrap();
        s.apply(select("Gaming")).unwrap();
        let old = s.plan();
        s.apply(save("  Per me  ")).unwrap();
        assert_eq!(s.profile, "Per me");
        s.apply(AudioChange::Gains {
            gains_db: [-2.5; 10],
        })
        .unwrap();
        assert!(s.profile.is_empty());
        assert_eq!(s.custom[0].gains_db, old.gains_db);
        let new = s.plan();
        reject(&mut s, save("per me"));
        reject(&mut s, save("Per me"));
        s.apply(Save {
            name: "Per me".into(),
            overwrite: true,
        })
        .unwrap();
        assert_eq!(s.custom.len(), 1);
        s.apply(select("Flat")).unwrap();
        s.apply(select("Per me")).unwrap();
        assert_eq!(s.plan(), new);
        s.apply(Rename {
            name: "Per me".into(),
            new_name: "Perché".into(),
        })
        .unwrap();
        assert_eq!(s.profile, "Perché");
        reject(&mut s, save("PERCHÉ"));
        s.apply(Delete {
            name: "Perché".into(),
        })
        .unwrap();
        assert!(s.custom.is_empty());
        assert!(s.profile.is_empty());
        assert_eq!(s.plan(), new);
        s.apply(select("Gaming")).unwrap();
        assert_eq!(s.plan(), old);
    }

    #[test]
    fn bad_input_never_reaches_a_filter() {
        let mut s = AudioSettings::default();
        for name in [
            "",
            "\n",
            "a\tb",
            "a\u{202e}b",
            "zero\u{200b}",
            &"a".repeat(41),
        ] {
            reject(&mut s, save(name));
        }
        for db in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -10.01, 10.01] {
            reject(&mut s, AudioChange::Gains { gains_db: [db; 10] });
        }
        reject(&mut s, select("inesistente"));
        for text in [
            r#"{"action":"spatial","spatial":"9.1"}"#,
            r#"{"action":"ambience","amount":-1}"#,
            r#"{"action":"ambience","amount":12.5}"#,
            r#"{"action":"gains","gains_db":[1,2]}"#,
            r#"{"action":"enable","enabled":true,"preamp_db":40}"#,
            r#"{"action":"select","name":"Flat","output":"alsa"}"#,
        ] {
            assert!(serde_json::from_str::<AudioChange>(text).is_err());
        }
        s.enabled = true;
        s.gains_db[0] = 10.0;
        assert!(s.validate().is_err());
        assert!(s.plan().bypass());
        s.profile.clear();
        s.gains_db[0] = f64::NAN;
        assert!(s.validate().is_err());
        assert!(s.plan().bypass());
    }

    #[test]
    fn custom_collection_is_bounded_and_renames_do_not_overwrite() {
        let mut s = AudioSettings::default();
        for i in 0..MAX_PROFILES {
            s.apply(save(&format!("Profilo {i}"))).unwrap();
        }
        reject(&mut s, save("Un altro"));
        reject(
            &mut s,
            Rename {
                name: "Profilo 0".into(),
                new_name: "profilo 1".into(),
            },
        );
        s.apply(Save {
            name: "Profilo 0".into(),
            overwrite: true,
        })
        .unwrap();
        s.custom[1].gains_db[9] = -11.0;
        assert!(s.validate().is_err());
    }

    // Independent check in the z domain using explicit RBJ coefficients.
    fn sampled_peak(gains: Gains) -> f64 {
        let omega = |f| std::f64::consts::TAU * f / RATE_HZ as f64;
        let sections: [_; 10] = std::array::from_fn(|i| {
            let (s, c) = omega(CENTERS_HZ[i] as f64).sin_cos();
            let a = 10.0_f64.powf(gains[i] / 40.0);
            let alpha = s / (2.0 * Q);
            let coeffs = |x| (1.0 + x, -2.0 * c, 1.0 - x);
            (coeffs(alpha * a), coeffs(alpha / a))
        });
        let mut peak = 1.0_f64;
        for i in 0..=12000 {
            let w = omega(2.0_f64.powf(i as f64 / 825.0));
            let (s, c) = w.sin_cos();
            let (s2, c2) = (2.0 * w).sin_cos();
            let power = |(b0, b1, b2): (f64, f64, f64)| {
                (b0 + b1 * c + b2 * c2).powi(2) + (b1 * s + b2 * s2).powi(2)
            };
            let p = sections.iter().map(|&(n, d)| power(n) / power(d)).product();
            peak = peak.max(p);
        }
        10.0 * peak.log10()
    }

    #[test]
    fn overlap_protection_matches_the_cascade_and_does_not_boost_cuts() {
        let mut curves: Vec<_> = presets().into_iter().map(|p| p.gains_db).collect();
        curves.extend([
            [10.0; 10],
            [-10.0; 10],
            std::array::from_fn(|i| if i % 2 == 0 { -10.0 } else { 10.0 }),
        ]);
        for gains in curves {
            let pre = preamp_db(gains);
            if gains.iter().all(|&g| g <= 0.0) {
                assert_eq!(pre, 0.0);
            } else {
                let corrected = sampled_peak(gains) + pre;
                assert!(
                    (-1.4..=-0.99999).contains(&corrected),
                    "{corrected} {gains:?}"
                );
            }
        }
        let voice = AudioSettings::default().lookup("Voice Chat").unwrap();
        assert!(preamp_db(voice) < -13.5);
    }
}
