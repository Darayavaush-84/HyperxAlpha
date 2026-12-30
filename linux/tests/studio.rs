use hyperx_alpha::{
    Mode, Snapshot, demo,
    dsp::{AudioChange, Spatial},
    studio::{Edit, Studio},
};
use std::env;

#[test]
#[ignore = "solo nel server PipeWire privato di tests/desktop_lab.py"]
fn private_studio() {
    let root = env::var("HOME").unwrap();
    for var in [
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "PIPEWIRE_RUNTIME_DIR",
        "XDG_RUNTIME_DIR",
    ] {
        assert_eq!(env::var(var).unwrap(), root);
    }
    assert_eq!(env::var("PIPEWIRE_REMOTE").unwrap(), "hyperx-alpha-lab");
    assert!(
        env::var("DBUS_SESSION_BUS_ADDRESS")
            .unwrap()
            .starts_with(&format!("unix:path={root}/bus"))
    );
    let studio = Studio::start(Mode::Live, |_| {}).unwrap();
    let locale = studio.link.change(Edit::Language("de".into())).unwrap();
    assert_eq!(locale.language.code(), "de");
    let mut snapshot = demo();
    snapshot.headset.battery = Some(9);
    studio.link.observe(&snapshot);
    let edit = |change| studio.link.change(Edit::Audio(change)).unwrap();
    edit(AudioChange::Select {
        name: "Gaming".into(),
    });
    edit(AudioChange::Save {
        name: "Privato".into(),
        overwrite: false,
    });
    let active = edit(AudioChange::Enable { enabled: true });
    assert_eq!(active.warning, None);
    assert!(active.engine.active, "{active:?}");
    assert_eq!(edit(AudioChange::Ambience { amount: 49 }).plan.ambience, 0);
    for spatial in [Spatial::Surround51, Spatial::Surround71, Spatial::Stereo] {
        let current = edit(AudioChange::Spatial { spatial });
        assert!(current.engine.active);
        assert_eq!(
            current.plan.ambience,
            if spatial == Spatial::Stereo { 0 } else { 49 }
        );
    }
    let before = studio.current();
    for lang in ["sv", "pl", "nb", "it", "en", "es", "fr", "de"] {
        let live = studio.link.change(Edit::Language(lang.into())).unwrap();
        assert_eq!(live.language.code(), lang);
        assert_eq!(live.engine, before.engine);
        assert_eq!(live.plan, before.plan);
    }
    let flat = edit(AudioChange::Enable { enabled: false });
    assert!(flat.engine.active && flat.plan.bypass());
    assert!(edit(AudioChange::Enable { enabled: true }).engine.active);
    studio.link.observe(&Snapshot::default());
    assert!(!studio.link.change(Edit::Retry).unwrap().engine.active);
    studio.link.observe(&snapshot);
    assert!(studio.link.change(Edit::Retry).unwrap().engine.active);
    studio.stop();
    let observer = Studio::start(Mode::ReadOnly, |_| {}).unwrap();
    assert_eq!(observer.current().audio.profile, "Privato");
    observer.link.observe(&snapshot);
    assert!(observer.link.change(Edit::Retry).is_err());
    assert!(!observer.current().engine.active);
    observer.stop();
    let again = Studio::start(Mode::Live, |_| {}).unwrap();
    assert_eq!(again.current().language.code(), "de");
    assert_eq!(hyperx_alpha::studio::saved_language().code(), "de");
    assert_eq!(again.current().audio.profile, "Privato");
    assert_eq!(again.current().audio.ambience, 49);
    assert!(!again.current().engine.active);
    again.link.observe(&snapshot);
    assert!(again.link.change(Edit::Retry).unwrap().engine.active);
    again.stop();
}
