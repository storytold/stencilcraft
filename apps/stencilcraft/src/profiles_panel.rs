use crate::StencilApp;
use crate::i18n;
use crate::operations;
use craft_behavior::IconId;
use craft_theme::{ControlSize, Srgba, Variant};
use craft_ui::buttons::{Button, IconButton};
use craft_ui::choice::Swatch;
use craft_ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft_ui::display::{Shade, Text};
use craft_ui::primitives::IconSpec;
use craft_ui::sections::{Panel, Section};
use eframe::egui;
use stencilcraft_engine::Command;
use stencilcraft_engine::document::DocumentCommand;

impl StencilApp {
    /// Operation profiles panel (OP-03): reusable kind+settings stored in the
    /// app preferences. Clicking the name (or Link) applies the profile to the
    /// selected operations; Unlink detaches without changing their settings;
    /// the cog edits the profile's parameters.
    pub fn profiles_panel(&mut self, ui: &mut egui::Ui) {
        let mut link: Option<usize> = None;
        let mut edit: Option<(usize, egui::Response)> = None;
        let mut recolor_click: Option<(usize, egui::Response)> = None;
        let mut extract = false;
        let mut import = false;
        let mut export = false;
        let open_id = egui::Id::unique("stencilcraft-new-profile-open");
        let mut new_profile_open = ui.data(|data| data.get_temp::<bool>(open_id).unwrap_or(false));
        let mut new_profile_anchor: Option<egui::Response> = None;
        let mut toggle_new_profile = false;

        Panel::new("Profiles")
            .footer(|ui, _| {
                // Right to left, as the former panel footer: Extract sits at the edge.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if IconButton::new(IconId::new("eyedropper"))
                        .label("Extract profiles")
                        .size(ControlSize::Sm)
                        .show(ui)
                        .response
                        .on_hover_text("Add a profile for each operation whose settings it lacks")
                        .clicked()
                    {
                        extract = true;
                    }
                    let new_profile = IconButton::new(IconId::new("plus"))
                        .label("New profile")
                        .size(ControlSize::Sm)
                        .show(ui)
                        .response
                        .on_hover_text("Create a profile from a tool and strategy");
                    if new_profile.clicked() {
                        toggle_new_profile = true;
                    }
                    new_profile_anchor = Some(new_profile);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        if IconButton::new(IconId::new("folder_open"))
                            .label("Import profiles")
                            .size(ControlSize::Sm)
                            .show(ui)
                            .response
                            .on_hover_text("Load profiles from a JSON file")
                            .clicked()
                        {
                            import = true;
                        }
                        if IconButton::new(IconId::new("open"))
                            .label("Export profiles")
                            .size(ControlSize::Sm)
                            .show(ui)
                            .response
                            .on_hover_text("Save the profile library to a JSON file")
                            .clicked()
                        {
                            export = true;
                        }
                    }
                });
            })
            .show(ui, |ui, _| {
                let _ = Section::fixed("Profiles")
                    .id_salt("profiles-header")
                    .show(ui, |ui, _| {
                        for (index, profile) in self.prefs.profiles.iter().enumerate() {
                            let name = profile.name.clone();
                            let count = operations::linked_count(
                                profile,
                                &self.engine.doc.operations,
                                &self.detached_ops,
                            );
                            let color = operations::profile_color(profile);
                            let summary = match self
                                .prefs
                                .definitions
                                .iter()
                                .find(|definition| definition.id == profile.definition)
                            {
                                Some(definition) => format!(
                                    "{} · {}",
                                    operations::definition_label(definition),
                                    profile.summary()
                                ),
                                None => format!(
                                    "{} · {}",
                                    operations::profile_pair_label(profile),
                                    profile.summary()
                                ),
                            };
                            ui.horizontal(|ui| {
                                let linked_label = if count == 0 {
                                    format!("No operations linked to Profile {name}")
                                } else {
                                    format!("{count} linked to Profile {name}")
                                };
                                // A mark, not a button: a dimly lit link while some operation
                                // uses the profile, and nothing (the room is kept) when none does.
                                ui.scope(|ui| {
                                    if count == 0 {
                                        ui.set_opacity(0.0);
                                    }
                                    let _ = craft_ui::display::Icon::new(IconSpec::svg(
                                        IconId::new("link"),
                                    ))
                                    .label(linked_label)
                                    .enabled(false)
                                    .show(ui);
                                });
                                let swatch = Swatch::new(
                                    format!("Profile colour {name}"),
                                    Srgba::from(color),
                                )
                                .show(ui);
                                if swatch.clicked {
                                    recolor_click = Some((index, swatch.response));
                                }
                                // Visible text is the bare name; the accessible name starts
                                // with it and names the control's role after.
                                if Button::new(format!("{name} profile"))
                                    .painted(name.clone())
                                    .variant(Variant::GHOST)
                                    .size(ControlSize::Sm)
                                    .room_for("Engrave")
                                    .show(ui)
                                    .response
                                    .on_hover_text(format!(
                                        "Apply the {name} profile to the selected operations"
                                    ))
                                    .clicked()
                                {
                                    link = Some(index);
                                }
                                // The cog keeps the right edge; the description takes the
                                // room left and is cut to one line, as in the former panel.
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let cog = IconButton::new(IconId::new("settings"))
                                            .label(format!("Profile settings {name}"))
                                            .size(ControlSize::Sm)
                                            .show(ui)
                                            .response
                                            .on_hover_text("Edit this profile's parameters");
                                        if cog.clicked() {
                                            edit = Some((index, cog));
                                        }
                                        Text::new(summary)
                                            .shade(Shade::Muted)
                                            .elide(craft_ui::display::Elide::End)
                                            .show(ui);
                                    },
                                );
                            });
                        }
                    });
            });

        if toggle_new_profile {
            new_profile_open = !new_profile_open;
        }
        if new_profile_open {
            if let Some(anchor) = new_profile_anchor {
                self.new_profile_popup(ui, anchor, &mut new_profile_open);
            } else {
                new_profile_open = false;
            }
        }
        ui.data_mut(|data| data.insert_temp(open_id, new_profile_open));

        if let Some((index, anchor)) = recolor_click {
            self.toggle_profile_colour_popup(index, anchor);
        }
        if extract {
            let found = operations::extract_profiles(
                &mut self.prefs.profiles,
                &mut self.prefs.definitions,
                &self.engine.doc.operations,
            );
            self.save_prefs();
            self.status = extraction_status(&found);
        }
        if import {
            self.import_profiles();
        }
        if export {
            self.export_profiles();
        }
        if let Some(index) = link {
            self.request_profile_link(index);
        }
        if let Some((index, anchor)) = edit {
            self.profile_edit = Some((index, anchor));
            self.profile_edit_open = true;
        }
    }

    /// The New profile picker (OUT-07): "In use" reuses every definition already
    /// in the registry, "Other" offers a pair whose definition is created once.
    /// Arrow keys move between entries, Enter chooses, Escape closes.
    fn new_profile_popup(&mut self, ui: &mut egui::Ui, anchor: egui::Response, open: &mut bool) {
        let definitions: Vec<(u64, String)> = self
            .prefs
            .definitions
            .iter()
            .map(|definition| (definition.id, operations::definition_label(definition)))
            .collect();
        let other: Vec<(
            stencilcraft_doc::Process,
            stencilcraft_doc::Strategy,
            String,
        )> = operations::selectable_pairs(&self.prefs.definitions)
            .into_iter()
            .filter(|pair| !pair.defined)
            .map(|pair| {
                (
                    pair.process,
                    pair.strategy,
                    operations::pair_label(pair.process, pair.strategy),
                )
            })
            .collect();
        let mut choice: Option<operations::DefinitionChoice> = None;
        let mut entry_ids: Vec<egui::Id> = Vec::new();

        let _ = craft_ui::popover::Popover::new("New profile", Bind::bound(open))
            .opened_by(&anchor)
            .show(ui, |ui, _| {
                Text::new("In use").shade(Shade::Muted).show(ui);
                for (id, label) in &definitions {
                    let response = Button::new(format!("{label} profile"))
                        .painted(label.clone())
                        .variant(Variant::GHOST)
                        .size(ControlSize::Sm)
                        .show(ui)
                        .response;
                    entry_ids.push(response.id);
                    if response.clicked() {
                        choice = Some(operations::DefinitionChoice::Existing(*id));
                    }
                }
                Text::new("Other").shade(Shade::Muted).show(ui);
                if other.is_empty() {
                    Text::new("Every tool and strategy is in use")
                        .shade(Shade::Muted)
                        .show(ui);
                }
                for (process, strategy, label) in &other {
                    let response = Button::new(format!("{label} profile"))
                        .painted(label.clone())
                        .variant(Variant::GHOST)
                        .size(ControlSize::Sm)
                        .show(ui)
                        .response;
                    entry_ids.push(response.id);
                    if response.clicked() {
                        choice = Some(operations::DefinitionChoice::Pair(*process, *strategy));
                    }
                }
            });

        if let Some(focused) = ui.memory(|memory| memory.focused())
            && let Some(index) = entry_ids.iter().position(|id| *id == focused)
        {
            let down = ui
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
            let up =
                ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
            if down || up {
                let len = entry_ids.len();
                let next = if down {
                    (index + 1) % len
                } else {
                    (index + len - 1) % len
                };
                if let Some(id) = entry_ids.get(next) {
                    ui.memory_mut(|memory| memory.request_focus(*id));
                }
            }
        }

        if let Some(choice) = choice {
            self.status = self.create_profile_from_choice(choice);
            *open = false;
            anchor.request_focus();
        }
    }

    /// Create one profile from the picker and report the outcome on the status
    /// line. An existing definition is reused untouched.
    fn create_profile_from_choice(&mut self, choice: operations::DefinitionChoice) -> String {
        let kind = match choice {
            operations::DefinitionChoice::Existing(id) => self
                .prefs
                .definitions
                .iter()
                .find(|definition| definition.id == id)
                .and_then(|definition| {
                    operations::kind_for(definition.process, definition.strategy)
                }),
            operations::DefinitionChoice::Pair(process, strategy) => {
                operations::kind_for(process, strategy)
            }
        };
        let color = kind
            .map(operations::default_profile_color)
            .unwrap_or("#9aa0a6");
        match operations::new_profile_from_definition(
            &mut self.prefs.definitions,
            &mut self.prefs.profiles,
            choice,
            color,
        ) {
            Ok(index) => {
                let name = self
                    .prefs
                    .profiles
                    .get(index)
                    .map(|profile| profile.name.clone())
                    .unwrap_or_default();
                self.save_prefs();
                i18n::fill("created profile {name}", &[("name", &name)])
            }
            Err(error) => i18n::fill(
                "could not create profile: {error}",
                &[("error", &error.to_string())],
            ),
        }
    }

    /// Apply a profile to the selected operations, asking first when any of
    /// them has a different kind or settings (OP-03).
    fn request_profile_link(&mut self, index: usize) {
        let ids = self.selected_operation_ids();
        self.request_profile_link_to(index, &ids);
    }

    /// Apply profile `index` to exactly `ids`, asking first when any of them has
    /// a different kind or settings. The operation row's link glyph names its
    /// own operation, so it never depends on what is selected.
    pub(crate) fn request_profile_link_to(&mut self, index: usize, ids: &[u64]) {
        let Some(profile) = self.prefs.profiles.get(index) else {
            return;
        };
        let ids = ids.to_vec();
        let name = profile.name.clone();
        if ids.is_empty() {
            self.status = format!("select an operation to link to Profile {name}");
            return;
        }
        let differing = ids
            .iter()
            .filter_map(|id| self.engine.doc.operations.iter().find(|op| op.id == *id))
            .filter(|op| operations::profile_differs(op, profile))
            .count();
        if differing > 0 {
            self.pending_profile_link = Some((index, ids));
            self.profile_link_dialog_open = true;
        } else {
            self.apply_profile_to_selection(index, &ids);
        }
    }

    pub(crate) fn apply_profile_to_selection(&mut self, index: usize, ids: &[u64]) {
        let Some(profile) = self.prefs.profiles.get(index).cloned() else {
            return;
        };
        for id in ids {
            // The kind first: a settings block carrying a strategy only validates once the
            // operation is Engrave, and setting it after would wipe the very strategy we
            // just applied. Then the settings and the colour, and the members never move:
            // they are geometry, not a strategy decision.
            let commands = vec![
                DocumentCommand::OperationSetKind {
                    id: *id,
                    kind: profile.kind,
                },
                DocumentCommand::OperationSetSettings {
                    id: *id,
                    settings: profile.settings.clone(),
                    drop_incompatible_members: false,
                },
                DocumentCommand::OperationSetColor {
                    id: *id,
                    color: Some(profile.color.clone()),
                },
            ];
            for command in commands {
                if let Err(error) = self.run_command_result(Command::Document(command)) {
                    self.status = format!("could not link profile {}: {error}", profile.name);
                    return;
                }
            }
            self.detached_ops.remove(id);
        }
        self.status = format!(
            "linked {} operation(s) to Profile {}",
            ids.len(),
            profile.name
        );
    }

    /// A click on profile `index`'s swatch: closes its popover when it is the open one,
    /// else opens it. A colour edit left in another popover is committed first.
    pub(crate) fn toggle_profile_colour_popup(&mut self, index: usize, anchor: egui::Response) {
        if self.prefs.profiles.get(index).is_none() {
            return;
        }
        let was_open = matches!(self.profile_color_popup, Some((open, _)) if open == index);
        self.commit_colour_edit();
        if !was_open {
            self.color_popup_value = operations::profile_color(&self.prefs.profiles[index]);
            self.color_popup_dirty = false;
            self.profile_color_open = true;
            self.profile_color_popup = Some((index, anchor));
        }
    }

    /// Commit an uncommitted colour edit of whichever colour popover is open, then close
    /// both. The popovers share one working colour, so opening another target without
    /// this would overwrite the edit.
    pub(crate) fn commit_colour_edit(&mut self) {
        if self.color_popup_dirty {
            if let Some((index, _)) = self.profile_color_popup {
                self.commit_profile_color(index);
            } else if let Some((id, _)) = self.color_popup {
                self.commit_operation_colour(id);
            }
        }
        self.profile_color_popup = None;
        self.color_popup = None;
        self.color_popup_dirty = false;
    }

    /// Write the working colour into profile `index`, persist it and repaint
    /// every linked operation.
    pub(crate) fn commit_profile_color(&mut self, index: usize) {
        let c = self.color_popup_value;
        let hex = stencilcraft_doc::canvas::format_hex_color([c.r(), c.g(), c.b()]);
        if let Some(profile) = self.prefs.profiles.get_mut(index) {
            profile.color = hex;
        }
        self.color_popup_dirty = false;
        self.save_prefs();
        self.recolor_linked_operations(index);
    }

    fn recolor_linked_operations(&mut self, index: usize) {
        let Some(profile) = self.prefs.profiles.get(index).cloned() else {
            return;
        };
        let ids: Vec<u64> = self
            .engine
            .doc
            .operations
            .iter()
            .filter(|op| {
                !self.detached_ops.contains(&op.id)
                    && op.kind == profile.kind
                    && op.settings == profile.settings
            })
            .map(|op| op.id)
            .collect();
        for id in ids {
            self.run_command(Command::Document(DocumentCommand::OperationSetColor {
                id,
                color: Some(profile.color.clone()),
            }));
        }
    }

    /// Write the profile library to a JSON file the user picks (OP-03). Only the
    /// profiles importing can take back are written: a Guide profile or an entry
    /// the loader could not read would make the whole file fail to import.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_profiles(&mut self) {
        let Some(path) = self.picker.save(&[], "profiles.json") else {
            return;
        };
        let total = self.prefs.profiles.len();
        let importable = exportable(&self.prefs.profiles);
        let written = serde_json::to_string_pretty(&importable)
            .ok()
            .and_then(|json| std::fs::write(&path, json).ok());
        self.status = match written {
            Some(()) => {
                let mut status = format!(
                    "exported {} profile(s) to {}",
                    importable.len(),
                    path.display()
                );
                if importable.len() < total {
                    status.push_str(&format!(
                        "; {} not importable omitted",
                        total - importable.len()
                    ));
                }
                status
            }
            None => "could not export profiles".to_string(),
        };
    }

    /// Merge profiles from a JSON file, skipping kinds+settings already present.
    #[cfg(not(target_arch = "wasm32"))]
    fn import_profiles(&mut self) {
        let Some(path) = self.picker.open(&[("Profiles", &["json"])]) else {
            return;
        };
        let parsed = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<operations::Profile>>(&text).ok());
        match parsed {
            Some(profiles) => {
                let outcome = import_profile_list(
                    profiles,
                    &mut self.prefs.definitions,
                    &mut self.prefs.profiles,
                );
                self.save_prefs();
                let mut status = if outcome.refused {
                    format!(
                        "not imported: more than {} profiles in the file",
                        operations::MAX_SAVED_PROFILES
                    )
                } else {
                    format!("imported {} profile(s)", outcome.added)
                };
                if outcome.skipped > 0 {
                    status.push_str(&format!("; {} skipped", outcome.skipped));
                }
                if outcome.over_capacity > 0 {
                    status.push_str(&format!(
                        "; {} left out, the library holds {} profiles",
                        outcome.over_capacity,
                        operations::MAX_SAVED_PROFILES
                    ));
                }
                self.status = status;
            }
            None => self.status = "could not import profiles".to_string(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn import_profiles(&mut self) {
        self.status = "importing profiles needs the desktop app".to_string();
    }

    #[cfg(target_arch = "wasm32")]
    fn export_profiles(&mut self) {
        self.status = "exporting profiles needs the desktop app".to_string();
    }
}

/// The profiles a file can carry and a later import can take back: readable, and
/// with a real `(process, strategy)` pair. Guide and unknown kinds are left out,
/// matching [`import_profile_list`]'s skip rule, so export and import agree.
#[cfg(not(target_arch = "wasm32"))]
pub fn exportable(
    profiles: &operations::Lenient<operations::Profile>,
) -> Vec<&operations::Profile> {
    profiles
        .iter()
        .filter(|profile| operations::pair_for_settings(profile.kind, &profile.settings).is_some())
        .collect()
}

/// What importing a profile list did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportOutcome {
    pub added: usize,
    pub skipped: usize,
    /// Profiles left out because the library was already at its saved-profile cap.
    pub over_capacity: usize,
    pub refused: bool,
}

