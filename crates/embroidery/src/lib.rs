//! StencilCraft embroidery export: the document's shapes as stitches in a Brother PES file.
//!
//! What is sewn is StencilCraft policy and lives here: every visible operation except guides,
//! in document order, becomes one colour block, so the machine stops between operations. A
//! member shape that has a fill is filled first, with the fill stitch the export is given
//! ([`fill`]); then each of its contours is sewn along its outline. A shape drawn with a line
//! at least [`MIN_SATIN_WIDTH_MM`] wide gets a satin band of that width ([`satin`]); any
//! other a single line of stitches ([`plan`]). The file layout belongs to [`codec`].
//!
//! Not written: underlay, and thread colours (the file names machine palette entries, and no
//! thread table is included; see [`codec`]). Every export says so in its [`Report`].

pub mod codec;
pub mod fill;
pub mod plan;
mod preview;
pub mod satin;

use stencilcraft_doc::Document;
use stencilcraft_geom::path_to_polylines;

pub use codec::Travel;
pub use fill::{FillStitch, MAX_FILL_ANGLE_DEG};
pub use plan::{DEFAULT_STITCH_LENGTH_MM, MAX_STITCH_LENGTH_MM, MIN_STITCH_LENGTH_MM};
pub use satin::{
    DEFAULT_SATIN_SPACING_MM, MAX_SATIN_SPACING_MM, MAX_SATIN_WIDTH_MM, MIN_SATIN_SPACING_MM,
    MIN_SATIN_WIDTH_MM,
};

/// The widest line width that can be given for shapes that carry none, in millimetres: the
/// document's own limit for a line width.
pub const MAX_LINE_WIDTH_MM: f64 = 100.0;

/// The largest hoop side that can be asked for, in millimetres.
pub const MAX_HOOP_MM: f64 = 1_000.0;

/// How far a design may exceed the hoop before it counts as too large, in millimetres: the
/// file's own resolution.
const FIT_SLACK_MM: f64 = 0.05;

/// The sewing field the design must fit in. The machine centres the design in it; the size is
/// used only to refuse a design that cannot fit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hoop {
    pub width_mm: f64,
    pub height_mm: f64,
}

impl Hoop {
    /// The 100 × 100 mm field.
    pub const SMALL: Hoop = Hoop {
        width_mm: 100.0,
        height_mm: 100.0,
    };
    /// The 130 × 180 mm field.
    pub const LARGE: Hoop = Hoop {
        width_mm: 130.0,
        height_mm: 180.0,
    };
    /// The two fields a version 1 file names, smallest first.
    pub const STANDARD: [Hoop; 2] = [Hoop::SMALL, Hoop::LARGE];

    /// A hoop from `WxH` in millimetres, such as `130x180`.
    pub fn parse(text: &str) -> Option<Hoop> {
        let (width, height) = text.trim().split_once(['x', 'X', '×'])?;
        let hoop = Hoop {
            width_mm: width.trim().parse().ok()?,
            height_mm: height.trim().parse().ok()?,
        };
        hoop.validate().ok()?;
        Some(hoop)
    }

    fn validate(&self) -> Result<(), EmbroideryError> {
        for side in [self.width_mm, self.height_mm] {
            if !side.is_finite() || side <= 0.0 || side > MAX_HOOP_MM {
                return Err(EmbroideryError::Invalid(format!(
                    "hoop sides must be above 0 and at most {MAX_HOOP_MM} mm (got {} × {})",
                    self.width_mm, self.height_mm
                )));
            }
        }
        Ok(())
    }

    fn holds(&self, width_mm: f64, height_mm: f64) -> bool {
        width_mm <= self.width_mm + FIT_SLACK_MM && height_mm <= self.height_mm + FIT_SLACK_MM
    }
}

impl std::fmt::Display for Hoop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} × {} mm", self.width_mm, self.height_mm)
    }
}

/// How the shapes of every operation of one colour are filled, in place of the export's own
/// fill stitch. An operation's colour is kept in the document, so this is how a fill stitch is
/// given to one operation and not to another.
#[derive(Debug, Clone, PartialEq)]
pub struct ColourFill {
    /// The operation colour, `#rrggbb` or `#rgb`; letter case does not matter.
    pub colour: String,
    /// The fill stitch. `None` leaves the fills of these operations out.
    pub fill: Option<FillStitch>,
    /// The distance between rows or the size of one cross, in millimetres. `None` is the fill
    /// stitch's own ([`FillStitch::default_spacing_mm`]).
    pub spacing_mm: Option<f64>,
    /// The angle of the rows, in degrees. `None` is the export's fill angle.
    pub angle_deg: Option<f64>,
}

/// Export settings shared by the CLI, MCP and the desktop app.
#[derive(Debug, Clone, PartialEq)]
pub struct EmbroiderySettings {
    /// The longest stitch, in millimetres.
    pub stitch_length_mm: f64,
    /// Start and end every contour with lock stitches.
    pub lock_stitches: bool,
    /// The sewing field the design must fit in.
    pub hoop: Hoop,
    /// How the needle gets from one contour to the next within an operation.
    pub travel: Travel,
    /// The design name stored in the file (the machine shows up to eight characters).
    pub label: String,
    /// How far a satin band advances along its line with each stitch, in millimetres.
    pub satin_spacing_mm: f64,
    /// The line width of shapes that carry none, in millimetres. `None` leaves them a single
    /// line of stitches.
    pub line_width_mm: Option<f64>,
    /// How shapes that have a fill are filled. `None` leaves fills out.
    pub fill: Option<FillStitch>,
    /// The distance between the rows of a fill, in millimetres; for a cross stitch fill the
    /// size of one cross. `None` is the fill stitch's own ([`FillStitch::default_spacing_mm`]).
    pub fill_spacing_mm: Option<f64>,
    /// The angle of a fill's rows to the horizontal, in degrees.
    pub fill_angle_deg: f64,
    /// Fill stitches for operations of given colours; the first entry for a colour counts.
    /// Operations of any other colour, or of none, are filled as `fill` says.
    pub colour_fills: Vec<ColourFill>,
}

