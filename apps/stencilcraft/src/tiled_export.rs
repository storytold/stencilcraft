//! File › Export › Tiled SVG Sheets: the dialog that asks for the sheet size, the overlap
//! and the registration marks, shows how many sheets those settings give, and writes them.

use serde::{Deserialize, Serialize};

/// The tiled-export settings last used, kept in the preferences.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TiledSheetPrefs {
    pub sheet_w_mm: f64,
    pub sheet_h_mm: f64,
    /// The strip neighbouring sheets share.
    pub overlap_mm: f64,
    /// Registration marks on every sheet: tiled jobs are assembled by hand.
    pub marks: bool,
}

impl Default for TiledSheetPrefs {
    fn default() -> Self {
        Self {
            sheet_w_mm: 300.0,
            sheet_h_mm: 300.0,
            overlap_mm: 10.0,
            marks: true,
        }
    }
}

/// The open dialog: the settings being edited and what they would produce.
#[derive(Clone, Debug, PartialEq)]
pub struct TiledExportDialog {
    pub draft: TiledSheetPrefs,
    /// The sheet count (or the tiling error) for `draft`, with the document state it was
    /// worked out for; tiling clips every shape, so it runs once per change, not per frame.
    counted: Option<Counted>,
}

#[derive(Clone, Debug, PartialEq)]
struct Counted {
    draft: TiledSheetPrefs,
    engine: u64,
    revision: u64,
    sheets: Result<usize, String>,
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::{Counted, TiledExportDialog, TiledSheetPrefs};
    use crate::StencilApp;
    use crate::i18n;
    use craft_theme::variant::Tone;
    use craft_ui::choice::Checkbox;
    use craft_ui::contract::{Bind, Politeness, Props as _, Show as _, ShowContainer as _};
    use craft_ui::dialog::Dialog;
    use craft_ui::notices::Notice;
    use craft_ui::sections::{DialogRole, FooterButton};
    use eframe::egui;
    use stencilcraft_doc::Document;
    use stencilcraft_tiling::SheetOptions;

    /// The longest sheet side the dialog accepts, millimetres.
    const MAX_SHEET_MM: f64 = 10_000.0;
    /// The shortest sheet side the dialog accepts, millimetres.
    const MIN_SHEET_MM: f64 = 1.0;

    fn options(prefs: TiledSheetPrefs) -> SheetOptions {
        SheetOptions {
            sheet_w: prefs.sheet_w_mm,
            sheet_h: prefs.sheet_h_mm,
            overlap_mm: prefs.overlap_mm,
            marks: prefs.marks,
        }
    }

    /// What the line under the fields says: the sheet count, or why there is none.
    fn summary(sheets: &Result<usize, String>) -> String {
        match sheets {
            Ok(count) => i18n::fill(
                "{count} sheet(s) will be exported",
                &[("count", &count.to_string())],
            ),
            Err(error) => error.clone(),
        }
    }

    impl StencilApp {
        /// Open the dialog with the settings last used.
        pub(crate) fn open_tiled_export(&mut self) {
            self.tiled_export = Some(TiledExportDialog {
                draft: self.prefs.tiled_sheets,
                counted: None,
            });
        }

        /// The kerf-compensated document cut into sheets, and how many shapes extend past
        /// the page (tiling covers the page only).
        fn tiled_sheets(&self, options: &SheetOptions) -> Result<(Vec<Document>, usize), String> {
            let working =
                stencilcraft_kerf::apply_for_export(&self.engine.doc, &Default::default())
                    .map_err(|e| e.to_string())?;
            let past = stencilcraft_tiling::shapes_past_board(&working);
            let sheets = stencilcraft_tiling::tile_document_with(&working, options)
                .map_err(|e| e.to_string())?;
            if sheets.is_empty() {
                return Err(i18n::t("No sheets contain artwork.").to_string());
            }
            Ok((sheets, past))
        }

        /// How many sheets the open dialog's settings give for the document as it is now;
        /// sheets with nothing on them are not counted, because they are not written.
        pub(crate) fn tiled_export_count(&mut self) -> Option<Result<usize, String>> {
            let dialog = self.tiled_export.as_ref()?;
            let draft = dialog.draft;
            let (engine, revision) = (self.engine.instance_id(), self.engine.revision());
            if let Some(counted) = dialog.counted.as_ref()
                && counted.draft == draft
                && counted.engine == engine
                && counted.revision == revision
            {
                return Some(counted.sheets.clone());
            }
            let sheets = self
                .tiled_sheets(&options(draft))
                .map(|(sheets, _)| sheets.len());
            if let Some(dialog) = self.tiled_export.as_mut() {
                dialog.counted = Some(Counted {
                    draft,
                    engine,
                    revision,
                    sheets: sheets.clone(),
                });
            }
            Some(sheets)
        }

