//! `ui.find`: the controls of the real window by what assistive technology would call them.
//!
//! While `--control` is on, an egui plugin keeps the AccessKit tree of the last pass (egui sends the whole
//! tree every pass). `ui.find` answers from it: a control is found by its accessible name and role, and
//! comes back with its place in window points, so a test aims at what a user sees and a control with no
//! name or no place is a control no one can reach. A hidden node, and everything below one, is not listed.
//! See `docs/adr/0004-weston-end-to-end-gate.md`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, accesskit};
use serde_json::{Value, json};

/// A control of the last frame.
#[derive(Clone, Debug)]
pub struct Control {
    pub id: u64,
    /// The AccessKit role in lower case with no separators, e.g. `button`, `combobox`, `textinput`.
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    /// Left, top, right, bottom in window points.
    pub rect: [f64; 4],
    pub disabled: bool,
    pub focusable: bool,
    /// The names of the named ancestors, nearest first.
    pub within: Vec<String>,
}

pub type Shared = Arc<Mutex<Vec<Control>>>;

struct AccessPlugin(Shared);

impl egui::Plugin for AccessPlugin {
    fn debug_name(&self) -> &'static str {
        "stencilcraft e2e access snapshot"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if let Some(update) = &output.platform_output.accesskit_update
            && let Ok(mut kept) = self.0.lock()
        {
            *kept = snapshot(update);
        }
    }
}

/// Turns AccessKit on for this window and keeps each pass's tree. Only the control port asks for it:
/// a window nobody drives builds no tree for itself.
pub fn install(ctx: &egui::Context) -> Shared {
    let shared = Shared::default();
    ctx.enable_accesskit();
    ctx.add_plugin(AccessPlugin(Arc::clone(&shared)));
    shared
}

fn role_name(role: accesskit::Role) -> String {
    format!("{role:?}").to_lowercase()
}

fn snapshot(update: &accesskit::TreeUpdate) -> Vec<Control> {
    let nodes: HashMap<accesskit::NodeId, &accesskit::Node> =
        update.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let mut parent: HashMap<accesskit::NodeId, accesskit::NodeId> = HashMap::new();
    for (id, node) in &update.nodes {
        for child in node.children() {
            parent.insert(*child, *id);
        }
    }
    let mut hidden: HashSet<accesskit::NodeId> = HashSet::new();
    let mut pending: Vec<accesskit::NodeId> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.is_hidden())
        .map(|(id, _)| *id)
        .collect();
    while let Some(id) = pending.pop() {
        if hidden.insert(id)
            && let Some(node) = nodes.get(&id)
        {
            pending.extend(node.children().iter().copied());
        }
    }
    update
        .nodes
        .iter()
        .filter(|(id, _)| !hidden.contains(id))
        .filter_map(|(id, node)| {
            let rect = node.bounds()?;
            let mut within = Vec::new();
            let mut at = *id;
            while let Some(up) = parent.get(&at) {
                if let Some(name) = nodes
                    .get(up)
                    .and_then(|n| n.label())
                    .filter(|n| !n.trim().is_empty())
                {
                    within.push(name.to_string());
                }
                at = *up;
            }
            Some(Control {
                id: id.0,
                role: role_name(node.role()),
                name: node.label().unwrap_or_default().to_string(),
                value: node.value().map(str::to_string),
                rect: [rect.x0, rect.y0, rect.x1, rect.y1],
                disabled: node.is_disabled(),
                focusable: node.supports_action(accesskit::Action::Focus),
                within,
            })
        })
        .collect()
}

/// A name compared the way a person reads it: no surrounding white space, no trailing colon, any case.
fn plain(text: &str) -> String {
    text.trim().trim_end_matches(':').trim().to_lowercase()
}

