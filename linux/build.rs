use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
};

fn code(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(|c| c.is_ascii_lowercase())
}

fn placeholders(mut text: &str) -> Vec<&str> {
    let mut keys = Vec::new();
    while let Some((before, rest)) = text.split_once('{') {
        assert!(!before.contains('}'));
        let (key, tail) = rest.split_once('}').expect("unclosed placeholder");
        assert!(!key.is_empty() && key.bytes().all(|c| c.is_ascii_lowercase()));
        keys.push(key);
        text = tail;
    }
    assert!(!text.contains('}'));
    keys.sort_unstable();
    keys
}

fn main() {
    println!("cargo:rerun-if-changed=locales");
    let mut catalogs = BTreeMap::new();
    let mut codes = BTreeSet::new();
    for entry in fs::read_dir("locales").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|v| v.to_str()) != Some("json") {
            continue;
        }
        let id = path.file_stem().unwrap().to_str().unwrap().to_owned();
        assert!(
            code(&id) && codes.insert(id.clone()),
            "invalid or duplicate locale {id}"
        );
        let data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(
            data["name"].as_str().is_some_and(|s| !s.trim().is_empty()),
            "missing name in {id}"
        );
        for alias in data["aliases"].as_array().expect("aliases array") {
            let alias = alias.as_str().unwrap();
            assert!(
                code(alias) && codes.insert(alias.to_owned()),
                "invalid or duplicate alias {alias}"
            );
        }
        catalogs.insert(id, data);
    }
    let base = catalogs["en"]["messages"].as_object().unwrap();
    for (id, data) in &catalogs {
        let messages = data["messages"].as_object().unwrap();
        assert_eq!(messages.len(), base.len(), "message count in {id}");
        for (key, default) in base {
            let message = messages
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("missing {id}.{key}"));
            assert!(
                !message.trim().is_empty() && !message.contains(['\n', '\r', '<', '>']),
                "invalid {id}.{key}"
            );
            assert_eq!(
                placeholders(default.as_str().unwrap()),
                placeholders(message),
                "placeholders in {id}.{key}"
            );
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(
        out.join("catalogs.json"),
        serde_json::to_vec(&catalogs).unwrap(),
    )
    .unwrap();
    #[cfg(feature = "desktop")]
    {
        println!("cargo:rerun-if-changed=ui");
        println!("cargo:rerun-if-changed=assets/icon.png");
        tauri_build::build();
    }
}
