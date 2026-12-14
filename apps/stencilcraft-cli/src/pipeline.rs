//! The `run` pipeline: load → (kerf) → (tile) → export.
//!
//! Splitting the load/transform/export core from `run`'s argument handling keeps
//! the logic testable without shelling out and keeps `main.rs` thin.

use stencilcraft_doc::Document;
use stencilcraft_embroidery::EmbroiderySettings;
use stencilcraft_gcode::GcodeSettings;

pub enum ExportKind {
    Svg,
    Svgz,
    Dxf,
    Gcode,
    Pdf,
    Png,
    Jpeg,
    Pes,
}

impl ExportKind {
    /// `.svg`, `.svgz`, `.dxf`, `.gcode`, `.pes` by extension, defaulting to SVG — and honest
    /// about which one it picked, per the CLI's message contract.
    pub fn from_filename(name: &str) -> (Self, String) {
        let extension = std::path::Path::new(name)
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or_default();
        // Embroidery is not in the shared format table: this app writes it itself.
        if extension.eq_ignore_ascii_case("pes") {
            return (Self::Pes, name.to_string());
        }
        let kind = craft_file_formats::from_extension(extension);
        let output = match kind {
            Some(craft_file_formats::Format::Dxf) => Self::Dxf,
            Some(craft_file_formats::Format::Pdf) => Self::Pdf,
            Some(craft_file_formats::Format::Png) => Self::Png,
            Some(craft_file_formats::Format::Jpeg) => Self::Jpeg,
            Some(craft_file_formats::Format::Gcode) => Self::Gcode,
            Some(craft_file_formats::Format::Svg) => Self::Svg,
            Some(craft_file_formats::Format::Svgz) => Self::Svgz,
            _ => return (Self::Svg, format!("{name}.svg")),
        };
        (output, name.to_string())
    }
}