impl Default for EmbroiderySettings {
    fn default() -> Self {
        Self {
            stitch_length_mm: DEFAULT_STITCH_LENGTH_MM,
            lock_stitches: true,
            hoop: Hoop::SMALL,
            travel: Travel::Trim,
            label: String::new(),
            satin_spacing_mm: DEFAULT_SATIN_SPACING_MM,
            line_width_mm: None,
            fill: Some(FillStitch::Tatami),
            fill_spacing_mm: None,
            fill_angle_deg: 0.0,
            colour_fills: Vec::new(),
        }
    }
}

impl EmbroiderySettings {
    fn run_settings(&self) -> plan::RunSettings {
        plan::RunSettings {
            stitch_length_mm: self.stitch_length_mm,
            lock_stitches: self.lock_stitches,
        }
    }

    fn default_fill(&self) -> Option<fill::FillSettings> {
        self.fill_with(self.fill?, self.fill_spacing_mm, None)
    }

    /// The fill `entry` asks for; `None` when it leaves fills out.
    fn entry_fill(&self, entry: &ColourFill) -> Option<fill::FillSettings> {
        self.fill_with(entry.fill?, entry.spacing_mm, entry.angle_deg)
    }

    fn fill_with(
        &self,
        stitch: FillStitch,
        spacing_mm: Option<f64>,
        angle_deg: Option<f64>,
    ) -> Option<fill::FillSettings> {
        Some(fill::FillSettings {
            stitch,
            spacing_mm: spacing_mm.unwrap_or_else(|| stitch.default_spacing_mm()),
            angle_deg: angle_deg.unwrap_or(self.fill_angle_deg),
            stitch_length_mm: self.stitch_length_mm,
            lock_stitches: self.lock_stitches,
        })
    }

    pub fn validate(&self) -> Result<(), EmbroideryError> {
        self.run_settings().validate()?;
        satin::validate_spacing(self.satin_spacing_mm)?;
        if let Some(fill) = self.default_fill() {
            fill.validate()?;
        }
        for entry in &self.colour_fills {
            if stencilcraft_doc::canvas::parse_hex_color(&entry.colour).is_none() {
                return Err(EmbroideryError::Invalid(format!(
                    "a fill is given for the colour `{}`, which is not #rrggbb",
                    entry.colour
                )));
            }
            // Each entry by itself: looking every colour up in the list would take a long
            // list a long time.
            if let Some(fill) = self.entry_fill(entry) {
                fill.validate().map_err(|error| {
                    EmbroideryError::Invalid(format!("fill for {}: {error}", entry.colour))
                })?;
            }
        }
        if let Some(width) = self.line_width_mm
            && !(width.is_finite() && (0.0..=MAX_LINE_WIDTH_MM).contains(&width))
        {
            return Err(EmbroideryError::Invalid(format!(
                "line width must be between 0 and {MAX_LINE_WIDTH_MM} mm (got {width})"
            )));
        }
        self.hoop.validate()
    }

    /// How a shape with this line width is sewn: as a satin band of the returned width, or
    /// (`None`) as a single line of stitches. The flag says the line is wider than a band can
    /// be and is sewn narrower.
    fn satin_width(&self, line_width_mm: Option<f64>) -> (Option<f64>, bool) {
        match line_width_mm.or(self.line_width_mm) {
            Some(width) if width >= MIN_SATIN_WIDTH_MM => (
                Some(width.min(MAX_SATIN_WIDTH_MM)),
                width > MAX_SATIN_WIDTH_MM,
            ),
            _ => (None, false),
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EmbroideryError {
    #[error("embroidery: {0}")]
    Invalid(String),
    #[error(
        "embroidery: nothing to sew: no visible operation has a shape (shapes outside every operation are not exported)"
    )]
    NothingToSew,
    #[error(
        "embroidery: the design is {width_mm:.1} × {height_mm:.1} mm and does not fit the {hoop} hoop"
    )]
    DoesNotFit {
        width_mm: f64,
        height_mm: f64,
        hoop: Hoop,
    },
    #[error("embroidery: {0}")]
    Plan(#[from] plan::PlanError),
    #[error("embroidery: {0}")]
    Codec(#[from] codec::CodecError),
}

/// One colour block of an exported file: one operation.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockReport {
    /// The operation's name.
    pub operation: String,
    /// The operation's colour label (`#rrggbb`), when it has one. It is not written to the file.
    pub colour: Option<String>,
    /// The machine palette entry the file names for this block.
    pub palette_index: u8,
    /// Needle penetrations in this block.
    pub stitches: usize,
    /// Shapes of this operation whose inside was filled.
    pub filled_shapes: usize,
    /// The stitch they were filled with.
    pub fill: Option<FillStitch>,
}

/// What an export wrote and what it left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Needle penetrations in the whole file.
    pub stitches: usize,
    pub width_mm: f64,
    pub height_mm: f64,
    /// The hoop the design was checked against.
    pub hoop: Hoop,
    /// Contours sewn as satin bands.
    pub satin_contours: usize,
    /// Contours sewn as single lines of stitches.
    pub running_contours: usize,
    /// Shapes whose inside was filled, in all blocks.
    pub filled_shapes: usize,
    /// The colour blocks in sewing order.
    pub blocks: Vec<BlockReport>,
    /// What the file does not carry or the export left out, in plain sentences.
    pub warnings: Vec<String>,
}