        /// One frame of the dialog.
        pub(crate) fn tiled_export_dialog(&mut self, ui: &mut egui::Ui) {
            let Some(sheets) = self.tiled_export_count() else {
                return;
            };
            let Some(mut draft) = self.tiled_export.as_ref().map(|dialog| dialog.draft) else {
                return;
            };
            let (width, height, overlap) = (
                i18n::t("Sheet width"),
                i18n::t("Sheet height"),
                i18n::t("Overlap"),
            );
            let mut open = true;
            let shown = Dialog::new(i18n::t("Tiled SVG Sheets"))
                .id_salt("tiled-export")
                .opened(Bind::bound(&mut open))
                .buttons([
                    FooterButton::new(i18n::t("Export"), DialogRole::Accept)
                        .enabled(sheets.is_ok()),
                    FooterButton::new(i18n::t("Cancel"), DialogRole::Cancel),
                ])
                .show(ui, |ui, _| {
                    crate::panels::labelled(ui, &width, |ui| {
                        crate::panels::length_drag(
                            ui,
                            "tiled-export-width",
                            &width,
                            &mut draft.sheet_w_mm,
                            MIN_SHEET_MM..=MAX_SHEET_MM,
                        );
                    });
                    crate::panels::labelled(ui, &height, |ui| {
                        crate::panels::length_drag(
                            ui,
                            "tiled-export-height",
                            &height,
                            &mut draft.sheet_h_mm,
                            MIN_SHEET_MM..=MAX_SHEET_MM,
                        );
                    });
                    crate::panels::labelled(ui, &overlap, |ui| {
                        crate::panels::length_drag(
                            ui,
                            "tiled-export-overlap",
                            &overlap,
                            &mut draft.overlap_mm,
                            0.0..=MAX_SHEET_MM,
                        );
                    });
                    let _ = Checkbox::new(Bind::bound(&mut draft.marks))
                        .label(i18n::t("Registration marks"))
                        .id_salt("tiled-export-marks")
                        .show(ui);
                    // A live region: the count follows the fields while focus stays in them.
                    let tone = if sheets.is_ok() {
                        Tone::Neutral
                    } else {
                        Tone::Warn
                    };
                    let _ = Notice::new(tone, summary(&sheets))
                        .announce(Politeness::Polite)
                        .id_salt("tiled-export-summary")
                        .show(ui);
                });
            if let Some(dialog) = self.tiled_export.as_mut() {
                dialog.draft = draft;
            }
            if shown.output.picked == Some(0) {
                self.accept_tiled_export();
            } else if !open || shown.output.closed.is_some() {
                self.tiled_export = None;
            }
        }

        /// Ask for the folder and remember the settings only after successfully writing
        /// the sheets. Settings that cannot be tiled write nothing and leave the dialog
        /// open with the reason.
        pub(crate) fn accept_tiled_export(&mut self) {
            let Some(draft) = self.tiled_export.as_ref().map(|dialog| dialog.draft) else {
                return;
            };
            let (sheets, past) = match self.tiled_sheets(&options(draft)) {
                Ok(tiled) => tiled,
                Err(e) => {
                    self.status = format!("tiling error: {e}");
                    return;
                }
            };
            self.tiled_export = None;
            let Some(dir) = self.picker.folder() else {
                return;
            };
            if self.write_tiled_sheets(&sheets, past, &dir) && self.prefs.tiled_sheets != draft {
                self.prefs.tiled_sheets = draft;
                self.save_prefs();
            }
        }

