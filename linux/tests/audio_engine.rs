use hyperx_alpha::{
    audio_engine::{Engine, EngineStatus},
    dsp::{AudioChange, AudioSettings, RenderPlan, Spatial},
};

#[test]
fn flat_and_disable_are_offline_and_idempotent() {
    let mut engine = Engine::new();
    for plan in [None, Some(&RenderPlan::default()), None] {
        assert_eq!(engine.apply(plan).unwrap(), EngineStatus::default());
        assert_eq!(engine.status(), EngineStatus::default());
    }
    engine.stop().unwrap();
    engine.stop().unwrap();
}

#[test]
fn malformed_plans_never_start_an_audio_client() {
    let mut engine = Engine::new();
    for plan in [
        RenderPlan {
            spatial: Spatial::Surround71,
            ambience: 101,
            ..Default::default()
        },
        RenderPlan {
            spatial: Spatial::Stereo,
            ambience: 1,
            ..Default::default()
        },
        RenderPlan {
            gains_db: [f64::NAN; 10],
            ..Default::default()
        },
        RenderPlan {
            gains_db: [10.01; 10],
            ..Default::default()
        },
        RenderPlan {
            gains_db: [10.; 10],
            preamp_db: 0.,
            ..Default::default()
        },
        RenderPlan {
            preamp_db: 1.,
            ..Default::default()
        },
    ] {
        assert!(engine.apply(Some(&plan)).is_err());
        assert!(!engine.status().active);
    }
}

/// Driver for audio_engine_lab.py. The regular test suite is always offline.
/// This helper is run *only* from a private runtime with a named test socket.
#[test]
#[ignore = "python3 -IB tests/audio_engine_lab.py"]
fn isolated_client() {
    use serde_json::json;
    use std::{
        env,
        io::{self, BufRead, Write},
    };

    assert_eq!(env::var("PIPEWIRE_REMOTE").unwrap(), "hyperx-alpha-lab");
    assert_eq!(
        env::var("PIPEWIRE_RUNTIME_DIR").unwrap(),
        env::var("XDG_RUNTIME_DIR").unwrap()
    );
    assert_eq!(
        env::var("HOME").unwrap(),
        env::var("PIPEWIRE_RUNTIME_DIR").unwrap()
    );
    let mut engine = Engine::new();
    let mut settings = AudioSettings::default();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let result = match line.as_str() {
            "status" => Ok(engine.status()),
            "stop" => engine.apply(None),
            "quit" => break,
            _ => {
                let edit: AudioChange = serde_json::from_str(&line).unwrap();
                settings.apply(edit).unwrap();
                engine.apply(Some(&settings.plan()))
            }
        };
        println!(
            "HX-RESULT {}",
            json!({"result":result,"plan":settings.plan()})
        );
        io::stdout().flush().unwrap();
    }
}
