//! The built-in operation-preset catalogue (D-17): Cut, Engrave, Score, Guide.
//! Presets carry `OperationKind`s and default settings; the hammer turns one
//! into a first-class `Document.operations` entry through `OperationCreate`.

use craft_behavior::IconId;
use eframe::egui;
use stencilcraft_doc::OperationKind;

/// One built-in operation preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationPreset {
    Cut,
    Engrave,
    Score,
    Guide,
}

impl OperationPreset {
    /// Every built-in preset, in catalogue order.
    pub const ALL: [Self; 4] = [Self::Cut, Self::Engrave, Self::Score, Self::Guide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Engrave => "Engrave",
            Self::Score => "Score",
            Self::Guide => "Guide",
        }
    }

    pub fn icon(self) -> IconId {
        IconId::new(self.icon_name())
    }

    /// The first-class operation kind a new operation gets from this preset.
    pub fn kind(self) -> OperationKind {
        match self {
            Self::Cut => OperationKind::Cut,
            Self::Engrave => OperationKind::Engrave,
            Self::Score => OperationKind::Score,
            Self::Guide => OperationKind::Guide,
        }
    }

    /// The icon name stored on the created operation (`Operation.icon`).
    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Cut => "scissors",
            Self::Engrave => "flame",
            Self::Score => "spline",
            Self::Guide => "ruler",
        }
    }
}

/// The default display name for a kind: the preset label where the kind matches
/// a preset, the kind's kebab-case wire name otherwise.
pub fn default_operation_name(kind: OperationKind) -> String {
    OperationPreset::ALL
        .iter()
        .copied()
        .find(|preset| preset.kind() == kind)
        .map(|preset| preset.label().to_string())
        .unwrap_or_else(|| kind.kind_name().to_string())
}

/// Whether `name` is still the kind's default name: the preset label or the
/// wire name, compared case-insensitively after trimming. A custom name is not.
pub fn is_default_operation_name(name: &str, kind: OperationKind) -> bool {
    let name = name.trim();
    name.eq_ignore_ascii_case(&default_operation_name(kind))
        || name.eq_ignore_ascii_case(kind.kind_name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_cut_engrave_score_guide_with_matching_kinds() {
        assert_eq!(
            OperationPreset::ALL,
            [
                OperationPreset::Cut,
                OperationPreset::Engrave,
                OperationPreset::Score,
                OperationPreset::Guide
            ]
        );
        assert_eq!(OperationPreset::Cut.kind(), OperationKind::Cut);
        assert_eq!(OperationPreset::Engrave.kind(), OperationKind::Engrave);
        assert_eq!(OperationPreset::Score.kind(), OperationKind::Score);
        assert_eq!(OperationPreset::Guide.kind(), OperationKind::Guide);
        for preset in OperationPreset::ALL {
            assert_eq!(
                preset.kind().is_guide(),
                preset == OperationPreset::Guide,
                "Guide is canvas-only"
            );
            assert!(!preset.label().is_empty());
            assert!(!preset.icon_name().is_empty());
        }
    }

    fn profile(id: u64) -> Profile {
        Profile {
            id,
            name: format!("P{id}"),
            kind: OperationKind::Cut,
            settings: Default::default(),
            color: "#000000".to_string(),
        }
    }

    fn engrave_op() -> stencilcraft_doc::Operation {
        stencilcraft_doc::Operation {
            id: 1,
            name: "Engrave".to_string(),
            kind: OperationKind::Engrave,
            settings: Default::default(),
            color: None,
            visible: true,
            locked: false,
            members: Vec::new(),
            icon: None,
        }
    }

    #[test]
    fn extracting_with_the_id_space_used_up_adds_nothing() {
        let mut profiles = vec![profile(u64::MAX)];
        let found = extract_profiles(&mut profiles, &[engrave_op()]);
        assert_eq!(
            found,
            Extraction {
                added: 0,
                ids_exhausted: true
            }
        );
        assert_eq!(profiles.len(), 1);
        let mut profiles = vec![profile(MAX_PROFILE_ID)];
        assert!(extract_profiles(&mut profiles, &[engrave_op()]).ids_exhausted);
        assert_eq!(profiles.len(), 1);
    }

    #[test]
    fn extracted_profiles_get_fresh_nonzero_ids() {
        let mut profiles = vec![profile(7)];
        let found = extract_profiles(&mut profiles, &[engrave_op()]);
        assert_eq!(found.added, 1);
        assert_eq!(profiles.last().map(|p| p.id), Some(8));
    }
}

/// A reusable operation preset: a kind plus its settings, stored in the app
/// preferences so it works in every document (OP-03).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    /// Stable identity for the library (dedupe, import and future links).
    #[serde(default)]
    pub id: u64,
    pub name: String,
    pub kind: stencilcraft_doc::OperationKind,
    pub settings: stencilcraft_doc::OperationSettings,
    /// `#rrggbb`; linked operations show it as their swatch colour.
    #[serde(default)]
    pub color: String,
}

impl Profile {
    pub fn new(
        id: u64,
        name: impl Into<String>,
        kind: stencilcraft_doc::OperationKind,
        color: impl Into<String>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            settings: stencilcraft_doc::OperationSettings::default(),
            color: color.into(),
        }
    }

    /// The parameter summary shown under the profile name.
    pub fn summary(&self) -> String {
        let s = &self.settings;
        format!(
            "{}% · {} mm/min · {}× · focus {} · kerf {}",
            s.power, s.speed_mm_per_min, s.passes, s.focus_mm, s.kerf_mm
        )
    }
}