        /// Write `sheet_NN.svg` for every sheet and `preview.svg` into `dir`, and report
        /// the result on the status line.
        fn write_tiled_sheets(&mut self, sheets: &[Document], past: usize, dir: &std::path::Path) -> bool {
            let mut saved = 0usize;
            let mut failed = 0usize;
            let mut first_error: Option<String> = None;
            for (i, sheet_doc) in sheets.iter().enumerate() {
                let out_file = dir.join(format!("sheet_{:02}.svg", i + 1));
                let write_res = stencilcraft_import::write_document(sheet_doc, "svg", 300.0)
                    .map_err(|e| e.to_string())
                    .and_then(|svg| {
                        std::fs::write(&out_file, svg)
                            .map_err(|e| format!("{}: {e}", out_file.display()))
                    });
                match write_res {
                    Ok(()) => saved += 1,
                    Err(err) => {
                        failed += 1;
                        if first_error.is_none() {
                            first_error = Some(err);
                        }
                    }
                }
            }
            // One page showing every sheet, so the job can be checked without opening the
            // sheets one by one.
            let preview_path = dir.join("preview.svg");
            let preview = stencilcraft_svg::export_tile_preview(
                sheets,
                &stencilcraft_svg::TilePreviewOptions::default(),
            )
            .and_then(|svg| {
                std::fs::write(&preview_path, svg).map_err(|e| {
                    stencilcraft_svg::SvgError::Write(format!("{}: {e}", preview_path.display()))
                })
            });
            let complete = failed == 0 && preview.is_ok();
            self.status = match (failed, first_error, preview) {
                (0, _, Ok(())) => format!(
                    "exported {saved} tiled sheets and preview.svg to {}",
                    dir.display()
                ),
                (0, _, Err(e)) => format!(
                    "exported {saved} tiled sheets to {} (preview failed: {e})",
                    dir.display()
                ),
                (n, err, Ok(())) => format!(
                    "exported {saved} tiled sheets ({n} failed: {}) and preview.svg to {}",
                    err.as_deref().unwrap_or("write error"),
                    dir.display()
                ),
                (n, err, Err(e)) => format!(
                    "exported {saved} tiled sheets ({n} failed: {}) to {} (preview failed: {e})",
                    err.as_deref().unwrap_or("write error"),
                    dir.display()
                ),
            };
            if let Some(warning) = crate::tiling_past_page_warning(past) {
                self.status = format!("{}. {warning}", self.status);
            }
            complete
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::TopMenuAction;
        use crate::pickers::{Pick, Picker};
        use crate::ui_e2e::{click, has_label_containing, settle};
        use egui_kittest::Harness;
        use egui_kittest::kittest::{NodeT as _, Queryable as _};
        use std::path::{Path, PathBuf};
        use stencilcraft_engine::Command;

        /// An app whose document has one square in a corner of the page, a quarter of
        /// the page's shorter side across.
        fn app_with_square() -> StencilApp {
            let mut app = StencilApp::new(None);
            let side = short_side(&app) / 4.0;
            app.run_command(Command::ShapeAddRect {
                x: side / 4.0,
                y: side / 4.0,
                width: side,
                height: side,
            });
            app
        }

        fn short_side(app: &StencilApp) -> f64 {
            let board = &app.engine.doc.board;
            board.width_mm.min(board.height_mm)
        }

        fn scratch_dir(name: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!(
                "sc-tiled-export-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&dir).unwrap();
            dir
        }

        fn sheet_files(dir: &Path) -> usize {
            std::fs::read_dir(dir)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("sheet_"))
                .count()
        }

        /// Export the app's document into a fresh folder with square sheets of `side` mm
        /// that share nothing.
        fn export_with_side(app: &mut StencilApp, side: f64) -> PathBuf {
            let dir = scratch_dir("side");
            app.picker = Picker::scripted([Pick::Path(dir.clone())]);
            app.handle_menu_action(TopMenuAction::ExportTiledSvg);
            let dialog = app.tiled_export.as_mut().unwrap();
            dialog.draft.sheet_w_mm = side;
            dialog.draft.sheet_h_mm = side;
            dialog.draft.overlap_mm = 0.0;
            app.accept_tiled_export();
            dir
        }

        #[test]
        fn a_smaller_sheet_exports_more_sheet_files_and_the_choice_is_remembered() {
            let mut app = app_with_square();
            let page = short_side(&app);
            let large = export_with_side(&mut app, page);
            let small = export_with_side(&mut app, page / 16.0);

            assert!(
                sheet_files(&small) > sheet_files(&large),
                "small: {}, large: {}",
                sheet_files(&small),
                sheet_files(&large)
            );
            assert!(small.join("preview.svg").exists());

            // The next export starts from the size last used, not the built-in one.
            app.handle_menu_action(TopMenuAction::ExportTiledSvg);
            let reopened = app.tiled_export.as_ref().unwrap().draft;
            assert_eq!(reopened.sheet_w_mm, page / 16.0);
            assert_ne!(reopened, TiledSheetPrefs::default());

            let _ = std::fs::remove_dir_all(large);
            let _ = std::fs::remove_dir_all(small);
        }

        #[test]
        fn the_count_shown_is_the_number_of_sheet_files_written() {
            let mut app = app_with_square();
            let dir = scratch_dir("count");
            app.picker = Picker::scripted([Pick::Path(dir.clone())]);
            app.handle_menu_action(TopMenuAction::ExportTiledSvg);
            let board = app.engine.doc.board.clone();
            let draft = &mut app.tiled_export.as_mut().unwrap().draft;
            draft.sheet_w_mm = board.width_mm / 8.0;
            draft.sheet_h_mm = board.height_mm / 8.0;
            draft.overlap_mm = 0.0;
            let draft = *draft;

            let shown = app.tiled_export_count().unwrap().unwrap();
            app.accept_tiled_export();

            assert_eq!(sheet_files(&dir), shown);
            // Sheets with nothing on them are neither counted nor written: the page has
            // room for more sheets than the square touches.
            let covering = stencilcraft_tiling::layout(
                board.width_mm,
                board.height_mm,
                draft.sheet_w_mm,
                draft.sheet_h_mm,
                draft.overlap_mm,
            )
            .unwrap()
            .len();
            assert!(shown > 1, "shown {shown}");
            assert!(shown < covering, "shown {shown}, covering {covering}");
            let _ = std::fs::remove_dir_all(dir);
        }

        #[test]
        fn an_overlap_as_wide_as_the_sheet_exports_nothing_and_is_not_remembered() {
            let mut app = app_with_square();
            let dir = scratch_dir("invalid");
            app.picker = Picker::scripted([Pick::Path(dir.clone())]);
            app.handle_menu_action(TopMenuAction::ExportTiledSvg);
            let dialog = app.tiled_export.as_mut().unwrap();
            dialog.draft.overlap_mm = dialog.draft.sheet_w_mm;

            assert!(app.tiled_export_count().unwrap().is_err());
            app.accept_tiled_export();

            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
            assert_eq!(app.picker.remaining(), Some(1), "no folder was asked for");
            assert!(app.tiled_export.is_some(), "the dialog stays to be fixed");
            assert_eq!(app.prefs.tiled_sheets, TiledSheetPrefs::default());
            assert!(app.status.contains("overlap"), "status: {}", app.status);
            let _ = std::fs::remove_dir_all(dir);
        }

        #[test]
        fn a_failed_write_keeps_the_last_successful_settings() {
            let mut app = app_with_square();
            let dir = scratch_dir("failed-write");
            let file = dir.join("not-a-folder");
            std::fs::write(&file, b"occupied").unwrap();
            app.picker = Picker::scripted([Pick::Path(file)]);
            app.handle_menu_action(TopMenuAction::ExportTiledSvg);
            let old = app.prefs.tiled_sheets;
            app.tiled_export.as_mut().unwrap().draft.marks = !old.marks;
            app.accept_tiled_export();
            assert_eq!(app.prefs.tiled_sheets, old);
            assert!(app.status.contains("failed"), "{}", app.status);
            let _ = std::fs::remove_dir_all(dir);
        }

        #[test]
        fn preferences_saved_before_the_setting_existed_still_load() {
            let mut old = serde_json::to_value(crate::UserPrefs::default()).unwrap();
            old.as_object_mut().unwrap().remove("tiled_sheets");

            let prefs: crate::UserPrefs = serde_json::from_value(old).unwrap();

            assert_eq!(prefs.tiled_sheets, TiledSheetPrefs::default());
        }

        fn boot(app: StencilApp) -> Harness<'static, StencilApp> {
            let mut h = Harness::builder()
                .with_size([680.0, 800.0])
                .with_step_dt(0.05)
                .with_max_steps(crate::ui_e2e::MAX_SETTLE_STEPS)
                .with_context_setup(|ctx| {
                    crate::framework::install_headless(ctx).expect("install runtime");
                })
                .build_ui_state(|ui, app: &mut StencilApp| app.tiled_export_dialog(ui), app);
            settle(&mut h);
            h
        }

