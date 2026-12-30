//! Discovery and verification. The graph is never considered active merely
//! because the external process started or a command returned success.
use super::{Names, Target, graph};
use crate::dsp::{RATE_HZ, RenderPlan};
use serde_json::{Value, json};
use std::process::{Command, Stdio};

const NODE: &str = "PipeWire:Interface:Node";
const AUDIO_ERROR: &str = "PipeWire non risponde. Controlla il servizio audio.";
const NO_TARGET: &str = "Uscita stereo USB HyperX non disponibile.";

fn run(tool: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("/usr/bin/timeout")
        .args(["-k", "0.3", "1.5", tool])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|_| AUDIO_ERROR)?;
    if !output.status.success() {
        return Err(AUDIO_ERROR.into());
    }
    Ok(output.stdout)
}

pub(super) fn snapshot() -> Result<Vec<Value>, String> {
    let data = run("/usr/bin/pw-dump", &["-N", "-i", "0"])?;
    serde_json::from_slice(&data).map_err(|_| "Dati PipeWire non leggibili.".into())
}

pub(super) fn discover(objects: &[Value]) -> Result<Target, String> {
    if !objects.iter().any(|o| {
        let p = &o["info"]["props"];
        o["type"] == "PipeWire:Interface:Client"
            && p["application.process.binary"] == "wireplumber"
            && p["application.version"].as_str().is_some_and(|version| {
                let mut parts = version.split('.').map(|s| s.parse::<u32>().ok());
                matches!(
                    (parts.next(), parts.next()),
                    (Some(Some(1..)), _) | (Some(Some(0)), Some(Some(5..)))
                )
            })
    }) {
        return Err("Per i filtri serve WirePlumber 0.5 o successivo.".into());
    }
    let mut candidates = objects.iter().filter(|o| {
        let p = &o["info"]["props"];
        o["type"] == NODE
            && p["media.class"] == "Audio/Sink"
            && p["alsa.components"] == "USB03f0:098d"
            && p["device.api"] == "alsa"
            && p["device.bus"] == "usb"
            && p["device.class"] == "sound"
            && p["api.alsa.pcm.stream"] == "playback"
            && p["audio.channels"] == 2
            && (p["node.virtual"].is_null() || p["node.virtual"] == false)
            && p["node.name"].as_str().is_some_and(|name| {
                name.starts_with("alsa_output.usb-")
                    && name.len() < 256
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
            })
    });
    let device = candidates.next().ok_or(NO_TARGET)?;
    if candidates.next().is_some() {
        return Err("Sono presenti più uscite HyperX compatibili.".into());
    }
    let p = &device["info"]["props"];
    Ok(Target {
        id: device["id"].as_u64().ok_or(NO_TARGET)?,
        name: p["node.name"].as_str().ok_or(NO_TARGET)?.to_owned(),
        serial: p["object.serial"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or(NO_TARGET)?,
    })
}

pub(super) fn change(names: &Names, old: &RenderPlan, plan: &RenderPlan) -> Result<(), String> {
    // Re-sending unchanged biquad controls can reset a running filter.
    let previous = graph::controls(old);
    let params: Vec<_> = graph::controls(plan)
        .into_iter()
        .filter(|pair| !previous.contains(pair))
        .flat_map(|(name, value)| [json!(name), json!(value)])
        .collect();
    let data = json!({"params": params}).to_string();
    // Address our unique process-local node name, never a recyclable numeric ID.
    run(
        "/usr/bin/pw-cli",
        &["set-param", &names.input, "Props", &data],
    )?;
    Ok(())
}

fn controls_match(node: &Value, plan: &RenderPlan) -> bool {
    let Some(props) = node["info"]["params"]["Props"].as_array() else {
        return false;
    };
    graph::controls(plan).iter().all(|(name, value)| {
        props
            .iter()
            .filter_map(|p| p["params"].as_array())
            .any(|params| {
                params.as_chunks::<2>().0.iter().any(|p| {
                    p[0].as_str() == Some(name)
                        && p[1].as_f64().is_some_and(|v| (v - value).abs() < 1e-5)
                })
            })
    })
}

/// Read the source format *before* PipeWire maps it onto our eight input
/// ports. Only report unambiguous active streams. No audio data is opened.
pub(super) fn source_channels(objects: &[Value], capture: &str) -> Option<u8> {
    let id = objects
        .iter()
        .find(|o| o["type"] == NODE && o["info"]["props"]["node.name"] == capture)?["id"]
        .as_u64()?;
    let sources: std::collections::BTreeSet<_> = objects
        .iter()
        .filter(|o| {
            o["type"] == "PipeWire:Interface:Link"
                && o["info"]["input-node-id"] == id
                && o["info"]["state"] == "active"
        })
        .filter_map(|o| o["info"]["output-node-id"].as_u64())
        .collect();
    let mut result = None;
    for source in sources {
        let n = objects
            .iter()
            .find(|o| o["type"] == NODE && o["id"] == source)?;
        let count = u8::try_from(n["info"]["params"]["Format"][0]["channels"].as_u64()?).ok()?;
        if count == 0 || result.is_some_and(|old| old != count) {
            return None;
        }
        result = Some(count);
    }
    result
}

pub(super) fn routed(objects: &[Value], names: &Names, target: &Target, plan: &RenderPlan) -> bool {
    let node = |name: &str| {
        let mut found = objects
            .iter()
            .filter(|o| o["type"] == NODE && o["info"]["props"]["node.name"] == name);
        let value = found.next()?;
        found.next().is_none().then_some(value)
    };
    let (Some(input), Some(output)) = (node(&names.input), node(&names.output)) else {
        return false;
    };
    let capture = &input["info"]["props"];
    let stream = &output["info"]["props"];
    let rule = capture["filter.smart.target"]
        .as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok());
    if capture["filter.smart"] != true
        || rule != Some(json!({"node.name":target.name, "object.serial":target.serial}))
        || capture["audio.rate"] != RATE_HZ
        || stream["audio.rate"] != RATE_HZ
        || stream["audio.channels"] != 2
        || capture["audio.channels"] != graph::PORTS.len()
        || capture["node.link-group"].is_null()
        || capture["node.link-group"] != stream["node.link-group"]
        || stream["target.object"] != target.serial
        || stream["node.dont-fallback"] != true
        || stream["node.dont-move"] != true
        || stream["node.dont-reconnect"] != true
        || !controls_match(input, plan)
    {
        return false;
    }
    let mut count = 0;
    for o in objects {
        let link = &o["info"];
        if o["type"] == "PipeWire:Interface:Link" && link["output-node-id"] == output["id"] {
            if link["input-node-id"] != target.id
                || !matches!(link["state"].as_str(), Some("paused" | "active"))
            {
                return false;
            }
            count += 1;
        }
    }
    count == 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::Spatial;

    fn fixture() -> Vec<Value> {
        vec![
            json!({"type":"PipeWire:Interface:Client", "info":{"props":{
                "application.process.binary":"wireplumber", "application.version":"0.5.21"
            }}}),
            json!({"type":NODE, "id":4, "info":{"props":{
                "media.class":"Audio/Sink", "alsa.components":"USB03f0:098d",
                "device.api":"alsa", "device.bus":"usb", "device.class":"sound",
                "api.alsa.pcm.stream":"playback", "audio.channels":2,
                "node.name":"alsa_output.usb-Alpha", "object.serial":4242
            }}}),
        ]
    }

    #[test]
    fn discovery_rejects_missing_policy_ambiguous_or_non_receiver_sinks() {
        let objects = fixture();
        assert_eq!(discover(&objects).unwrap().serial, 4242);
        assert!(discover(&objects[1..]).is_err());
        let mut duplicate = objects.clone();
        duplicate.push(objects[1].clone());
        assert!(discover(&duplicate).is_err());
        for (field, invalid) in [
            ("alsa.components", json!("USB03f0:0b8d")),
            ("api.alsa.pcm.stream", json!("capture")),
            ("media.class", json!("Audio/Source")),
            ("device.bus", json!("pci")),
            ("device.class", Value::Null),
            ("audio.channels", json!(1)),
            ("node.virtual", json!(true)),
            ("node.name", json!("alsa_output.usb-Alpha\nextra")),
            ("object.serial", json!(0)),
        ] {
            let mut other = objects.clone();
            other[1]["info"]["props"][field] = invalid;
            assert!(discover(&other).is_err(), "{field}");
        }
    }

    #[test]
    fn source_count_uses_live_format_not_adapter_width() {
        let mut objects = vec![
            json!({"type":NODE,"id":1,"info":{"props":{"node.name":"x","audio.channels":8}}}),
            json!({"type":NODE,"id":2,"info":{"params":{"Format":[{"channels":2}]}}}),
            json!({"type":NODE,"id":3,"info":{"params":{"Format":[{"channels":6}]}}}),
            json!({"type":"PipeWire:Interface:Link","info":{"input-node-id":1,"output-node-id":2,"state":"active"}}),
            json!({"type":"PipeWire:Interface:Link","info":{"input-node-id":1,"output-node-id":3,"state":"paused"}}),
        ];
        assert_eq!(source_channels(&objects, "x"), Some(2));
        objects[4]["info"]["state"] = json!("active");
        assert_eq!(source_channels(&objects, "x"), None);
        objects[3]["info"]["state"] = json!("paused");
        assert_eq!(source_channels(&objects, "x"), Some(6));
        assert_eq!(source_channels(&objects, "other"), None);
    }

    #[test]
    fn graph_is_pinned_to_serial_and_name_and_has_no_mic_or_fallback() {
        let target = discover(&fixture()).unwrap();
        let names = Names::new();
        for (spatial, channels) in [
            (Spatial::Stereo, 8),
            (Spatial::Surround51, 8),
            (Spatial::Surround71, 8),
        ] {
            let plan = RenderPlan {
                spatial,
                ambience: if spatial == Spatial::Stereo { 0 } else { 70 },
                ..Default::default()
            };
            let args: Value = serde_json::from_str(&graph::config(&plan, &target, &names)).unwrap();
            let input = &args["capture.props"];
            let stream = &args["playback.props"];
            assert_eq!(input["media.class"], "Audio/Sink");
            assert_eq!(input["filter.smart"], true);
            assert_eq!(
                input["filter.smart.target"],
                json!({
                    "node.name":"alsa_output.usb-Alpha", "object.serial":4242
                })
            );
            assert_eq!(stream["target.object"], 4242);
            for flag in [
                "node.dont-fallback",
                "node.dont-reconnect",
                "node.dont-move",
            ] {
                assert_eq!(stream[flag], true);
            }
            let filter = &args["filter.graph"];
            assert_eq!(filter["inputs"].as_array().unwrap().len(), channels);
            assert_eq!(filter["outputs"].as_array().unwrap().len(), 2);
            let nodes = filter["nodes"].as_array().unwrap();
            let count = |label: &str| nodes.iter().filter(|n| n["label"] == label).count();
            assert_eq!(count("spatializer"), 4);
            assert_eq!(count("clamp"), 2);
            assert_eq!(count("delay"), 8);
            let controls = graph::controls(&plan);
            assert_eq!(controls.len(), 64);
            for (key, value) in controls {
                let (name, port) = key.split_once(':').unwrap();
                let node = nodes.iter().find(|n| n["name"] == name).unwrap();
                assert!(
                    (node["control"][port].as_f64().unwrap() - value).abs() < 1e-8,
                    "{key}"
                );
            }
        }
    }
}