impl Report {
    /// One line for a status bar or a terminal.
    pub fn summary(&self) -> String {
        let satin = match self.satin_contours {
            0 => String::new(),
            1 => ", 1 satin band".to_string(),
            bands => format!(", {bands} satin bands"),
        };
        let fills: String = FillStitch::ALL
            .into_iter()
            .filter_map(|stitch| {
                let shapes: usize = self
                    .blocks
                    .iter()
                    .filter(|block| block.fill == Some(stitch))
                    .map(|block| block.filled_shapes)
                    .sum();
                match shapes {
                    0 => None,
                    1 => Some(format!(", 1 {} fill", stitch.name())),
                    shapes => Some(format!(", {shapes} {} fills", stitch.name())),
                }
            })
            .collect();
        format!(
            "{} stitches{fills}{satin}, {} colour {}, {:.1} × {:.1} mm, {} hoop",
            self.stitches,
            self.blocks.len(),
            if self.blocks.len() == 1 {
                "block"
            } else {
                "blocks"
            },
            self.width_mm,
            self.height_mm,
            self.hoop
        )
    }
}

impl Report {
    /// The most operations [`Report::sewing_order`] names.
    const ORDER_NAMES: usize = 8;

    /// The operations in the order their colour blocks are sewn, numbered, for a place that
    /// has no room to list the blocks. `None` when there is one block and no order to keep.
    pub fn sewing_order(&self) -> Option<String> {
        if self.blocks.len() < 2 {
            return None;
        }
        let mut order = self
            .blocks
            .iter()
            .take(Self::ORDER_NAMES)
            .enumerate()
            .map(|(index, block)| format!("{} {}", index + 1, block.operation))
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(more) = self.blocks.len().checked_sub(Self::ORDER_NAMES)
            && more > 0
        {
            order.push_str(&format!(", and {more} more"));
        }
        Some(order)
    }
}

/// An exported file.
#[derive(Debug, Clone, PartialEq)]
pub struct Exported {
    pub bytes: Vec<u8>,
    pub report: Report,
}

/// Whether a shape is drawn with a fill: a colour, a gradient or a pattern.
fn has_fill(shape: &stencilcraft_doc::Shape) -> bool {
    let production = &shape.production;
    production.fill_color.is_some()
        || production.fill_gradient.is_some()
        || production.fill_pattern.is_some()
}