        #[test]
        fn the_dialog_names_its_fields_shows_the_count_and_export_writes_the_sheets() {
            let mut app = app_with_square();
            let dir = scratch_dir("dialog");
            app.picker = Picker::scripted([Pick::Path(dir.clone())]);
            app.handle_menu_action(TopMenuAction::ExportTiledSvg);
            let expected = app.tiled_export_count().unwrap().unwrap();
            let mut h = boot(app);

            // The accessibility tree: every control is reachable by its visible label.
            for label in ["Sheet width", "Sheet height", "Overlap"] {
                assert!(
                    h.query_all_by_role_and_label(egui::accesskit::Role::SpinButton, label)
                        .next()
                        .is_some(),
                    "no number field named {label}"
                );
            }
            assert!(
                h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "Registration marks")
                    .is_some()
            );
            assert!(has_label_containing(
                &h,
                &format!("{expected} sheet(s) will be exported")
            ));

            click(&mut h, "Export");

            assert_eq!(sheet_files(&dir), expected);
            assert!(h.state().tiled_export.is_none(), "the dialog closed");
            let _ = std::fs::remove_dir_all(dir);
        }

        #[test]
        fn settings_that_cannot_be_tiled_show_the_reason_and_disable_export() {
            let mut app = app_with_square();
            app.handle_menu_action(TopMenuAction::ExportTiledSvg);
            let dialog = app.tiled_export.as_mut().unwrap();
            dialog.draft.overlap_mm = dialog.draft.sheet_w_mm;
            let h = boot(app);

            assert!(has_label_containing(&h, "overlap"));
            assert!(!has_label_containing(&h, "will be exported"));
            assert!(
                h.get_by_role_and_label(egui::accesskit::Role::Button, "Export")
                    .accesskit_node()
                    .is_disabled()
            );
        }
    }
}
