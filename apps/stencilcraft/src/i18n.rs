//! Application localization backed by `craft_i18n`, with legacy ISO 639 tag
//! normalization (`iw` -> `he`, `ji` -> `yi`, `in` -> `id`) and RTL detection.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use craft_i18n::{Direction, I18n, Lang};

pub const SYSTEM: &str = "auto";

include!(concat!(env!("OUT_DIR"), "/craft_i18n.rs"));

/// Known RTL primary language codes when only a tag is available before or outside lookup.
const RTL_CODES: &[&str] = &[
    "ar", "arc", "ckb", "dv", "fa", "he", "iw", "ji", "nqo", "ps", "sd", "syr", "ug", "ur", "yi",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Language {
    pub lang: Lang,
    pub code: &'static str,
    pub name: &'static str,
    pub direction: Direction,
}

thread_local! {
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::EN) };
}

fn init_i18n() -> Arc<I18n> {
    let mut offered = Vec::new();
    let mut seen = BTreeSet::new();
    for &(code, _shared, app) in CRAFT_I18N {
        if app.trim().is_empty() {
            continue;
        }
        let normalized = code.to_ascii_lowercase();
        if seen.insert(normalized.clone()) {
            offered.push(normalized);
        }
    }
    let refs: Vec<&str> = offered.iter().map(String::as_str).collect();
    let (catalog, problems) = I18n::new(CRAFT_I18N, &refs);
    for problem in problems {
        log::warn!("craft-i18n init: {problem}");
    }
    Arc::new(catalog)
}

/// Shared catalog handle handed to `craft_host::Host` and app translations.
pub fn shared() -> Arc<I18n> {
    Arc::clone(catalog_lock())
}

fn catalog_lock() -> &'static Arc<I18n> {
    static CATALOG: OnceLock<Arc<I18n>> = OnceLock::new();
    CATALOG.get_or_init(init_i18n)
}

/// All offered languages (`en` first, followed by embedded catalogs in order).
pub fn languages() -> &'static [Language] {
    static LANGS: OnceLock<Vec<Language>> = OnceLock::new();
    LANGS
        .get_or_init(|| {
            let catalog = catalog_lock().as_ref();
            let mut list = Vec::new();
            for lang in catalog.languages() {
                let code = catalog.code(lang);
                let name = catalog.name(lang);
                let direction = if catalog.rtl(lang) {
                    Direction::Rtl
                } else {
                    Direction::Ltr
                };
                list.push(Language {
                    lang,
                    code,
                    name,
                    direction,
                });
            }
            list
        })
        .as_slice()
}

pub fn current() -> Lang {
    CURRENT.get()
}

pub fn set_current(lang: Lang) {
    CURRENT.set(lang);
}

pub fn code(lang: Lang) -> &'static str {
    languages()
        .iter()
        .find(|entry| entry.lang == lang)
        .map_or("en", |entry| entry.code)
}

pub fn is_rtl_code(code: &str) -> bool {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let stripped = lower.split(['.', '@']).next().unwrap_or("");
    let normalized = normalize_legacy_tag(stripped);
    let mut parts = normalized.split(['-', '_']).filter(|s| !s.is_empty());
    let Some(primary) = parts.next() else {
        return false;
    };
    if matches!(primary, "x" | "i") {
        return false;
    }
    if RTL_CODES.contains(&primary) {
        return true;
    }
    if parts.any(|sub| matches!(sub, "arab" | "hebr" | "syrc" | "thaa" | "nkoo" | "adlm")) {
        return true;
    }
    craft_i18n::direction(normalized.as_ref()) == Direction::Rtl
}

pub fn is_rtl_lang(lang: Lang) -> bool {
    catalog_lock().rtl(lang) || is_rtl_code(code(lang))
}

/// Normalizes retired ISO 639-1 language subtags (`iw` -> `he`, `ji` -> `yi`, `in` -> `id`).
pub fn normalize_legacy_tag(tag: &str) -> Cow<'_, str> {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return Cow::Borrowed("");
    }
    let sep_idx = trimmed.find(['-', '_', '.', '@']);
    let (primary, rest) = match sep_idx {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, ""),
    };
    let mapped = match primary.to_ascii_lowercase().as_str() {
        "iw" => Some("he"),
        "ji" => Some("yi"),
        "in" => Some("id"),
        _ => None,
    };
    match mapped {
        Some(replacement) => Cow::Owned(format!("{replacement}{rest}")),
        None => Cow::Borrowed(trimmed),
    }
}