/// Writes `doc` as a PES file: every shape of every visible operation, its fill first when it
/// has one, then every contour as a satin band where the shape's line is wide enough and as
/// running stitch otherwise.
pub fn export(doc: &Document, settings: &EmbroiderySettings) -> Result<Exported, EmbroideryError> {
    settings.validate()?;
    doc.validate()
        .map_err(|e| EmbroideryError::Invalid(e.to_string()))?;
    let run_settings = settings.run_settings();
    let (mut fills_left_out, mut fills_too_small) = (0usize, 0usize);
    let mut design = codec::Design::default();
    // The operation behind each colour block: its name, its colour label, how many of its
    // shapes were filled and with which stitch.
    let mut blocks: Vec<(String, Option<String>, usize, Option<FillStitch>)> = Vec::new();
    let mut too_small = 0usize;
    let mut too_wide = 0usize;
    let (mut satin_contours, mut running_contours) = (0usize, 0usize);
    // Needle positions planned so far: a design too large for a file is refused as soon as
    // it is, not after all of it has been laid out.
    let mut planned = 0usize;
    let mut within_file = |points: usize| {
        planned = planned.saturating_add(points);
        if planned > codec::MAX_STITCHES {
            Err(codec::CodecError::TooManyStitches)
        } else {
            Ok(())
        }
    };
    // Index once, keeping the first override even when it explicitly disables filling.
    let mut overrides = std::collections::BTreeMap::new();
    for entry in &settings.colour_fills {
        if let Some(rgb) = stencilcraft_doc::canvas::parse_hex_color(&entry.colour) {
            overrides
                .entry(rgb)
                .or_insert_with(|| settings.entry_fill(entry));
        }
    }
    for operation in doc.operations.iter().filter(|op| op.is_output()) {
        let colour = blocks.len();
        let mut sewn = false;
        let fill_settings = operation
            .color
            .as_deref()
            .and_then(stencilcraft_doc::canvas::parse_hex_color)
            .and_then(|rgb| overrides.get(&rgb))
            .cloned()
            .unwrap_or_else(|| settings.default_fill());
        let mut filled_shapes = 0usize;
        for id in &operation.members {
            let Some(shape) = doc.get_shape(*id).filter(|shape| !shape.hidden) else {
                continue;
            };
            let (satin_width, narrowed) = settings.satin_width(shape.production.stroke_width_mm);
            too_wide += usize::from(narrowed);
            let polylines =
                path_to_polylines(&shape.cut_path(), stencilcraft_geom::DEFAULT_FLATTEN_STEPS);
            // The fill goes under the outline, so the outline covers the ends of its rows.
            let closed: Vec<Vec<kurbo::Point>> = polylines
                .iter()
                .filter(|polyline| polyline.closed)
                .map(|polyline| polyline.points.clone())
                .collect();
            if has_fill(shape) && !closed.is_empty() {
                match &fill_settings {
                    Some(fill_settings) => {
                        let runs = fill::fill(&closed, fill_settings)?;
                        within_file(runs.iter().map(Vec::len).sum())?;
                        if runs.is_empty() {
                            fills_too_small += 1;
                        } else {
                            filled_shapes += 1;
                            sewn = true;
                        }
                        design
                            .runs
                            .extend(runs.into_iter().map(|points| codec::Run { colour, points }));
                    }
                    None => fills_left_out += 1,
                }
            }
            for polyline in polylines {
                let points = match satin_width {
                    Some(width_mm) => satin::satin_column(
                        &polyline.points,
                        polyline.closed,
                        &satin::SatinSettings {
                            width_mm,
                            spacing_mm: settings.satin_spacing_mm,
                            lock_stitches: settings.lock_stitches,
                        },
                    )?,
                    None => plan::running_stitch(&polyline.points, polyline.closed, &run_settings)?,
                };
                match (points, satin_width) {
                    (Some(points), width) => {
                        within_file(points.len())?;
                        design.runs.push(codec::Run { colour, points });
                        sewn = true;
                        if width.is_some() {
                            satin_contours += 1;
                        } else {
                            running_contours += 1;
                        }
                    }
                    (None, _) => too_small += 1,
                }
            }
        }
        // An operation with nothing to sew makes no colour block: the machine would stop for
        // a thread it never uses.
        if sewn {
            blocks.push((
                operation.name.clone(),
                operation.color.clone(),
                filled_shapes,
                fill_settings
                    .as_ref()
                    .map(|fill| fill.stitch)
                    .filter(|_| filled_shapes > 0),
            ));
        }
    }
    if design.runs.is_empty() {
        return Err(EmbroideryError::NothingToSew);
    }
    design.colours = blocks.len();
    let written = codec::write_pes(
        &design,
        &codec::WriteOptions {
            label: settings.label.clone(),
            palette: Vec::new(),
            travel: settings.travel,
        },
    )?;
    if !settings.hoop.holds(written.width_mm, written.height_mm) {
        return Err(EmbroideryError::DoesNotFit {
            width_mm: written.width_mm,
            height_mm: written.height_mm,
            hoop: settings.hoop,
        });
    }

    // The file names machine palette entries by number; which colours those are is the
    // machine's business, so the user is told to go by the block order.
    let mut warnings = vec![if blocks.len() == 1 {
        "thread colours are not written: the machine shows a colour of its own palette".to_string()
    } else {
        "thread colours are not written: the machine shows colours of its own palette; sew the blocks in the order listed".to_string()
    }];
    if too_small > 0 {
        warnings.push(format!(
            "{too_small} {} too small to sew and left out",
            if too_small == 1 {
                "contour was"
            } else {
                "contours were"
            }
        ));
    }
    if fills_too_small > 0 {
        warnings.push(format!(
            "{fills_too_small} {} too small to hold a row of stitches and left out",
            if fills_too_small == 1 {
                "fill was"
            } else {
                "fills were"
            }
        ));
    }
    if fills_left_out > 0 {
        warnings.push(format!(
            "{fills_left_out} {} not sewn: the export was asked to leave fills out",
            if fills_left_out == 1 {
                "shape has a fill that was"
            } else {
                "shapes have fills that were"
            }
        ));
    }
    let filled_shapes: usize = blocks.iter().map(|block| block.2).sum();
    if filled_shapes > 0 {
        warnings.push(
            "fills are sewn without underlay or pull compensation, and in the thread of their operation, whatever their fill colour"
                .to_string(),
        );
    }
    if too_wide > 0 {
        warnings.push(format!(
            "{too_wide} {} wider than {MAX_SATIN_WIDTH_MM} mm and sewn {MAX_SATIN_WIDTH_MM} mm wide",
            if too_wide == 1 {
                "shape has a line"
            } else {
                "shapes have lines"
            }
        ));
    }
    let blocks = blocks
        .into_iter()
        .enumerate()
        .map(
            |(index, (operation, colour, filled_shapes, fill))| BlockReport {
                operation,
                colour,
                filled_shapes,
                fill,
                palette_index: written.palette.get(index).copied().unwrap_or(0),
                stitches: written.stitches_per_colour.get(index).copied().unwrap_or(0),
            },
        )
        .collect();
    Ok(Exported {
        bytes: written.bytes,
        report: Report {
            stitches: written.stitches,
            width_mm: written.width_mm,
            height_mm: written.height_mm,
            hoop: settings.hoop,
            satin_contours,
            running_contours,
            filled_shapes,
            blocks,
            warnings,
        },
    })
}

/// Like [`export`], with the smallest of the [`Hoop::STANDARD`] fields the design fits in
/// instead of `settings.hoop`. A design too large for both is refused with the largest named.
pub fn export_in_standard_hoop(
    doc: &Document,
    settings: &EmbroiderySettings,
) -> Result<Exported, EmbroideryError> {
    let mut refusal = EmbroideryError::NothingToSew;
    for hoop in Hoop::STANDARD {
        match export(
            doc,
            &EmbroiderySettings {
                hoop,
                ..settings.clone()
            },
        ) {
            Err(error @ EmbroideryError::DoesNotFit { .. }) => refusal = error,
            other => return other,
        }
    }
    Err(refusal)
}

#[cfg(test)]
mod tests {
    use kurbo::{BezPath, Circle, Point, Shape as _};
    use stencilcraft_doc::{Operation, OperationKind};

    use super::codec::testing::{Event, decode};
    use super::*;

    fn square(x: f64, y: f64, side: f64) -> BezPath {
        let mut path = BezPath::new();
        path.move_to(Point::new(x, y));
        path.line_to(Point::new(x + side, y));
        path.line_to(Point::new(x + side, y + side));
        path.line_to(Point::new(x, y + side));
        path.close_path();
        path
    }

    fn operation(id: u64, name: &str, kind: OperationKind, members: Vec<u64>) -> Operation {
        Operation {
            id,
            name: name.to_string(),
            kind,
            settings: Default::default(),
            color: None,
            visible: true,
            locked: false,
            members,
            icon: None,
        }
    }

    /// A document with one operation per path, in order.
    fn doc_with(paths: &[BezPath]) -> Document {
        let mut doc = Document::default();
        for (index, path) in paths.iter().enumerate() {
            let id = doc.push_shape(0, path.clone()).unwrap().id;
            doc.operations.push(operation(
                index as u64 + 1,
                &format!("pass {}", index + 1),
                OperationKind::Cut,
                vec![id],
            ));
        }
        doc
    }

