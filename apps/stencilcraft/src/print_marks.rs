//! Silhouette's Print & Cut panel: registration marks on the page (length, thickness, inset,
//! and compact marks fitted to the design), bleed, a check that the design stays clear of the
//! marks, and printing the page at 100 %.

use craft_ui::choice::{Checkbox, Segmented};
use craft_ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft_ui::layout_components::Row;
use craft_ui::sections::Panel;
use eframe::egui;
use stencilcraft_doc::Document;
use stencilcraft_engine::HardwareCommand;
use stencilcraft_engine::hardware::RegistrationMarks;
use stencilcraft_geom::Shape as _;

use crate::panels::{button, hint, labelled, number_enabled};
use crate::{StencilApp, machine_catalog};

/// Clearance kept between the marks and the design, millimetres.
const MARK_GAP_MM: f64 = 2.0;

/// The marks and bleed (kept in the preferences, like Silhouette's last-used settings).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MarkSettings {
    pub length_mm: f64,
    pub thickness_mm: f64,
    pub inset_mm: f64,
    /// Print past each filled shape's edge so a slightly-off cut shows no white edge.
    pub bleed: bool,
    pub bleed_mm: f64,
    /// Silhouette's Type 2 marks: a bracket at each of the four corners.
    pub four_marks: bool,
    /// Print Cut Lines: the cut outlines print as thin lines too.
    pub print_cut_lines: bool,
    /// Compact marks: the right and bottom marks move in to the design.
    pub compact: bool,
    /// Send tab: have the cutter find the marks before it cuts.
    pub read_on_send: bool,
}

impl Default for MarkSettings {
    fn default() -> Self {
        let [length_mm, thickness_mm, inset_mm] = stencilcraft_ui_egui::DEFAULT_MARK_GEOMETRY;
        Self {
            length_mm,
            thickness_mm,
            inset_mm,
            bleed: false,
            bleed_mm: 0.05 * 25.4,
            four_marks: false,
            print_cut_lines: false,
            compact: false,
            read_on_send: false,
        }
    }
}

impl MarkSettings {
    /// The mark layout: Silhouette's three marks (Type 1) or four corners (Type 2).
    pub fn style(&self) -> stencilcraft_ui_egui::MarkStyle {
        if self.four_marks {
            stencilcraft_ui_egui::MarkStyle::FourCorner
        } else {
            stencilcraft_ui_egui::MarkStyle::Silhouette
        }
    }

    pub fn geometry(&self) -> [f64; 3] {
        [self.length_mm, self.thickness_mm, self.inset_mm]
    }

    /// The area the design must stay in: inside the marks with a small gap.
    pub fn safe_area(&self, width: f64, height: f64) -> stencilcraft_geom::Rect {
        let edge = self.inset_mm + self.thickness_mm + MARK_GAP_MM;
        let top_left = if !self.four_marks {
            self.inset_mm
                + stencilcraft_layout::mark_square_mm(self.length_mm).max(self.thickness_mm)
                + MARK_GAP_MM
        } else {
            edge
        };
        stencilcraft_geom::Rect::new(top_left, top_left, width - edge, height - edge)
    }
}

/// `doc` with a bleed band (the shape grown by `bleed_mm`, in its fill colour) behind every
/// filled shape, for printing.
pub fn with_bleed(doc: &Document, bleed_mm: f64) -> Document {
    let mut out = doc.clone();
    if !(bleed_mm.is_finite() && bleed_mm > 0.0) {
        return out;
    }
    let offset = stencilcraft_kerf::OffsetOptions {
        join: stencilcraft_kerf::JoinStyle::Round,
        ..stencilcraft_kerf::OffsetOptions::default()
    };
    let mut next_id = out.next_shape_id;
    let mut bands = std::collections::HashMap::new();
    for index in 0..out.layers.len() {
        let members = out.layers[index].members.clone();
        let mut kept = Vec::with_capacity(members.len() * 2);
        for id in members {
            let Some(shape) = out.get_shape(id).cloned() else {
                continue;
            };
            if let Some(fill) = shape.production.fill_color.clone()
                && let Ok(grown) = stencilcraft_kerf::offset_path(&shape.path, bleed_mm, &offset)
            {
                let mut band = shape.clone();
                band.id = next_id;
                next_id = next_id.saturating_add(1);
                band.path = grown;
                band.production.line_color = Some(fill);
                band.text = None;
                kept.push(band.id);
                bands.insert(shape.id, band.id);
                out.shapes.push(band);
            }
            kept.push(shape.id);
        }
        out.layers[index].members = kept;
    }
    out.next_shape_id = next_id;
    // The print sheet draws the operations' members, so each band goes before its shape there.
    for operation in &mut out.operations {
        operation.members = std::mem::take(&mut operation.members)
            .into_iter()
            .flat_map(|id| bands.get(&id).copied().into_iter().chain([id]))
            .collect();
    }
    out
}

