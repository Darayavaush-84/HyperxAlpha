//! Shared, embedded catalogs for the window and native surfaces. Keep the
//! chosen preference distinct from the language resolved for this session.
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize, Serialize)]
pub struct Catalog {
    name: String,
    aliases: Vec<String>,
    messages: BTreeMap<String, String>,
}

pub fn catalogs() -> &'static BTreeMap<String, Catalog> {
    static ALL: LazyLock<BTreeMap<String, Catalog>> = LazyLock::new(|| {
        serde_json::from_slice(include_bytes!(concat!(env!("OUT_DIR"), "/catalogs.json")))
            .expect("catalogs validated at build time")
    });
    &ALL
}

fn match_code(raw: &str) -> Option<&'static str> {
    let code = raw
        .trim()
        .split(['.', '@', '_', '-'])
        .next()?
        .to_ascii_lowercase();
    if matches!(code.as_str(), "c" | "posix") {
        return Some("en");
    }
    catalogs()
        .iter()
        .find(|(k, c)| **k == code || c.aliases.contains(&code))
        .map(|(key, _)| key.as_str())
}

fn detect(get: impl Fn(&str) -> Option<String>) -> &'static str {
    ["LC_ALL", "LANGUAGE", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| get(key).filter(|s| !s.trim().is_empty()))
        .and_then(|list| list.split(':').find_map(match_code))
        .unwrap_or("en")
}

pub fn desktop_language() -> &'static str {
    static DESKTOP: LazyLock<&'static str> =
        LazyLock::new(|| detect(|key| std::env::var(key).ok()));
    *DESKTOP
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Language(&'static str);

impl Default for Language {
    fn default() -> Self {
        Self("system")
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // A retired catalog must never discard custom profiles or alerts.
        Ok(Self::choice(&String::deserialize(deserializer)?).unwrap_or_default())
    }
}

impl Language {
    pub fn choice(code: &str) -> Option<Self> {
        if code == "system" {
            return Some(Self::default());
        }
        catalogs()
            .get_key_value(code)
            .map(|(id, _)| Self(id.as_str()))
    }

    pub fn is_system(&self) -> bool {
        self.0 == "system"
    }

    pub fn code(self) -> &'static str {
        if self.is_system() {
            desktop_language()
        } else {
            self.0
        }
    }

    pub fn text(self, key: &str) -> &'static str {
        let all = catalogs();
        all[self.code()]
            .messages
            .get(key)
            .or_else(|| all["en"].messages.get(key))
            .map(String::as_str)
            .unwrap_or("HyperX Alpha")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_locale_and_fallbacks() {
        let pick = |vars: &[(&str, &str)]| {
            detect(|k| {
                vars.iter()
                    .find(|(a, _)| *a == k)
                    .map(|(_, b)| b.to_string())
            })
        };
        for (locale, expected) in [
            ("it_IT.UTF-8", "it"),
            ("it-CH", "it"),
            ("DE_at@euro", "de"),
            ("es_MX", "es"),
            ("sv_FI", "sv"),
            ("pl_PL", "pl"),
            ("fr_CA", "fr"),
            ("nb_NO", "nb"),
            ("nn-NO", "nb"),
            ("no", "nb"),
            ("C.UTF-8", "en"),
            ("POSIX", "en"),
            ("ja_JP", "en"),
            ("", "en"),
        ] {
            assert_eq!(pick(&[("LANG", locale)]), expected);
        }
        assert_eq!(pick(&[]), "en");
        assert_eq!(pick(&[("LC_ALL", "C"), ("LANGUAGE", "it:de")]), "en");
        assert_eq!(
            pick(&[("LANGUAGE", "ja:es:it"), ("LC_MESSAGES", "de")]),
            "es"
        );
        assert_eq!(
            pick(&[("LANGUAGE", ""), ("LC_MESSAGES", "fr"), ("LANG", "pl")]),
            "fr"
        );
        assert_eq!(pick(&[("LANGUAGE", "ja:fi"), ("LANG", "pl")]), "en");
        assert!(Language::choice("it_IT").is_none());
        assert!(Language::choice("unknown").is_none());
        assert_eq!(
            serde_json::from_str::<Language>("\"zz\"").unwrap(),
            Language::default()
        );
        for code in catalogs().keys() {
            let language = Language::choice(code).unwrap();
            assert_eq!(language.code(), code);
            assert_eq!(language.text("quit"), catalogs()[code].messages["quit"]);
            assert_eq!(match_code(code), Some(code.as_str()));
        }
    }
}