/// Merge a parsed profile list into the library. A file over the saved-profile
/// cap is refused whole, so a huge import changes nothing. Each profile needs a
/// real `(process, strategy)` pair; a Guide or unknown kind is skipped. Existing
/// kind+settings are skipped, a missing, duplicated or unstorable id gets the
/// next free one, and the definition is reused or created by pair. The library
/// never grows past [`operations::MAX_SAVED_PROFILES`]: the entries that do not
/// fit are counted in [`ImportOutcome::over_capacity`].
pub fn import_profile_list(
    imported: Vec<operations::Profile>,
    definitions: &mut operations::Lenient<operations::Definition>,
    profiles: &mut operations::Lenient<operations::Profile>,
) -> ImportOutcome {
    let mut outcome = ImportOutcome::default();
    if imported.len() > operations::MAX_SAVED_PROFILES {
        outcome.refused = true;
        return outcome;
    }
    for mut profile in imported {
        let Some((process, strategy)) =
            operations::pair_for_settings(profile.kind, &profile.settings)
        else {
            outcome.skipped += 1;
            continue;
        };
        if profiles.iter().any(|p| {
            operations::profile_key(p.kind, &p.settings)
                == operations::profile_key(profile.kind, &profile.settings)
        }) {
            outcome.skipped += 1;
            continue;
        }
        if profiles.len() >= operations::MAX_SAVED_PROFILES {
            outcome.over_capacity += 1;
            continue;
        }
        if profile.id == 0
            || profile.id >= operations::MAX_PROFILE_ID
            || profiles.iter().any(|p| p.id == profile.id)
        {
            let Some(id) = operations::next_profile_id(&profiles[..]) else {
                outcome.skipped += 1;
                continue;
            };
            profile.id = id;
        }
        profile.definition =
            operations::ensure_definition(definitions, profiles, process, strategy);
        if profile.color.is_empty() {
            profile.color = "#9aa0a6".to_string();
        }
        profiles.push(profile);
        outcome.added += 1;
    }
    outcome
}