impl StencilApp {
    /// The Print & Cut page as SVG: the page with its marks, fills and line colours (and bleed).
    pub fn print_sheet_svg(&self) -> Result<String, String> {
        let marks = self.prefs.marks;
        let doc = if marks.bleed {
            with_bleed(&self.engine.doc, marks.bleed_mm)
        } else {
            self.engine.doc.clone()
        };
        let rects = self.page_marks(doc.board.width_mm, doc.board.height_mm);
        stencilcraft_svg::export_print_sheet(&doc, &rects, marks.print_cut_lines)
            .map_err(|e| e.to_string())
    }

    /// Whether the chosen cutter reads four marks. Designing without a cutter allows them.
    fn reads_four_marks(&self) -> bool {
        self.send.model == machine_catalog::DESIGN_ONLY
            || machine_catalog::caps(self.send.model).is_some_and(|c| c.quad_regmarks)
    }

    /// Whether StencilCraft can have the chosen cutter read marks (`cut --regmarks`).
    fn reads_marks(&self) -> bool {
        self.send.model == machine_catalog::DESIGN_ONLY
            || machine_catalog::caps(self.send.model)
                .is_some_and(|c| c.regmarks && c.protocol.is_silhouette())
    }

    /// The mark settings as drawn and printed: Type 2 and compact marks only for a cutter
    /// that reads them.
    pub fn shown_marks(&self) -> MarkSettings {
        let mut marks = self.prefs.marks;
        marks.four_marks &= self.reads_four_marks();
        marks.compact &= self.reads_marks();
        marks
    }

    /// What compact marks are fitted to: the shapes that print (with their bleed and printed
    /// line) and the placed images. `None` when the marks are not compact or nothing prints.
    pub fn compact_art(&self) -> Option<stencilcraft_geom::Rect> {
        let marks = self.shown_marks();
        if !marks.compact {
            return None;
        }
        self.print_bounds().reduce(|a, b| a.union(b))
    }