    fn colour_changes(bytes: &[u8]) -> usize {
        decode(bytes)
            .events
            .iter()
            .filter(|e| matches!(e, Event::ColourChange(_)))
            .count()
    }

    #[test]
    fn open_beziers_sew_the_last_point() {
        let mut quad = BezPath::new();
        quad.move_to((0., 0.));
        quad.quad_to((10., 20.), (80., 0.));
        let mut cubic = BezPath::new();
        cubic.move_to((0., 0.));
        cubic.curve_to((10., 15.), (20., 15.), (80., 0.));
        for path in [quad, cubic] {
            let exported = export(
                &doc_with(&[path]),
                &EmbroiderySettings {
                    lock_stitches: false,
                    ..Default::default()
                },
            )
            .unwrap();
            let runs = decode(&exported.bytes).sewn_runs();
            assert_eq!(runs.len(), 1);
            let first = runs[0].first().unwrap();
            let last = runs[0].last().unwrap();
            assert_eq!(
                (first.0.abs_diff(last.0), first.1.abs_diff(last.1)),
                (800, 0)
            );
        }
    }

    #[test]
    fn a_square_is_sewn_along_its_outline() {
        let doc = doc_with(&[square(20.0, 30.0, 40.0)]);
        let exported = export(&doc, &EmbroiderySettings::default()).unwrap();
        let decoded = decode(&exported.bytes);
        let runs = decoded.sewn_runs();
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        assert_eq!(run.first(), run.last(), "the outline closes");
        // Every stitch lies on the square's outline (0.1 mm steps from its corner), and all
        // four corners are sewn.
        for &(x, y) in run {
            assert!(
                (x == 0 || x == 400 || y == 0 || y == 400)
                    && (0..=400).contains(&x)
                    && (0..=400).contains(&y),
                "({x}, {y}) is off the outline"
            );
        }
        for corner in [(0, 0), (400, 0), (400, 400), (0, 400)] {
            assert!(run.contains(&corner), "{corner:?}");
        }
        // No stitch is longer than the default length.
        for pair in run.windows(2) {
            let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            assert!(dx.abs().max(dy.abs()) <= 25, "{pair:?}");
        }
        assert_eq!(exported.report.stitches, run.len());
        assert!((exported.report.width_mm - 40.0).abs() < 1e-9);
        assert!((exported.report.height_mm - 40.0).abs() < 1e-9);
        assert_eq!(exported.report.blocks.len(), 1);
        assert_eq!(exported.report.blocks[0].stitches, run.len());
    }

    #[test]
    fn a_shorter_stitch_length_sews_more_stitches() {
        let doc = doc_with(&[Circle::new((50.0, 50.0), 20.0).to_path(0.01)]);
        let coarse = export(&doc, &EmbroiderySettings::default()).unwrap();
        let fine = export(
            &doc,
            &EmbroiderySettings {
                stitch_length_mm: 1.0,
                ..EmbroiderySettings::default()
            },
        )
        .unwrap();
        assert!(fine.report.stitches > coarse.report.stitches);
        // The circle keeps its size whatever the stitch length.
        assert!((coarse.report.width_mm - 40.0).abs() < 0.2);
        assert!((fine.report.width_mm - 40.0).abs() < 0.2);
    }

    #[test]
    fn each_operation_is_a_colour_block_in_document_order() {
        let doc = doc_with(&[
            square(0.0, 0.0, 10.0),
            square(30.0, 0.0, 10.0),
            square(60.0, 0.0, 10.0),
        ]);
        let exported = export(&doc, &EmbroiderySettings::default()).unwrap();
        assert_eq!(colour_changes(&exported.bytes), 2);
        let names: Vec<&str> = exported
            .report
            .blocks
            .iter()
            .map(|b| b.operation.as_str())
            .collect();
        assert_eq!(names, ["pass 1", "pass 2", "pass 3"]);
        // The same order in words, for a status line.
        let order = exported.report.sewing_order().unwrap();
        let place = |name: &str| order.find(name).unwrap();
        assert!(place("pass 1") < place("pass 2") && place("pass 2") < place("pass 3"));
        // The blocks are sewn left to right, as the operations are ordered.
        let runs = decode(&exported.bytes).sewn_runs();
        assert_eq!(runs.len(), 3);
        assert!(runs[0][0].0 < runs[1][0].0 && runs[1][0].0 < runs[2][0].0);
        // Each block names a different palette entry.
        let mut entries: Vec<u8> = exported
            .report
            .blocks
            .iter()
            .map(|b| b.palette_index)
            .collect();
        entries.dedup();
        assert_eq!(entries.len(), 3);
    }

    #[test]
    fn shapes_of_one_operation_share_a_block() {
        let mut doc = Document::default();
        let a = doc.push_shape(0, square(0.0, 0.0, 10.0)).unwrap().id;
        let b = doc.push_shape(0, square(30.0, 0.0, 10.0)).unwrap().id;
        doc.operations
            .push(operation(1, "outline", OperationKind::Draw, vec![a, b]));
        let exported = export(&doc, &EmbroiderySettings::default()).unwrap();
        assert_eq!(colour_changes(&exported.bytes), 0);
        assert_eq!(decode(&exported.bytes).sewn_runs().len(), 2);
        assert_eq!(exported.report.blocks.len(), 1);
        // One block has no order to keep.
        assert_eq!(exported.report.sewing_order(), None);
    }