/// The built-in operation profiles (OP-03): a base kind and the settings a
/// freshly created operation of that kind carries. `Guide` is canvas-only and
/// has no profile.
pub const BASE_PROFILES: [(u64, stencilcraft_doc::OperationKind, &str, &str); 3] = [
    (1, stencilcraft_doc::OperationKind::Cut, "Cut", "#e5484d"),
    (
        2,
        stencilcraft_doc::OperationKind::Score,
        "Score",
        "#f5a524",
    ),
    (
        3,
        stencilcraft_doc::OperationKind::Engrave,
        "Engrave",
        "#30a46c",
    ),
];

/// The identity of a profile's kind+settings, used to dedupe extraction and to
/// derive operation links. `f64` rules out `Hash`, so serialize instead.
pub fn profile_key(
    kind: stencilcraft_doc::OperationKind,
    settings: &stencilcraft_doc::OperationSettings,
) -> String {
    serde_json::to_string(&(kind, settings)).unwrap_or_default()
}

/// The largest profile id: profiles are stored in TOML, whose integers are signed 64-bit.
const MAX_PROFILE_ID: u64 = i64::MAX as u64;

/// The next free profile id after the highest in `profiles`, or `None` when the id space
/// is used up. Id 0 is reserved and never handed out.
pub fn next_profile_id(profiles: &[Profile]) -> Option<u64> {
    let next = profiles
        .iter()
        .map(|p| p.id)
        .max()
        .unwrap_or(0)
        .checked_add(1)?;
    (next <= MAX_PROFILE_ID).then_some(next)
}

/// What [`extract_profiles`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extraction {
    /// Profiles added to the library.
    pub added: usize,
    /// Extraction stopped early because no profile id was left to hand out.
    pub ids_exhausted: bool,
}

/// Extract a profile from every operation whose kind+settings are not already
/// in the library. A name taken by an existing profile falls back to
/// `Perfil (N)`. When no id is left the extraction stops without adding an
/// invalid profile.
pub fn extract_profiles(
    profiles: &mut Vec<Profile>,
    ops: &[stencilcraft_doc::Operation],
) -> Extraction {
    let mut added = 0;
    for op in ops {
        if op.kind == stencilcraft_doc::OperationKind::Guide {
            continue;
        }
        let key = profile_key(op.kind, &op.settings);
        if profiles
            .iter()
            .any(|p| profile_key(p.kind, &p.settings) == key)
        {
            continue;
        }
        let Some(id) = next_profile_id(profiles) else {
            return Extraction {
                added,
                ids_exhausted: true,
            };
        };
        let mut name = op.name.clone();
        if profiles.iter().any(|p| p.name == name) {
            let mut n = 1;
            loop {
                let candidate = format!("Perfil ({n})");
                if !profiles.iter().any(|p| p.name == candidate) {
                    name = candidate;
                    break;
                }
                n += 1;
            }
        }
        profiles.push(Profile {
            id,
            name,
            kind: op.kind,
            settings: op.settings.clone(),
            color: op.color.clone().unwrap_or_else(|| "#9aa0a6".to_string()),
        });
        added += 1;
    }
    Extraction {
        added,
        ids_exhausted: false,
    }
}

/// The profile an operation is linked to, if any: same kind and settings and
/// not explicitly unlinked this session. Editing the settings unlinks it.
pub fn operation_profile<'a>(
    op: &stencilcraft_doc::Operation,
    profiles: &'a [Profile],
    detached: &std::collections::BTreeSet<u64>,
) -> Option<&'a str> {
    linked_profile(op, profiles, detached).map(|p| p.name.as_str())
}

/// The profile an operation is linked to, for its swatch colour.
pub fn matching_profile<'a>(
    op: &stencilcraft_doc::Operation,
    profiles: &'a [Profile],
) -> Option<&'a Profile> {
    profiles
        .iter()
        .find(|p| p.kind == op.kind && p.settings == op.settings)
}

fn linked_profile<'a>(
    op: &stencilcraft_doc::Operation,
    profiles: &'a [Profile],
    detached: &std::collections::BTreeSet<u64>,
) -> Option<&'a Profile> {
    if detached.contains(&op.id) {
        return None;
    }
    matching_profile(op, profiles)
}

/// How many operations in the document are linked to `profile` right now.
pub fn linked_count(
    profile: &Profile,
    ops: &[stencilcraft_doc::Operation],
    detached: &std::collections::BTreeSet<u64>,
) -> usize {
    ops.iter()
        .filter(|op| {
            !detached.contains(&op.id) && op.kind == profile.kind && op.settings == profile.settings
        })
        .count()
}

/// Whether applying `profile` would change this operation's kind or settings.
pub fn profile_differs(op: &stencilcraft_doc::Operation, profile: &Profile) -> bool {
    op.kind != profile.kind || op.settings != profile.settings
}

/// `#rrggbb` → egui colour; unparseable text falls back to the muted ink.
pub fn profile_color(profile: &Profile) -> egui::Color32 {
    stencilcraft_ui_egui::parse_hex_colour(&profile.color)
        .unwrap_or(egui::Color32::from_rgb(0x9a, 0xa0, 0xa6))
}