    /// Use the same painted extents for compact marks and the clearance warning.
    fn print_bounds(&self) -> impl Iterator<Item = stencilcraft_geom::Rect> + '_ {
        let marks = self.prefs.marks;
        let bleed = if marks.bleed && marks.bleed_mm.is_finite() {
            marks.bleed_mm.max(0.0)
        } else {
            0.0
        };
        let doc = &self.engine.doc;
        // A shape that is also in an output operation still prints and cuts.
        let mut guides: std::collections::HashSet<u64> = doc
            .operations
            .iter()
            .filter(|o| o.kind.is_guide())
            .flat_map(|o| o.members.iter().copied())
            .collect();
        for operation in doc.operations.iter().filter(|o| !o.kind.is_guide()) {
            for id in &operation.members {
                guides.remove(id);
            }
        }
        doc.shapes()
            .filter(move |s| !s.hidden && !guides.contains(&s.id))
            .map(move |s| {
                let band = if s.production.fill_color.is_some() {
                    bleed
                } else {
                    0.0
                };
                // The bleed copy has its own stroke, even if the original has no line.
                let line =
                    if band > 0.0 || s.production.line_color.is_some() || marks.print_cut_lines {
                        let default_width = if marks.print_cut_lines { 0.25 } else { 1.0 };
                        s.production
                            .stroke_width_mm
                            .filter(|w| *w > 0.0)
                            .unwrap_or(default_width)
                            / 2.0
                    } else {
                        0.0
                    };
                s.cut_path()
                    .bounding_box()
                    .inflate(band + line, band + line)
            })
            .chain(doc.images.iter().map(stencilcraft_doc::RasterImage::bounds))
    }

    /// The registration marks of a `width` × `height` page, as drawn and printed.
    pub fn page_marks(&self, width: f64, height: f64) -> Vec<[f64; 4]> {
        let marks = self.shown_marks();
        stencilcraft_ui_egui::styled_mark_rects(
            width,
            height,
            marks.geometry(),
            marks.style(),
            self.compact_art(),
        )
    }

    /// The box of the design page's marks, millimetres: its size is their spacing and its
    /// corner the first mark's position.
    fn regmarks_box(&self) -> stencilcraft_geom::Rect {
        let marks = self.shown_marks();
        let art = self.compact_art();
        let page = stencilcraft_layout::PageOptions {
            width_mm: self.engine.doc.board.width_mm,
            height_mm: self.engine.doc.board.height_mm,
            mark_length_mm: marks.length_mm,
            mark_thickness_mm: marks.thickness_mm,
            mark_inset_mm: marks.inset_mm,
            compact: art.is_some(),
            ..stencilcraft_layout::PageOptions::default()
        };
        stencilcraft_layout::marks_box(&page, art)
    }

    /// The `cut --regmarks W,L,X,Y` value for those marks.
    pub fn regmarks_value(&self) -> String {
        let b = self.regmarks_box();
        format!("{:.2},{:.2},{:.2},{:.2}", b.width(), b.height(), b.x0, b.y0)
    }

    /// Whether Send can have the chosen cutter read the shown marks: Type 2 only, the layout
    /// `cut` has a confirmed first-mark position for.
    fn can_send_regmarks(&self) -> bool {
        self.prefs.print_cut_marks
            && self.send.model != machine_catalog::DESIGN_ONLY
            && self.reads_marks()
            && self.shown_marks().four_marks
    }

    /// The marks a cut from the Send tab reads first: `cut --regmarks W,L,X,Y --regmark-quad`.
    fn send_regmarks(&self) -> Option<RegistrationMarks> {
        (self.prefs.marks.read_on_send && self.can_send_regmarks()).then(|| {
            let b = self.regmarks_box();
            RegistrationMarks {
                width: b.width(),
                length: b.height(),
                x: b.x0,
                y: b.y0,
                search: true,
                quad: true,
            }
        })
    }

    /// `command` reading the marks first, when the Send tab asks for that.
    pub(crate) fn with_regmarks(&self, mut command: HardwareCommand) -> HardwareCommand {
        if let Some(marks) = self.send_regmarks()
            && let HardwareCommand::Cut {
                regmarks,
                clip_inset_mm,
                ..
            } = &mut command
        {
            *regmarks = Some(marks);
            // As `cut`: a line outside the marks is refused, not clipped at the cut border.
            *clip_inset_mm = None;
        }
        command
    }

    /// The Send tab's choice to read the marks, shown with marks on for a cutter with a
    /// sensor.
    pub(crate) fn send_regmarks_ui(&mut self, ui: &mut egui::Ui) {
        if !self.prefs.print_cut_marks
            || self.send.model == machine_catalog::DESIGN_ONLY
            || !self.reads_marks()
        {
            return;
        }
        let can = self.can_send_regmarks();
        let shown = self.prefs.marks.read_on_send && can;
        let mut on = shown;
        let _ = Checkbox::new(Bind::bound(&mut on))
            .label(crate::i18n::t("Read Registration Marks"))
            .id_salt("send-regmarks")
            .enabled(can)
            .show(ui);
        if !can {
            hint(
                ui,
                &crate::i18n::t(
                    "Send reads only Type 2 (four) marks. Line Type 1 marks up by hand.",
                ),
            );
        } else if on {
            hint(
                ui,
                &crate::i18n::t(
                    "The cutter looks for the marks, then cuts. Keep Length and Thickness at \
                     their defaults. Use Standard send mode. Not tried on a cutter.",
                ),
            );
        }
        if on != shown {
            self.prefs.marks.read_on_send = on;
            self.save_prefs();
        }
    }

    /// Shapes and images that reach into the marks (outside the safe area).
    pub fn shapes_over_marks(&self) -> usize {
        let doc = &self.engine.doc;
        let safe = self
            .shown_marks()
            .safe_area(doc.board.width_mm, doc.board.height_mm);
        self.print_bounds()
            .filter(|b| b.x0 < safe.x0 || b.y0 < safe.y0 || b.x1 > safe.x1 || b.y1 > safe.y1)
            .count()
    }

    pub fn print_cut_panel(&mut self, ui: &mut egui::Ui) {
        let mut on = self.prefs.print_cut_marks;
        let mut marks = self.prefs.marks;
        let over = if on { self.shapes_over_marks() } else { 0 };
        let quad = self.reads_four_marks();
        let shown_four = marks.four_marks && quad;
        let mut four = shown_four;
        let readable = self.reads_marks();
        let shown_compact = marks.compact && readable;
        let mut compact = shown_compact;
        let how_to_cut = if !readable {
            crate::i18n::t(
                "Print the page at 100 % (no fit to page). StencilCraft cannot have this cutter \
                 read the marks, so line the print up by hand.",
            )
        } else if shown_four {
            let model = if self.send.model == machine_catalog::DESIGN_ONLY {
                "<model>"
            } else {
                self.send.model
            };
            crate::i18n::fill(
                "Print the page at 100 % (no fit to page) and load it with the marks at the top \
                 left. Turn on Read Registration Marks in the Send tab, or cut with \
                 stencilcraft-cli cut --in <file> --model {model} --regmarks {marks} \
                 --regmark-quad. Keep Length and Thickness at their defaults, which both assume. \
                 Not tried on a cutter.",
                &[("model", model), ("marks", &self.regmarks_value())],
            )
        } else {
            crate::i18n::t(
                "Print the page at 100 % (no fit to page) and load it with the marks at the top \
                 left. Send does not read the marks yet.",
            )
        };
        let (mut print, mut defaults) = (false, false);
        // Defaults resets the marks; the Send tab's reading choice stays.
        let default_marks = MarkSettings {
            read_on_send: marks.read_on_send,
            ..MarkSettings::default()
        };
        let _ = Panel::new("Print & Cut")
            .id_salt("stencilcraft-print-cut-panel")
            .show(ui, |ui, _| {
                let _ = Checkbox::new(Bind::bound(&mut on))
                    .label("Show Registration Marks")
                    .show(ui);
                let type_two = Entry::new(true, "Type 2 (four)");
                let styles = [
                    Entry::new(false, "Type 1 (three marks)"),
                    if quad {
                        type_two
                    } else {
                        type_two.disabled_reason("This cutter does not read four marks")
                    },
                ];
                let _ = Segmented::new("Mark style", Bind::bound(&mut four), &styles)
                    .id_salt("marks-style")
                    .enabled(on)
                    .show(ui);
                let _ = Checkbox::new(Bind::bound(&mut compact))
                    .label("Fit Marks to Design")
                    .enabled(on && readable)
                    .show(ui);
                for (label, id, value, range) in [
                    ("Length", "marks-length", &mut marks.length_mm, 2.0..=100.0),
                    (
                        "Thickness",
                        "marks-thickness",
                        &mut marks.thickness_mm,
                        0.1..=5.0,
                    ),
                    ("Inset", "marks-inset", &mut marks.inset_mm, 0.0..=100.0),
                ] {
                    labelled(ui, label, |ui| {
                        number_enabled(ui, id, label, value, range.clone(), "{n} mm", on);
                    });
                }
                Row::new().show(ui, |ui, _| {
                    let _ = Checkbox::new(Bind::bound(&mut marks.bleed))
                        .label("Bleed")
                        .enabled(on)
                        .show(ui);
                    number_enabled(
                        ui,
                        "marks-bleed",
                        "Bleed",
                        &mut marks.bleed_mm,
                        0.0..=10.0,
                        "{n} mm",
                        on && marks.bleed,
                    );
                });
                let _ = Checkbox::new(Bind::bound(&mut marks.print_cut_lines))
                    .label("Print Cut Lines")
                    .enabled(on)
                    .show(ui);
                if over > 0 {
                    hint(
                        ui,
                        &format!(
                            "{over} shape(s) or image(s) reach into the registration marks' \
                             area; move them inside so the cutter can read the marks."
                        ),
                    );
                }
                Row::new().show(ui, |ui, _| {
                    print = button(ui, "Print…", on);
                    defaults = button(ui, "Defaults", on && marks != default_marks);
                });
                hint(ui, &how_to_cut);
            });
        if four != shown_four {
            marks.four_marks = four;
        }
        if compact != shown_compact {
            marks.compact = compact;
        }
        if defaults {
            marks = default_marks;
        }
        let valid = [
            marks.length_mm,
            marks.thickness_mm,
            marks.inset_mm,
            marks.bleed_mm,
        ]
        .iter()
        .all(|v| v.is_finite());
        if (on != self.prefs.print_cut_marks || marks != self.prefs.marks) && valid {
            self.prefs.print_cut_marks = on;
            self.prefs.marks = marks;
            self.save_prefs();
        }
        if print {
            self.print_requested = true;
        }
    }
}