fn match_tag_with_legacy(catalog: &I18n, raw: &str) -> Option<Lang> {
    let normalized = normalize_legacy_tag(raw);
    if let Some(lang) = catalog.match_tag(normalized.as_ref()) {
        return Some(lang);
    }
    let cleaned = normalized
        .trim()
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .replace('_', "-");
    let mut candidate = cleaned.as_str();
    loop {
        if let Some(lang) = catalog.from_code(candidate) {
            return Some(lang);
        }
        match candidate.rsplit_once('-') {
            Some((parent, _)) => candidate = parent,
            None => return None,
        }
    }
}

pub fn resolve(pref: &str) -> Lang {
    let catalog = shared();
    let trimmed = pref.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(SYSTEM) {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(key)
                && !val.trim().is_empty()
                && let Some(lang) = match_tag_with_legacy(&catalog, &val)
            {
                return lang;
            }
        }
        return catalog.system_lang();
    }
    match_tag_with_legacy(&catalog, trimmed).unwrap_or(Lang::EN)
}

/// Translates `key` in the current UI language (`Lang::EN` returns `key`).
pub fn t(key: &str) -> String {
    let lang = current();
    if lang == Lang::EN {
        return key.to_owned();
    }
    shared().t(lang, key).to_owned()
}

/// Translates `template` in the current UI language and interpolates `{name}` placeholders.
pub fn fill(template: &str, vars: &[(&str, &str)]) -> String {
    let lang = current();
    let translated = if lang == Lang::EN {
        template.to_owned()
    } else {
        shared().t(lang, template).to_owned()
    };
    craft_i18n::fmt(&translated, vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_legacy_iso_tags() {
        assert_eq!(normalize_legacy_tag("iw").as_ref(), "he");
        assert_eq!(normalize_legacy_tag("IW-IL").as_ref(), "he-IL");
        assert_eq!(normalize_legacy_tag("iw_IL.UTF-8").as_ref(), "he_IL.UTF-8");
        assert_eq!(normalize_legacy_tag("ji").as_ref(), "yi");
        assert_eq!(normalize_legacy_tag("in-ID").as_ref(), "id-ID");
        assert_eq!(normalize_legacy_tag("en-US").as_ref(), "en-US");
    }

    #[test]
    fn detects_rtl_codes_and_ignores_private_use() {
        assert!(is_rtl_code("he"));
        assert!(is_rtl_code("he-IL"));
        assert!(is_rtl_code("iw"));
        assert!(is_rtl_code("iw_IL.UTF-8"));
        assert!(is_rtl_code("ar"));
        assert!(is_rtl_code("ku-Arab"));
        assert!(!is_rtl_code("en"));
        assert!(!is_rtl_code("en-US"));
        assert!(!is_rtl_code("x-he"));
        assert!(!is_rtl_code("i-klingon"));
    }

    #[test]
    fn english_is_always_available_and_ltr() {
        assert!(
            languages()
                .iter()
                .any(|l| l.code == "en" && l.direction == Direction::Ltr)
        );
        assert!(!is_rtl_lang(Lang::EN));
        assert_eq!(code(Lang::EN), "en");
    }

    #[test]
    fn resolves_hebrew_when_embedded_including_legacy_iw() {
        let catalog = shared();
        if let Some(he_lang) = catalog.from_code("he") {
            assert_eq!(resolve("he"), he_lang);
            assert_eq!(resolve("he-IL"), he_lang);
            assert_eq!(resolve("iw"), he_lang);
            assert_eq!(resolve("iw-IL"), he_lang);
            assert_eq!(resolve("iw_IL.UTF-8"), he_lang);
            assert!(is_rtl_lang(he_lang));
        }
    }

    #[test]
    fn fill_formats_placeholders() {
        set_current(Lang::EN);
        assert_eq!(fill("Tool: {tool}", &[("tool", "Select")]), "Tool: Select");
    }
}