/// Tile geometry, parsed from `WxH` with an independent overlap request and an
/// optional registration-mark stamp.
pub struct Tiling {
    pub sheet_w: f64,
    pub sheet_h: f64,
    pub overlap: f64,
    pub prefix: String,
    pub marks: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum PipelineError {
    #[error("{0}")]
    User(String),
}

/// The per-format export settings; each format reads its own and ignores the rest.
pub struct ExportProfiles {
    /// Cut profile for `.gcode` exports.
    pub gcode: GcodeSettings,
    /// Pixels per inch for `.png`/`.jpg` exports.
    pub dpi: f64,
    /// Stitch settings for `.pes` exports.
    pub embroidery: EmbroiderySettings,
}

impl Default for ExportProfiles {
    fn default() -> Self {
        Self {
            gcode: GcodeSettings::default(),
            dpi: 300.0,
            embroidery: EmbroiderySettings::default(),
        }
    }
}

/// Load a document, then operate:
/// 1. if `kerf_mm` is Some, kerf-compensate into a derived document;
/// 2. if `tiling` is Some, produce per-sheet documents and export each one;
/// 3. otherwise export the single document.
///
/// Returns human-readable one-line reports, one per exported file.
pub fn run_pipeline(
    doc: &Document,
    kerf_mm: Option<f64>,
    kerf_options: &stencilcraft_kerf::OffsetOptions,
    tiling: Option<&Tiling>,
    export_base: &str,
    profiles: &ExportProfiles,
) -> Result<Vec<String>, PipelineError> {
    let compensated = match kerf_mm {
        Some(k) => {
            let mut with_setting = doc.clone();
            with_setting.kerf.width_mm = k;
            Some(
                stencilcraft_kerf::apply_with(&with_setting, kerf_options)
                    .map_err(|e| PipelineError::User(e.to_string()))?,
            )
        }
        None => None,
    };
    let working = compensated.as_ref().unwrap_or(doc);

    let Some(tiling) = tiling else {
        let mut reports = vec![format!(
            "exported: {export_base} (kerf {:.3} mm)",
            working.kerf.width_mm
        )];
        reports.extend(render(working, export_base, profiles)?);
        return Ok(reports);
    };

    let options = stencilcraft_tiling::SheetOptions {
        sheet_w: tiling.sheet_w,
        sheet_h: tiling.sheet_h,
        overlap_mm: tiling.overlap,
        marks: tiling.marks,
    };
    let pieces = stencilcraft_tiling::tile_document_with(working, &options)
        .map_err(|e| PipelineError::User(e.to_string()))?;
    let mut reports = Vec::with_capacity(pieces.len());
    for (i, piece) in pieces.iter().enumerate() {
        let tile_name = format!("{}-{i:02}.svg", tiling.prefix);
        let text = stencilcraft_import::write_document(piece, "svg", 300.0)
            .map_err(|e| PipelineError::User(e.to_string()))?;
        std::fs::write(&tile_name, text)
            .map_err(|e| PipelineError::User(format!("{tile_name}: {e}")))?;
        reports.push(format!(
            "tile {i}: {tile_name} ({} × {} mm, {} shapes)",
            piece.board.width_mm,
            piece.board.height_mm,
            piece.shape_count()
        ));
    }
    reports.push(format!(
        "exported {} tiles: base {} (kerf {:.3} mm, overlap {:.1} mm)",
        pieces.len(),
        tiling.prefix,
        working.kerf.width_mm,
        tiling.overlap
    ));
    Ok(reports)
}

/// Writes one file; returns what the user must know about it beyond its name (what an
/// embroidery file holds and leaves out).
fn render(
    doc: &Document,
    path: &str,
    profiles: &ExportProfiles,
) -> Result<Vec<String>, PipelineError> {
    let (kind, final_name) = ExportKind::from_filename(path);
    let user = |e: &dyn std::fmt::Display| PipelineError::User(e.to_string());
    let dpi = profiles.dpi;
    let mut notes = Vec::new();
    let text = match kind {
        ExportKind::Pdf => {
            stencilcraft_import::write_document(doc, "pdf", dpi).map_err(|e| user(&e))?
        }
        ExportKind::Png => {
            stencilcraft_import::write_document(doc, "png", dpi).map_err(|e| user(&e))?
        }
        ExportKind::Jpeg => {
            stencilcraft_import::write_document(doc, "jpg", dpi).map_err(|e| user(&e))?
        }
        ExportKind::Svg => {
            stencilcraft_import::write_document(doc, "svg", dpi).map_err(|e| user(&e))?
        }
        ExportKind::Svgz => {
            stencilcraft_import::write_document(doc, "svgz", dpi).map_err(|e| user(&e))?
        }
        ExportKind::Dxf => {
            stencilcraft_import::write_document(doc, "dxf", dpi).map_err(|e| user(&e))?
        }
        ExportKind::Gcode => stencilcraft_gcode::export(doc, &profiles.gcode)
            .map_err(|e| user(&e))?
            .into_bytes(),
        ExportKind::Pes => {
            let exported =
                stencilcraft_embroidery::export(doc, &profiles.embroidery).map_err(|e| user(&e))?;
            notes.push(format!("embroidery: {}", exported.report.summary()));
            for block in &exported.report.blocks {
                let fill = match (block.fill, block.filled_shapes) {
                    (Some(stitch), 1) => format!(", 1 {} fill", stitch.name()),
                    (Some(stitch), shapes) => format!(", {shapes} {} fills", stitch.name()),
                    (None, _) => String::new(),
                };
                notes.push(format!(
                    "  colour block {}: {} ({} stitches{fill})",
                    block.palette_index, block.operation, block.stitches
                ));
            }
            notes.extend(
                exported
                    .report
                    .warnings
                    .iter()
                    .map(|warning| format!("note: {warning}")),
            );
            exported.bytes
        }
    };
    std::fs::write(&final_name, text)
        .map_err(|e| PipelineError::User(format!("{final_name}: {e}")))?;
    Ok(notes)
}

/// Parse `400x600` (mm, case-insensitive x).
pub fn parse_sheet_size(s: &str) -> Result<(f64, f64), PipelineError> {
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(|| {
        PipelineError::User(format!("--tile-sheet {s}: expected WxH (e.g. 400x600)"))
    })?;
    let w: f64 = w
        .trim()
        .parse()
        .map_err(|_| PipelineError::User(format!("--tile-sheet {s}: bad width")))?;
    let h: f64 = h
        .trim()
        .parse()
        .map_err(|_| PipelineError::User(format!("--tile-sheet {s}: bad height")))?;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return Err(PipelineError::User(format!(
            "--tile-sheet {s}: must be positive"
        )));
    }
    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profiles() -> ExportProfiles {
        ExportProfiles {
            dpi: 96.0,
            ..ExportProfiles::default()
        }
    }