    #[test]
    fn hidden_operations_guides_and_hidden_shapes_are_left_out() {
        let mut doc = doc_with(&[
            square(0.0, 0.0, 10.0),
            square(30.0, 0.0, 10.0),
            square(60.0, 0.0, 10.0),
            square(0.0, 30.0, 10.0),
        ]);
        doc.operations[1].visible = false;
        doc.operations[2].kind = OperationKind::Guide;
        let hidden = doc.operations[3].members[0];
        doc.get_shape_mut(hidden).unwrap().hidden = true;
        let exported = export(&doc, &EmbroiderySettings::default()).unwrap();
        assert_eq!(decode(&exported.bytes).sewn_runs().len(), 1);
        // The operations left out make no colour block either.
        assert_eq!(colour_changes(&exported.bytes), 0);
        assert_eq!(exported.report.blocks.len(), 1);
        assert_eq!(exported.report.blocks[0].operation, "pass 1");
    }

    #[test]
    fn a_document_with_nothing_to_sew_is_an_error() {
        let settings = EmbroiderySettings::default();
        assert_eq!(
            export(&Document::default(), &settings),
            Err(EmbroideryError::NothingToSew)
        );
        // A shape that belongs to no operation is not exported.
        let mut loose = Document::default();
        loose.push_shape(0, square(0.0, 0.0, 10.0)).unwrap();
        assert_eq!(
            export(&loose, &settings),
            Err(EmbroideryError::NothingToSew)
        );
        let mut hidden = doc_with(&[square(0.0, 0.0, 10.0)]);
        hidden.operations[0].visible = false;
        assert_eq!(
            export(&hidden, &settings),
            Err(EmbroideryError::NothingToSew)
        );
    }

    #[test]
    fn a_design_larger_than_the_hoop_is_refused() {
        let doc = doc_with(&[square(0.0, 0.0, 120.0)]);
        let small = export(&doc, &EmbroiderySettings::default());
        assert!(
            matches!(small, Err(EmbroideryError::DoesNotFit { hoop, .. }) if hoop == Hoop::SMALL),
            "{small:?}"
        );
        let large = export(
            &doc,
            &EmbroiderySettings {
                hoop: Hoop::LARGE,
                ..EmbroiderySettings::default()
            },
        )
        .unwrap();
        assert_eq!(large.report.hoop, Hoop::LARGE);
        // A design exactly the size of the hoop fits.
        let exact = doc_with(&[square(5.0, 5.0, 100.0)]);
        assert!(export(&exact, &EmbroiderySettings::default()).is_ok());
    }

    #[test]
    fn the_standard_hoop_export_takes_the_smallest_that_fits() {
        let settings = EmbroiderySettings::default();
        let small = export_in_standard_hoop(&doc_with(&[square(0.0, 0.0, 40.0)]), &settings);
        assert_eq!(small.unwrap().report.hoop, Hoop::SMALL);
        let large = export_in_standard_hoop(&doc_with(&[square(0.0, 0.0, 120.0)]), &settings);
        assert_eq!(large.unwrap().report.hoop, Hoop::LARGE);
        let neither = export_in_standard_hoop(&doc_with(&[square(0.0, 0.0, 190.0)]), &settings);
        assert!(
            matches!(neither, Err(EmbroideryError::DoesNotFit { hoop, .. }) if hoop == Hoop::LARGE),
            "{neither:?}"
        );
        // Other errors are not mistaken for a hoop that is too small.
        assert_eq!(
            export_in_standard_hoop(&Document::default(), &settings),
            Err(EmbroideryError::NothingToSew)
        );
    }

    #[test]
    fn settings_out_of_range_are_refused() {
        let doc = doc_with(&[square(0.0, 0.0, 10.0)]);
        for stitch_length_mm in [0.0, 0.2, 20.0, f64::NAN] {
            let result = export(
                &doc,
                &EmbroiderySettings {
                    stitch_length_mm,
                    ..EmbroiderySettings::default()
                },
            );
            assert!(
                matches!(result, Err(EmbroideryError::Plan(_))),
                "{result:?}"
            );
        }
        for hoop in [
            Hoop {
                width_mm: 0.0,
                height_mm: 100.0,
            },
            Hoop {
                width_mm: 100.0,
                height_mm: f64::NAN,
            },
            Hoop {
                width_mm: 100.0,
                height_mm: 5000.0,
            },
        ] {
            let result = export(
                &doc,
                &EmbroiderySettings {
                    hoop,
                    ..EmbroiderySettings::default()
                },
            );
            assert!(
                matches!(result, Err(EmbroideryError::Invalid(_))),
                "{result:?}"
            );
        }
    }

    #[test]
    fn the_report_says_what_the_file_leaves_out() {
        let mut doc = doc_with(&[square(0.0, 0.0, 10.0)]);
        // A second contour too small to sew, in the same operation.
        let speck = doc.push_shape(0, square(50.0, 50.0, 0.01)).unwrap().id;
        doc.operations[0].members.push(speck);
        let exported = export(&doc, &EmbroiderySettings::default()).unwrap();
        let warnings = exported.report.warnings.join("\n");
        assert!(
            warnings.contains("thread colours are not written"),
            "{warnings}"
        );
        assert!(warnings.contains("too small to sew"), "{warnings}");
        assert_eq!(decode(&exported.bytes).sewn_runs().len(), 1);
        let summary = exported.report.summary();
        assert!(
            summary.contains(&exported.report.stitches.to_string()),
            "{summary}"
        );
    }