/// Whether a cutter that reads registration marks gets a second job among the `commands` that
/// move material: the first cut leaves the sheet where a later search, or a later cut placed
/// without marks, no longer fits it. USB and Bluetooth give no identity in common, so the same
/// model reached both ways counts as one cutter.
pub(crate) fn marks_conflict<'a>(commands: impl Iterator<Item = &'a HardwareCommand>) -> bool {
    let cuts: Vec<_> = commands
        .filter_map(|command| match command {
            HardwareCommand::Cut {
                model,
                location,
                bluetooth,
                regmarks,
                send: true,
                ..
            } => {
                let (link, at) = match bluetooth {
                    Some(b) => (Some(b.ble), b.address.as_str()),
                    None => (None, location.as_str()),
                };
                Some((link, at, model, regmarks.is_some()))
            }
            _ => None,
        })
        .collect();
    cuts.iter()
        .enumerate()
        .filter(|(_, cut)| cut.3)
        .any(|(i, &(link, at, model, _))| {
            cuts.iter().enumerate().any(|(j, other)| {
                i != j
                    && if link == other.0 {
                        at == other.1
                    } else {
                        model == other.2
                    }
            })
        })
}

pub(crate) fn one_job_for_marks() -> String {
    crate::i18n::t(
        "A cutter that reads registration marks takes one job per send. Use Standard send mode \
         and one copy, send this job by itself, or turn off Read Registration Marks and queue \
         the design again.",
    )
}