impl Control {
    fn json(&self) -> Value {
        let [x0, y0, x1, y1] = self.rect;
        json!({
            "id": self.id,
            "role": self.role,
            "name": self.name,
            "value": self.value,
            "rect": self.rect,
            "center": [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
            "disabled": self.disabled,
            "focusable": self.focusable,
            "within": self.within,
        })
    }
}

/// `ui.find` `{name?, name_contains?, role?, within?, index?, limit?}`: the matching controls in
/// reading order. `name` is exact (ignoring case, white space and a trailing colon), `name_contains` a
/// substring, `role` an AccessKit role name, `within` the name of an ancestor. With `index` the answer
/// is the one control at that place of the matches, or an error. `reachable: false` lists the controls
/// that have no size on screen too (they are the ones a pointer cannot reach).
pub fn find(controls: &[Control], params: Option<&Value>) -> Result<Value, String> {
    let text = |key: &str| params.and_then(|p| p.get(key)).and_then(Value::as_str);
    let (name, contains, role, within) = (
        text("name").map(plain),
        text("name_contains").map(plain),
        text("role").map(plain),
        text("within").map(plain),
    );
    let index = params.and_then(|p| p.get("index")).and_then(Value::as_u64);
    let limit = params
        .and_then(|p| p.get("limit"))
        .and_then(Value::as_u64)
        .map_or(200, |l| l.min(2000)) as usize;
    let reachable_only = params
        .and_then(|p| p.get("reachable"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut matches: Vec<&Control> = controls
        .iter()
        .filter(|c| !reachable_only || (c.rect[2] - c.rect[0] > 0.5 && c.rect[3] - c.rect[1] > 0.5))
        .filter(|c| name.as_ref().is_none_or(|n| plain(&c.name) == *n))
        .filter(|c| {
            contains
                .as_ref()
                .is_none_or(|n| plain(&c.name).contains(n.as_str()))
        })
        .filter(|c| role.as_ref().is_none_or(|r| plain(&c.role) == *r))
        .filter(|c| {
            within
                .as_ref()
                .is_none_or(|w| c.within.iter().any(|a| plain(a) == *w))
        })
        .collect();
    matches.sort_by(|a, b| {
        (a.rect[1], a.rect[0])
            .partial_cmp(&(b.rect[1], b.rect[0]))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if let Some(index) = index {
        let found = matches
            .get(index as usize)
            .ok_or_else(|| format!("no control at index {index}: {} match", matches.len()))?;
        return Ok(json!({"count": matches.len(), "matches": [found.json()]}));
    }
    Ok(
        json!({"count": matches.len(), "matches": matches.iter().take(limit).map(|c| c.json()).collect::<Vec<_>>()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(role: &str, name: &str, rect: [f64; 4], within: &[&str]) -> Control {
        Control {
            id: 1,
            role: role.into(),
            name: name.into(),
            value: None,
            rect,
            disabled: false,
            focusable: true,
            within: within.iter().map(ToString::to_string).collect(),
        }
    }

    fn sample() -> Vec<Control> {
        vec![
            control("button", "Cut", [10.0, 10.0, 50.0, 30.0], &["Operations"]),
            control("button", "Cut:", [10.0, 40.0, 50.0, 60.0], &["Profiles"]),
            control("label", "Cutting", [0.0, 70.0, 40.0, 90.0], &[]),
            control("button", "Ghost", [5.0, 5.0, 5.0, 5.0], &[]),
        ]
    }

    #[test]
    fn a_name_is_exact_ignoring_case_space_and_a_trailing_colon() {
        let found = find(&sample(), Some(&json!({"name": " cut "}))).unwrap();
        assert_eq!(found["count"], 2);
    }

    #[test]
    fn within_picks_the_panel_and_index_picks_one() {
        let found = find(
            &sample(),
            Some(&json!({"name": "Cut", "within": "Profiles"})),
        )
        .unwrap();
        assert_eq!(found["count"], 1);
        assert_eq!(found["matches"][0]["center"], json!([30.0, 50.0]));
        let second = find(&sample(), Some(&json!({"name": "Cut", "index": 1}))).unwrap();
        assert_eq!(second["matches"][0]["center"], json!([30.0, 50.0]));
        assert!(find(&sample(), Some(&json!({"name": "Cut", "index": 2}))).is_err());
    }

    #[test]
    fn a_control_with_no_size_is_not_reachable_unless_asked() {
        assert_eq!(
            find(&sample(), Some(&json!({"name": "Ghost"}))).unwrap()["count"],
            0
        );
        assert_eq!(
            find(
                &sample(),
                Some(&json!({"name": "Ghost", "reachable": false}))
            )
            .unwrap()["count"],
            1
        );
    }

    #[test]
    fn contains_and_role_narrow_the_matches() {
        let found = find(
            &sample(),
            Some(&json!({"name_contains": "cut", "role": "label"})),
        )
        .unwrap();
        assert_eq!(found["count"], 1);
    }
}