    #[test]
    fn lock_stitches_and_travel_follow_the_settings() {
        let mut doc = Document::default();
        let a = doc.push_shape(0, square(0.0, 0.0, 10.0)).unwrap().id;
        let b = doc.push_shape(0, square(30.0, 0.0, 10.0)).unwrap().id;
        doc.operations
            .push(operation(1, "outline", OperationKind::Cut, vec![a, b]));
        let locked = export(&doc, &EmbroiderySettings::default()).unwrap();
        let bare = export(
            &doc,
            &EmbroiderySettings {
                lock_stitches: false,
                travel: Travel::Jump,
                ..EmbroiderySettings::default()
            },
        )
        .unwrap();
        assert!(locked.report.stitches > bare.report.stitches);
        let trims = |bytes: &[u8]| {
            decode(bytes)
                .events
                .iter()
                .filter(|e| matches!(e, Event::Trim(_)))
                .count()
        };
        assert_eq!(trims(&locked.bytes), 1);
        assert_eq!(trims(&bare.bytes), 0);
    }

    #[test]
    fn hoops_parse_from_width_by_height() {
        assert_eq!(Hoop::parse("100x100"), Some(Hoop::SMALL));
        assert_eq!(Hoop::parse(" 130 X 180 "), Some(Hoop::LARGE));
        assert_eq!(
            Hoop::parse("160.5x260"),
            Some(Hoop {
                width_mm: 160.5,
                height_mm: 260.0
            })
        );
        for bad in [
            "", "100", "x", "0x100", "100x-1", "nanx100", "100x1e9", "axb",
        ] {
            assert_eq!(Hoop::parse(bad), None, "{bad}");
        }
    }
    /// `doc_with`, each shape drawn with the line width given for it.
    fn doc_with_lines(shapes: &[(BezPath, Option<f64>)]) -> Document {
        let paths: Vec<BezPath> = shapes.iter().map(|(path, _)| path.clone()).collect();
        let mut doc = doc_with(&paths);
        let ids: Vec<u64> = doc
            .operations
            .iter()
            .flat_map(|op| op.members.clone())
            .collect();
        for (id, (_, width)) in ids.into_iter().zip(shapes) {
            doc.get_shape_mut(id).unwrap().production.stroke_width_mm = *width;
        }
        doc
    }

    #[test]
    fn a_shape_with_a_fill_is_filled_under_its_outline() {
        let settings = EmbroiderySettings::default();
        let outline = export(&doc_with(&[square(10.0, 10.0, 20.0)]), &settings).unwrap();
        let mut doc = doc_with(&[square(10.0, 10.0, 20.0)]);
        let id = doc.operations[0].members[0];
        doc.get_shape_mut(id).unwrap().production.fill_color = Some("#ff0000".to_string());
        let filled = export(&doc, &settings).unwrap();
        assert_eq!(filled.report.filled_shapes, 1);
        assert_eq!(filled.report.blocks[0].fill, Some(FillStitch::Tatami));
        assert!(filled.report.stitches > outline.report.stitches * 10);
        // The fill stays inside the outline, and the outline is sewn after it.
        assert_eq!(filled.report.width_mm, outline.report.width_mm);
        assert_eq!(filled.report.height_mm, outline.report.height_mm);
        let runs = decode(&filled.bytes).sewn_runs();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs.last(), decode(&outline.bytes).sewn_runs().last());
        assert_eq!(filled.report.blocks.len(), 1);
        assert!(filled.report.summary().contains("1 tatami fill"));
        assert!(
            filled
                .report
                .warnings
                .iter()
                .any(|w| w.contains("underlay"))
        );
        assert_eq!(outline.report.blocks[0].fill, None);
        assert!(!outline.report.summary().contains("fill"));

        // Every fill stitch sews the shape its own way.
        let mut counts: Vec<usize> = FillStitch::ALL
            .into_iter()
            .map(|stitch| {
                let exported = export(
                    &doc,
                    &EmbroiderySettings {
                        fill: Some(stitch),
                        ..settings.clone()
                    },
                )
                .unwrap();
                assert_eq!(exported.report.blocks[0].fill, Some(stitch));
                exported.report.stitches
            })
            .collect();
        counts.sort_unstable();
        counts.dedup();
        assert_eq!(counts.len(), FillStitch::ALL.len());

        // Asked to leave fills out, the export sews the outline alone and says so.
        let left_out = export(
            &doc,
            &EmbroiderySettings {
                fill: None,
                ..settings.clone()
            },
        )
        .unwrap();
        assert_eq!(left_out.bytes, outline.bytes);
        assert!(
            left_out
                .report
                .warnings
                .iter()
                .any(|w| w.contains("leave fills out"))
        );
        // A spacing the fill cannot be sewn with is refused.
        let refused = export(
            &doc,
            &EmbroiderySettings {
                fill_spacing_mm: Some(0.01),
                ..settings.clone()
            },
        );
        assert!(matches!(refused, Err(EmbroideryError::Plan(_))));