/// Why none of `jobs` may be sent, when registration marks rule one of them out. Checked before
/// the first goes out, so a later one is not refused with the sheet already cut.
pub(crate) fn marks_refusal(jobs: &[(Document, HardwareCommand)]) -> Option<String> {
    if marks_conflict(jobs.iter().map(|(_, command)| command)) {
        return Some(one_job_for_marks());
    }
    jobs.iter().find_map(|(doc, command)| match command {
        HardwareCommand::Cut {
            model,
            regmarks: Some(_),
            send: true,
            ..
        } => stencilcraft_engine::hardware::plot_data(doc, command)
            .err()
            .map(|error| format!("{model}: {error}")),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use stencilcraft_engine::Command;

    #[test]
    fn send_reads_type_two_marks_and_not_type_one() {
        let mut app = StencilApp::new(None);
        app.select_machine("cameo-5-alpha");
        app.run_command(Command::ShapeAddRect {
            x: 40.0,
            y: 40.0,
            width: 10.0,
            height: 10.0,
        });
        app.prefs.print_cut_marks = true;
        app.prefs.marks = MarkSettings {
            read_on_send: true,
            ..MarkSettings::default()
        };
        let searches = |app: &StencilApp| {
            let jobs = app.send_jobs(false);
            let (doc, command) = jobs.first().expect("job");
            let bytes = stencilcraft_engine::hardware::plot_data(doc, command).expect("encodes");
            bytes.windows(6).any(|w| w == b"TB124,")
        };
        assert!(!searches(&app), "Type 1 has no confirmed mark position");
        app.prefs.marks.four_marks = true;
        assert!(searches(&app), "the cut starts with the four-mark search");
    }

    #[test]
    fn a_cutter_that_reads_marks_takes_one_job_per_send() {
        let mut app = StencilApp::new(None);
        app.select_machine("cameo-5-alpha");
        app.run_command(Command::ShapeAddRect {
            x: 40.0,
            y: 40.0,
            width: 10.0,
            height: 10.0,
        });
        app.prefs.print_cut_marks = true;
        app.prefs.marks = MarkSettings {
            read_on_send: true,
            four_marks: true,
            ..MarkSettings::default()
        };
        let marked = app.send_jobs(true).remove(0).1;
        // `marked`, or an ordinary job, at another USB location or Bluetooth address.
        let job = |reads: bool, at: &str, ble: bool, name: &str| {
            let mut command = marked.clone();
            if let HardwareCommand::Cut {
                model,
                location,
                bluetooth,
                regmarks,
                ..
            } = &mut command
            {
                *model = name.into();
                *location = at.into();
                *bluetooth = ble.then(|| stencilcraft_engine::hardware::BluetoothTarget {
                    address: at.into(),
                    channel: 1,
                    ble,
                });
                if !reads {
                    *regmarks = None;
                }
            }
            command
        };
        let a = job(true, "1-1", false, "cameo-5-alpha");
        let plain = job(false, "1-1", false, "cameo-5-alpha");
        let other = job(false, "1-2", false, "cameo-5-alpha");
        let wireless = job(false, "AA", true, "cameo-5-alpha");
        let another_model = job(false, "AA", true, "cameo-4");
        for (jobs, refused) in [
            ([&a, &plain], true),
            ([&plain, &a], true),
            ([&a, &a], true),
            ([&a, &wireless], true),
            ([&plain, &plain], false),
            ([&a, &other], false),
            ([&a, &another_model], false),
        ] {
            assert_eq!(marks_conflict(jobs.into_iter()), refused, "{jobs:?}");
        }
        let validate = app.send_jobs(false).remove(0).1;
        assert!(!marks_conflict([&validate, &validate].into_iter()));

        // A second copy is refused when added; a queue that holds one anyway is kept.
        app.queue_current(2);
        assert!(app.send.queue.is_empty());
        app.queue_current(1);
        app.send.queue[0].repeat = 2;
        app.status.clear();
        app.send_queue(crate::framework::root_wake(&egui::Context::default()));
        assert_eq!(app.send.queue.len(), 1);
        assert!(!app.send.busy);
        assert_eq!(app.status, one_job_for_marks());
    }

    #[test]
    fn clearance_includes_bleed_only_for_filled_shapes() {
        let mut app = StencilApp::new(None);
        app.prefs.print_cut_marks = true;
        app.prefs.marks = MarkSettings::default();
        let edge = app.prefs.marks.safe_area(100., 100.).x0;
        app.run_command(Command::ShapeAddRect {
            x: edge + 1.,
            y: edge + 1.,
            width: 10.,
            height: 10.,
        });
        let id = app.engine.doc.shapes().last().unwrap().id;
        app.prefs.marks.bleed = true;
        app.prefs.marks.bleed_mm = 4.;
        assert_eq!(app.shapes_over_marks(), 0);
        app.set_selection([id]);
        app.set_selection_colour(
            crate::colour_panels::ColourTarget::Fill,
            Some("#ff0000".into()),
        );
        assert_eq!(app.shapes_over_marks(), 1);
        app.prefs.marks.bleed = false;
        assert_eq!(app.shapes_over_marks(), 0);
    }

    #[test]
    fn marks_bleed_and_the_safe_area() {
        let mut app = StencilApp::new(None);
        app.run_command(Command::ShapeAddRect {
            x: 1.0,
            y: 1.0,
            width: 10.0,
            height: 10.0,
        });
        app.run_command(Command::ShapeAddRect {
            x: 40.0,
            y: 40.0,
            width: 10.0,
            height: 10.0,
        });
        app.prefs.print_cut_marks = true;
        assert_eq!(
            app.shapes_over_marks(),
            1,
            "the corner rectangle is over the marks"
        );
        let id = app.engine.doc.shapes().map(|s| s.id).last().expect("rect");
        app.set_selection([id]);
        app.set_selection_colour(
            crate::colour_panels::ColourTarget::Fill,
            Some("#ff0000".into()),
        );
        let bled = with_bleed(&app.engine.doc, 1.0);
        assert_eq!(bled.shapes().count(), 3, "one band behind the filled shape");
        let band = bled
            .shapes()
            .find(|s| s.id >= app.engine.doc.next_shape_id)
            .expect("band");
        let b = band.path.bounding_box();
        assert!((b.width() - 12.0).abs() < 1e-6, "grown by the bleed: {b:?}");
        let plain = app.print_sheet_svg().expect("sheet");
        app.prefs.marks.bleed = true;
        let svg = app.print_sheet_svg().expect("sheet");
        assert_eq!(
            svg.matches("<path").count(),
            plain.matches("<path").count() + 1,
            "the bleed band prints"
        );
        assert!(svg.contains("registration-marks"));
        assert_eq!(
            svg.matches("<rect").count(),
            5,
            "square and two brackets: {svg}"
        );
        // Type 2 marks put a bracket at every corner; Print Cut Lines draws the outlines. A
        // cutter that reads only three marks keeps Type 1.
        app.prefs.marks.four_marks = true;
        app.prefs.marks.print_cut_lines = true;
        app.send.model = "cameo-4";
        let three = app.print_sheet_svg().expect("sheet");
        assert_eq!(three.matches("<rect").count(), 5, "no four marks: {three}");
        app.send.model = "cameo-5-alpha";
        let four = app.print_sheet_svg().expect("sheet");
        assert!(
            four.matches("<rect").count() > 5,
            "more marks than Type 1: {four}"
        );
        assert!(four.contains("stroke: #000000"));
    }

    #[test]
    fn square_clearance_and_bleed_field_enablement() {
        use egui_kittest::{
            Harness,
            kittest::{NodeT as _, Queryable as _},
        };

        let mut app = StencilApp::new(None);
        app.prefs.print_cut_marks = true;
        app.prefs.marks = MarkSettings::default();
        let inset = app.prefs.marks.inset_mm;
        let thickness = app.prefs.marks.thickness_mm;

        // Inside the top-left 5x5 mm square area.
        app.run_command(Command::ShapeAddRect {
            x: inset + 3.0,
            y: inset + 3.0,
            width: 4.0,
            height: 4.0,
        });
        app.send.model = "cameo-4";
        assert_eq!(app.shapes_over_marks(), 1);
        app.prefs.marks.four_marks = true;
        assert_eq!(
            app.shapes_over_marks(),
            1,
            "cameo-4 falls back to Type 1 with the top-left square"
        );

        app.send.model = "cameo-5-alpha";
        let first_id = app.engine.doc.shapes().next().unwrap().id;
        app.run_command(Command::ShapeRemove { id: first_id });
        app.run_command(Command::ShapeAddRect {
            x: inset + thickness + 2.5,
            y: inset + thickness + 2.5,
            width: 4.0,
            height: 4.0,
        });
        assert_eq!(
            app.shapes_over_marks(),
            0,
            "Type 2 has no solid square in the top-left corner"
        );

        app.prefs.marks.bleed = false;
        let mut h = Harness::builder()
            .with_size([520.0, 900.0])
            .with_context_setup(|ctx| {
                crate::framework::install_headless(ctx).expect("install runtime");
            })
            .build_ui_state(|ui, app: &mut StencilApp| app.print_cut_panel(ui), app);
        h.run();
        let bleed_input_disabled = |h: &Harness<'_, StencilApp>| {
            h.query_all_by_label("Bleed")
                .find(|n| {
                    let role = n.accesskit_node().role();
                    role != egui::accesskit::Role::CheckBox && role != egui::accesskit::Role::Label
                })
                .expect("bleed numeric field")
                .accesskit_node()
                .is_disabled()
        };
        assert!(
            bleed_input_disabled(&h),
            "bleed field must be disabled when Bleed is unchecked"
        );
        h.state_mut().prefs.marks.bleed = true;
        h.run();
        assert!(
            !bleed_input_disabled(&h),
            "bleed field must be enabled when Bleed is checked"
        );
    }
}