/// The status line for an extraction: what was added, what was reused, and
/// anything the user should know (skipped operations, used-up ids).
pub fn extraction_status(found: &operations::Extraction) -> String {
    let mut parts = Vec::new();
    if found.added == 0 {
        parts.push("no new profiles".to_string());
    } else {
        parts.push(format!("extracted {} profile(s)", found.added));
    }
    if found.created_definitions > 0 {
        parts.push(format!("{} new definition(s)", found.created_definitions));
    }
    if found.reused_definitions > 0 {
        parts.push(format!("{} reused definition(s)", found.reused_definitions));
    }
    if found.skipped_non_finite > 0 {
        parts.push(format!(
            "{} skipped (non-finite settings)",
            found.skipped_non_finite
        ));
    }
    if found.skipped_at_capacity > 0 {
        parts.push(format!(
            "{} left out, the library holds {} profiles",
            found.skipped_at_capacity,
            operations::MAX_SAVED_PROFILES
        ));
    }
    if found.ids_exhausted {
        parts.push("no profile id is left for more".to_string());
    }
    parts.join("; ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const RED: egui::Color32 = egui::Color32::from_rgb(0xff, 0x00, 0x00);

    /// An app whose profile 0's colour popover is open with an uncommitted red edit,
    /// handed to `then` together with a response to anchor the next popover on.
    pub(crate) fn with_pending_profile_edit(then: impl FnOnce(&mut StencilApp, egui::Response)) {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx).unwrap();
        let mut app = StencilApp::new(None);
        let mut then = Some(then);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let anchor = ui.label("anchor");
            app.profile_color_popup = Some((0, anchor.clone()));
            app.color_popup_value = RED;
            app.color_popup_dirty = true;
            if let Some(then) = then.take() {
                then(&mut app, anchor);
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn picking_an_existing_definition_adds_one_profile_and_reuses_the_registry() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx).unwrap();
        let mut app = StencilApp::new(None);
        let definition = app
            .prefs
            .definitions
            .first()
            .map(|definition| definition.id)
            .expect("the base profiles seed at least one definition");
        let definitions_before = app.prefs.definitions.len();
        let profiles_before = app.prefs.profiles.len();

        let status =
            app.create_profile_from_choice(operations::DefinitionChoice::Existing(definition));

        assert!(status.starts_with("created profile"));
        assert_eq!(app.prefs.profiles.len(), profiles_before + 1);
        assert_eq!(
            app.prefs.definitions.len(),
            definitions_before,
            "In use keeps its length"
        );
        assert_eq!(app.prefs.profiles[profiles_before].definition, definition);
    }

    #[test]
    fn a_raster_profile_turns_a_cut_operation_holding_an_image_raster() {
        use stencilcraft_doc::{OperationKind, RasterSettings, Strategy};

        let mut app = StencilApp::new(None);
        app.place_image(stencilcraft_doc::RasterImage {
            id: 0,
            name: "line-and-photo.png".to_string(),
            x_mm: 0.0,
            y_mm: 0.0,
            width_mm: 10.0,
            height_mm: 10.0,
            rotation_deg: 0.0,
            width_px: 120,
            height_px: 144,
            png_base64: String::new().into(),
            original_png_base64: None,
        });
        let image = app.engine.doc.images[0].id;
        app.run_command(Command::ShapeAddRect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        });
        let shape = app
            .engine
            .doc
            .shapes()
            .map(|shape| shape.id)
            .next()
            .expect("one shape");
        // The journey: a Line operation holding the shape, and the image landing in it
        // (a Geometry drag or "Add selection to the operation").
        app.run_command_result(Command::Document(DocumentCommand::OperationCreate {
            name: "cut".to_string(),
            kind: OperationKind::Cut,
            settings: stencilcraft_doc::OperationSettings::default(),
            color: None,
            icon: None,
            members: vec![shape],
        }))
        .expect("operation.create");
        let op = app.engine.doc.operations[0].id;
        app.run_command_result(Command::Document(DocumentCommand::OperationAddMembers {
            id: op,
            ids: vec![image],
        }))
        .expect("operation.add-members");
        let mut profile =
            operations::Profile::new(5, 0, "Laser · Raster", OperationKind::Engrave, "#4fb58a");
        profile.settings = stencilcraft_doc::OperationSettings {
            strategy: Some(Strategy::Raster),
            raster: Some(RasterSettings::default()),
            ..Default::default()
        };
        app.prefs.profiles.push(profile);
        let index = app.prefs.profiles.len() - 1;

        app.apply_profile_to_selection(index, &[op]);

        let op = &app.engine.doc.operations[0];
        assert_eq!(
            op.effective_strategy(),
            Strategy::Raster,
            "the profile's Raster strategy is applied; status: {}",
            app.status
        );
        assert_eq!(op.kind, OperationKind::Engrave);
        assert_eq!(op.members, vec![shape, image], "the members stay");
        assert!(app.status.contains("linked"), "status: {}", app.status);
    }

    #[test]
    fn linking_a_profile_to_a_photo_operation_keeps_its_raster_kind() {
        use stencilcraft_doc::{OperationKind, RasterSettings, Strategy};

        let mut app = StencilApp::new(None);
        app.place_image(stencilcraft_doc::RasterImage {
            id: 0,
            name: "cat-photo.png".to_string(),
            x_mm: 0.0,
            y_mm: 0.0,
            width_mm: 10.0,
            height_mm: 10.0,
            rotation_deg: 0.0,
            width_px: 120,
            height_px: 144,
            png_base64: String::new().into(),
            original_png_base64: None,
        });
        let image = app.engine.doc.images[0].id;
        // Creating the operation is the person's action: a Raster Engrave over the photo.
        app.run_command_result(Command::Document(DocumentCommand::OperationCreate {
            name: "Photo".to_string(),
            kind: OperationKind::Engrave,
            settings: stencilcraft_doc::OperationSettings {
                strategy: Some(Strategy::Raster),
                raster: Some(RasterSettings::default()),
                ..Default::default()
            },
            color: None,
            icon: None,
            members: vec![image],
        }))
        .expect("operation.create");
        eprintln!(
            "DEBUG after create {:?}",
            app.engine.doc.operations[0].members
        );
        let op = app.engine.doc.operations[0].id;

        // A weak Raster profile: the same kind and strategy the photo operation
        // runs, with settings of its own, so the link only changes numbers.
        let mut profile =
            operations::Profile::new(9, 0, "Photo draft", OperationKind::Engrave, "#9aa0a6");
        profile.settings = stencilcraft_doc::OperationSettings {
            strategy: Some(Strategy::Raster),
            raster: Some(RasterSettings {
                line_interval_mm: 0.3,
                ..RasterSettings::default()
            }),
            ..Default::default()
        };
        app.prefs.profiles.push(profile);
        let index = app.prefs.profiles.len() - 1;
        app.apply_profile_to_selection(index, &[op]);

        let op = &app.engine.doc.operations[0];
        assert_eq!(op.members, vec![image]);
        assert_eq!(op.effective_strategy(), Strategy::Raster);
        assert_eq!(
            op.settings.raster.as_ref().map(|r| r.line_interval_mm),
            Some(0.3)
        );
        assert!(app.status.contains("linked"), "status: {}", app.status);
    }

    #[test]
    fn opening_another_profile_swatch_commits_the_pending_colour_first() {
        with_pending_profile_edit(|app, anchor| {
            assert!(app.prefs.profiles.len() >= 2);
            app.toggle_profile_colour_popup(1, anchor);

            assert_eq!(app.prefs.profiles[0].color, "#ff0000");
            assert!(matches!(app.profile_color_popup, Some((1, _))));
            assert!(!app.color_popup_dirty);
            assert_ne!(app.color_popup_value, RED);
        });
    }

    fn imported(
        name: &str,
        kind: stencilcraft_doc::OperationKind,
        power: f64,
    ) -> operations::Profile {
        let mut profile = operations::Profile::new(0, 0, name, kind, "");
        profile.settings = stencilcraft_doc::OperationSettings {
            power,
            ..Default::default()
        };
        profile
    }

    #[test]
    fn import_profiles_skips_existing_and_fills_ids() {
        let mut definitions = operations::Lenient::default();
        let mut profiles = operations::Lenient::default();
        let outcome = import_profile_list(
            vec![
                imported("A", stencilcraft_doc::OperationKind::Cut, 10.0),
                imported("B", stencilcraft_doc::OperationKind::Cut, 10.0),
                imported("C", stencilcraft_doc::OperationKind::Cut, 11.0),
                imported("D", stencilcraft_doc::OperationKind::Engrave, 20.0),
            ],
            &mut definitions,
            &mut profiles,
        );
        assert_eq!(outcome.added, 3);
        assert_eq!(outcome.skipped, 1);
        assert!(!outcome.refused);
        assert_eq!(profiles.len(), 3);
        assert_eq!(definitions.len(), 2);
        for profile in profiles.iter() {
            assert_ne!(profile.id, 0);
            assert_ne!(profile.definition, 0);
            assert_eq!(profile.color, "#9aa0a6", "missing colour gets the default");
            assert!(definitions.iter().any(|d| d.id == profile.definition));
        }
        assert_eq!(
            profiles[0].definition, profiles[1].definition,
            "two Cut profiles share one definition"
        );
        assert_ne!(profiles[0].definition, profiles[2].definition);
    }

    #[test]
    fn import_profiles_skips_guide_and_unknown_kinds() {
        let mut definitions = operations::Lenient::default();
        let mut profiles = operations::Lenient::default();
        let outcome = import_profile_list(
            vec![imported(
                "Guide",
                stencilcraft_doc::OperationKind::Guide,
                10.0,
            )],
            &mut definitions,
            &mut profiles,
        );
        assert_eq!(outcome.added, 0);
        assert_eq!(outcome.skipped, 1);
        assert!(profiles.is_empty());
        assert!(definitions.is_empty());
    }

    #[test]
    fn import_profiles_stops_at_the_remaining_capacity() {
        let mut definitions = operations::Lenient::default();
        let mut profiles = operations::Lenient::default();
        for n in 0..operations::MAX_SAVED_PROFILES - 1 {
            let mut profile = operations::Profile::new(
                n as u64 + 2,
                0,
                format!("P{n}"),
                stencilcraft_doc::OperationKind::Cut,
                "#000000",
            );
            profile.settings.power = 50.0 + n as f64;
            profiles.push(profile);
        }
        let outcome = import_profile_list(
            vec![
                imported("New A", stencilcraft_doc::OperationKind::Cut, 10.0),
                imported("New B", stencilcraft_doc::OperationKind::Cut, 11.0),
                imported("New C", stencilcraft_doc::OperationKind::Engrave, 12.0),
            ],
            &mut definitions,
            &mut profiles,
        );
        assert_eq!(outcome.added, 1, "only the last free slot is filled");
        assert_eq!(outcome.over_capacity, 2);
        assert_eq!(profiles.len(), operations::MAX_SAVED_PROFILES);
    }

    #[test]
    fn import_profiles_reassigns_an_id_too_large_to_hand_out_again() {
        let mut definitions = operations::Lenient::default();
        let mut profiles = operations::Lenient::default();
        let mut profile = imported("Max", stencilcraft_doc::OperationKind::Cut, 10.0);
        profile.id = u64::MAX;
        let outcome = import_profile_list(vec![profile], &mut definitions, &mut profiles);
        assert_eq!(outcome.added, 1);
        assert_ne!(profiles[0].id, u64::MAX);
        assert!(profiles[0].id < operations::MAX_PROFILE_ID);
        assert_eq!(
            operations::next_profile_id(&profiles[..]),
            Some(profiles[0].id + 1),
            "the library can still hand out ids after the import"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn export_omits_guide_profiles_and_unreadable_entries() {
        let mut cut = imported("Cut", stencilcraft_doc::OperationKind::Cut, 10.0);
        cut.id = 1;
        let guide = imported("Guide", stencilcraft_doc::OperationKind::Guide, 10.0);
        let mut list = serde_json::to_value(vec![cut, guide]).unwrap();
        list.as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "id": "not a number" }));
        let loaded: operations::Lenient<operations::Profile> =
            serde_json::from_value(list).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded.unreadable_len(), 1);

        let exportable = exportable(&loaded);
        assert_eq!(exportable.len(), 1, "only the importable Cut profile");
        assert_eq!(exportable[0].name, "Cut");
        let json = serde_json::to_string(&exportable).unwrap();
        let back: Vec<operations::Profile> = serde_json::from_str(&json)
            .expect("what we export is a plain profile list import can read");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "Cut");
    }

    #[test]
    fn import_profiles_refuses_an_oversized_list_without_changing_anything() {
        let mut definitions = operations::Lenient::default();
        let mut profiles = operations::Lenient::default();
        let huge = (0..=operations::MAX_SAVED_PROFILES)
            .map(|n| imported("P", stencilcraft_doc::OperationKind::Cut, n as f64))
            .collect();
        let outcome = import_profile_list(huge, &mut definitions, &mut profiles);
        assert!(outcome.refused);
        assert_eq!(outcome.added, 0);
        assert!(profiles.is_empty());
        assert!(definitions.is_empty());
    }

    #[test]
    fn extraction_status_reports_what_happened() {
        assert_eq!(
            extraction_status(&operations::Extraction::default()),
            "no new profiles"
        );
        let status = extraction_status(&operations::Extraction {
            added: 2,
            reused_definitions: 1,
            created_definitions: 1,
            skipped_non_finite: 1,
            skipped_at_capacity: 1,
            ids_exhausted: true,
        });
        assert!(status.contains("extracted 2 profile(s)"));
        assert!(status.contains("1 new definition(s)"));
        assert!(status.contains("1 reused definition(s)"));
        assert!(status.contains("non-finite"));
        assert!(status.contains("1 left out"));
        assert!(status.contains("no profile id is left"));
    }
}