        // An open line has no inside: its fill colour changes nothing.
        let mut line = BezPath::new();
        line.move_to(Point::new(10.0, 10.0));
        line.line_to(Point::new(40.0, 10.0));
        line.line_to(Point::new(40.0, 30.0));
        let plain = export(&doc_with(std::slice::from_ref(&line)), &settings).unwrap();
        let mut doc = doc_with(&[line]);
        let id = doc.operations[0].members[0];
        doc.get_shape_mut(id).unwrap().production.fill_color = Some("#ff0000".to_string());
        assert_eq!(export(&doc, &settings).unwrap().bytes, plain.bytes);
    }

    #[test]
    fn operations_take_the_fill_stitch_given_for_their_colour() {
        let mut doc = doc_with(&[
            square(10.0, 10.0, 20.0),
            square(40.0, 10.0, 20.0),
            square(70.0, 10.0, 20.0),
        ]);
        for (operation, colour) in
            doc.operations
                .iter_mut()
                .zip([Some("#FF0000"), Some("#00ff00"), None])
        {
            operation.color = colour.map(str::to_string);
        }
        let ids: Vec<u64> = doc.operations.iter().map(|op| op.members[0]).collect();
        for id in ids {
            doc.get_shape_mut(id).unwrap().production.fill_color = Some("#808080".to_string());
        }
        let by_colour = |fills: Vec<ColourFill>| {
            export(
                &doc,
                &EmbroiderySettings {
                    colour_fills: fills,
                    ..EmbroiderySettings::default()
                },
            )
        };
        let entry = |colour: &str, fill: Option<FillStitch>| ColourFill {
            colour: colour.to_string(),
            fill,
            spacing_mm: None,
            angle_deg: None,
        };
        let plain = by_colour(Vec::new()).unwrap();
        let mixed = by_colour(vec![
            entry("#ff0000", Some(FillStitch::Cross)),
            entry("#0f0", None),
            // The same RGB value in another spelling must not re-enable green.
            entry("#00FF00", Some(FillStitch::Open)),
        ])
        .unwrap();
        // Red is filled with crosses, green is left open, and the operation without a
        // colour keeps the export's own fill.
        let fills: Vec<Option<FillStitch>> = mixed.report.blocks.iter().map(|b| b.fill).collect();
        assert_eq!(
            fills,
            vec![Some(FillStitch::Cross), None, Some(FillStitch::Tatami)]
        );
        assert_eq!(mixed.report.filled_shapes, 2);
        let stitches = |exported: &Exported, block: usize| exported.report.blocks[block].stitches;
        assert_ne!(stitches(&mixed, 0), stitches(&plain, 0));
        assert!(stitches(&mixed, 1) * 10 < stitches(&plain, 1));
        assert_eq!(stitches(&mixed, 2), stitches(&plain, 2));
        let summary = mixed.report.summary();
        assert!(
            summary.contains("1 tatami fill") && summary.contains("1 cross fill"),
            "{summary}"
        );
        // An entry's own spacing and angle count for its colour alone.
        let coarse = by_colour(vec![ColourFill {
            spacing_mm: Some(4.0),
            angle_deg: Some(45.0),
            ..entry("#ff0000", Some(FillStitch::Cross))
        }])
        .unwrap();
        assert!(stitches(&coarse, 0) < stitches(&mixed, 0));
        assert_eq!(stitches(&coarse, 2), stitches(&plain, 2));
        // What cannot be a colour or a spacing is refused, naming the colour.
        for bad in [
            entry("red", Some(FillStitch::Open)),
            ColourFill {
                spacing_mm: Some(0.5),
                ..entry("#ff0000", Some(FillStitch::Cross))
            },
        ] {
            let colour = bad.colour.clone();
            match by_colour(vec![bad]) {
                Err(EmbroideryError::Invalid(message)) => {
                    assert!(message.contains(&colour), "{message}");
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_wide_line_is_sewn_as_a_satin_band_of_its_width() {
        let settings = EmbroiderySettings::default();
        let hairline = export(&doc_with(&[square(10.0, 10.0, 20.0)]), &settings).unwrap();
        let wide = export(
            &doc_with_lines(&[(square(10.0, 10.0, 20.0), Some(3.0))]),
            &settings,
        )
        .unwrap();
        assert_eq!(
            (wide.report.satin_contours, wide.report.running_contours),
            (1, 0)
        );
        assert_eq!(
            (
                hairline.report.satin_contours,
                hairline.report.running_contours
            ),
            (0, 1)
        );
        // The band lies half its width to each side of the outline, and takes many more
        // stitches than a single line.
        assert!(wide.report.width_mm > hairline.report.width_mm + 2.0);
        assert!(wide.report.width_mm <= hairline.report.width_mm + 3.0 + 0.1);
        assert!(wide.report.stitches > hairline.report.stitches * 3);
        assert!(wide.report.summary().contains("satin"));
        assert!(!hairline.report.summary().contains("satin"));

        // A line too thin for a band is a single line of stitches, like no line width at all.
        let thin = export(
            &doc_with_lines(&[(square(10.0, 10.0, 20.0), Some(0.5))]),
            &settings,
        )
        .unwrap();
        assert_eq!(thin.bytes, hairline.bytes);
    }

    #[test]
    fn a_given_line_width_applies_to_shapes_that_carry_none() {
        let doc = doc_with_lines(&[
            (square(0.0, 0.0, 20.0), None),
            (square(30.0, 0.0, 20.0), Some(0.5)),
        ]);
        let settings = EmbroiderySettings {
            line_width_mm: Some(4.0),
            ..EmbroiderySettings::default()
        };
        let exported = export(&doc, &settings).unwrap();
        // The shape with its own thin line keeps it.
        assert_eq!(
            (
                exported.report.satin_contours,
                exported.report.running_contours
            ),
            (1, 1)
        );
        let closer = export(
            &doc,
            &EmbroiderySettings {
                satin_spacing_mm: 0.25,
                ..settings.clone()
            },
        )
        .unwrap();
        assert!(closer.report.stitches > exported.report.stitches);
    }

    #[test]
    fn a_line_too_wide_for_a_band_is_sewn_narrower_and_reported() {
        let doc = doc_with_lines(&[(square(20.0, 20.0, 30.0), Some(25.0))]);
        let exported = export(&doc, &EmbroiderySettings::default()).unwrap();
        assert!(exported.report.width_mm <= 30.0 + MAX_SATIN_WIDTH_MM + 0.1);
        let warnings = exported.report.warnings.join("\n");
        assert!(warnings.contains("wider than"), "{warnings}");

        for settings in [
            EmbroiderySettings {
                satin_spacing_mm: 0.0,
                ..EmbroiderySettings::default()
            },
            EmbroiderySettings {
                line_width_mm: Some(-1.0),
                ..EmbroiderySettings::default()
            },
            EmbroiderySettings {
                line_width_mm: Some(f64::NAN),
                ..EmbroiderySettings::default()
            },
        ] {
            assert!(export(&doc, &settings).is_err(), "{settings:?}");
        }
    }
}