    #[test]
    fn sheet_sizes_parse() {
        assert_eq!(parse_sheet_size("400x600").unwrap(), (400.0, 600.0));
        assert_eq!(parse_sheet_size("300 X 200").unwrap(), (300.0, 200.0));
        assert!(parse_sheet_size("400").is_err());
        assert!(parse_sheet_size("-5x600").is_err());
    }

    #[test]
    fn export_kind_by_suffix() {
        let (kind, name) = ExportKind::from_filename("out.dxf");
        assert!(matches!(kind, ExportKind::Dxf));
        assert_eq!(name, "out.dxf");
        let (kind, name) = ExportKind::from_filename("out");
        assert!(matches!(kind, ExportKind::Svg));
        assert_eq!(name, "out.svg");
        let (kind, name) = ExportKind::from_filename("out.PES");
        assert!(matches!(kind, ExportKind::Pes));
        assert_eq!(name, "out.PES");
    }

    #[test]
    fn pipeline_exports_stitches_and_says_what_the_file_lacks() {
        use stencilcraft_testkit as tk;
        let dir = std::env::temp_dir().join("sc-pipeline-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("pipe.pes").to_string_lossy().into_owned();
        let reports = run_pipeline(
            &tk::simple_square(),
            None,
            &Default::default(),
            None,
            &out,
            &profiles(),
        )
        .unwrap();
        assert!(std::fs::read(&out).unwrap().starts_with(b"#PES"));
        assert!(reports.iter().any(|line| line.contains("stitches")));
        assert!(reports.iter().any(|line| line.contains("thread colours")));

        // A design larger than the hoop is refused, and no file is left behind.
        let small = dir.join("small.pes").to_string_lossy().into_owned();
        let mut tight = profiles();
        tight.embroidery.hoop = stencilcraft_embroidery::Hoop {
            width_mm: 5.0,
            height_mm: 5.0,
        };
        let refused = run_pipeline(
            &tk::simple_square(),
            None,
            &Default::default(),
            None,
            &small,
            &tight,
        );
        assert!(matches!(refused, Err(PipelineError::User(ref m)) if m.contains("hoop")));
        assert!(!std::path::Path::new(&small).exists());
    }

    #[test]
    fn pipeline_exports_svg_to_tmp() {
        use stencilcraft_testkit as tk;
        let dir = std::env::temp_dir().join("sc-pipeline-tests");
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let out = dir.join("pipe").to_string_lossy().into_owned();
        let report = run_pipeline(
            &tk::simple_square(),
            None,
            &Default::default(),
            None,
            &out,
            &profiles(),
        )
        .unwrap();
        assert_eq!(report.len(), 1);
        let svg_name = ExportKind::from_filename(&out).1;
        let text = std::fs::read_to_string(&svg_name).unwrap();
        assert!(text.contains("stencilcraft-cut"));
    }

    #[test]
    fn pipeline_tiles_into_files() {
        use stencilcraft_testkit as tk;
        let dir = std::env::temp_dir().join("sc-pipeline-tests");
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let tiling = Tiling {
            sheet_w: 300.0,
            sheet_h: 300.0,
            overlap: 10.0,
            prefix: dir.join("t").to_string_lossy().into_owned(),
            marks: false,
        };
        let reports = run_pipeline(
            &tk::big_diagonal(),
            Some(0.2),
            &Default::default(),
            Some(&tiling),
            "ignored",
            &profiles(),
        )
        .unwrap();
        // The diagonal misses the top-left sheet, which is not exported: 3 tiles
        // plus the summary line.
        assert_eq!(reports.len(), 4);
        assert!(
            std::fs::read_to_string(format!("{}-00.svg", tiling.prefix))
                .unwrap()
                .contains("stencilcraft-cut")
        );
    }

    #[test]
    fn pipeline_rejects_bad_kerf() {
        use stencilcraft_testkit as tk;
        let r = run_pipeline(
            &tk::simple_square(),
            Some(-1.0),
            &Default::default(),
            None,
            "/tmp/never",
            &profiles(),
        );
        assert!(r.is_err());
    }
}
