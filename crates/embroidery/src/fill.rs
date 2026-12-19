//! Fill stitches: the inside of a shape sewn in parallel rows or as a grid of crosses.
//!
//! The four fills are our own design from what the stitches are (see `docs/formats/pes.md`).
//! All of them start from the same scan: the shape's closed contours are turned so that the
//! rows lie level, and every row is cut where it crosses a contour (even-odd, so a contour
//! inside another is a hole). Rows that lie under each other without a split form a section,
//! which is sewn in one go; the needle leaves the fabric only between sections.
//!
//! Not done: underlay, pull compensation, and hidden travel between sections.

use std::ops::RangeInclusive;

use kurbo::{Affine, Point};

use crate::plan::{self, MAX_RUN_POINTS, PlanError};

mod joins;
use joins::Joins;

/// The closest and widest rows of a fill, in millimetres.
pub const FILL_SPACING_MM: RangeInclusive<f64> = 0.2..=10.0;
/// The smallest and largest cross of a cross stitch fill, in millimetres.
pub const CROSS_SIZE_MM: RangeInclusive<f64> = 1.0..=8.0;
/// The row spacing of a tatami or split satin fill when none is given, in millimetres.
pub const DEFAULT_DENSE_SPACING_MM: f64 = 0.4;
/// The row spacing of an open fill when none is given, in millimetres.
pub const DEFAULT_OPEN_SPACING_MM: f64 = 2.0;
/// The size of one cross when none is given, in millimetres.
pub const DEFAULT_CROSS_SIZE_MM: f64 = 2.0;
/// The longest stitch of a split satin row, in millimetres: a longer row is divided.
pub const SPLIT_LENGTH_MM: f64 = 7.0;
/// The largest fill angle either way, in degrees.
pub const MAX_FILL_ANGLE_DEG: f64 = 360.0;

/// The most rows one fill may have.
const MAX_ROWS: f64 = 20_000.0;
/// A row shorter than this is left out, in millimetres.
const SHORTEST_ROW_MM: f64 = 0.3;
/// Two needle positions closer than this are one, in millimetres.
const COINCIDENT_MM: f64 = 0.05;
/// How far a tatami row's needle positions are shifted, as parts of the stitch length, in
/// rows 0 to 3; the pattern repeats every four rows.
const STAGGER: [f64; 4] = [0.0, 0.5, 0.25, 0.75];
/// The shortest stitch at the end of a tatami row, as a part of the stitch length, and its
/// upper limit in millimetres.
const SHORT_END: (f64, f64) = (0.3, 0.6);
/// Sections are sewn in the order found once there are more than this; below it the nearest
/// one is sewn next.
const MAX_SORTED_SECTIONS: usize = 2_000;
/// The needle moves on to the next section without leaving the fabric when that starts
/// within this many row spacings.
const JOIN_ROWS: f64 = 1.5;
/// The longest move along a grid line between two rows of crosses that is sewn, in crosses.
const JOIN_CROSSES: f64 = 3.0;

/// How the inside of a filled shape is sewn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillStitch {
    /// Close rows of stitches of the stitch length. The needle positions are shifted from
    /// row to row, so they form no lines across the rows.
    Tatami,
    /// Close rows that each run from edge to edge, like a satin stitch. A row longer than
    /// [`SPLIT_LENGTH_MM`] is divided into equal stitches, shifted by half a stitch in every
    /// second row.
    SplitSatin,
    /// A grid of crosses: every grid square whose centre lies inside the shape gets both of
    /// its diagonals.
    Cross,
    /// Rows of running stitch set apart, so the fabric shows between them.
    Open,
}

impl FillStitch {
    pub const ALL: [FillStitch; 4] = [
        FillStitch::Tatami,
        FillStitch::SplitSatin,
        FillStitch::Cross,
        FillStitch::Open,
    ];

    /// The name used in commands and reports.
    pub fn name(self) -> &'static str {
        match self {
            FillStitch::Tatami => "tatami",
            FillStitch::SplitSatin => "split-satin",
            FillStitch::Cross => "cross",
            FillStitch::Open => "open",
        }
    }

    /// The fill named `text` (see [`FillStitch::name`]).
    pub fn parse(text: &str) -> Option<FillStitch> {
        let text = text.trim();
        FillStitch::ALL
            .into_iter()
            .find(|stitch| stitch.name().eq_ignore_ascii_case(text))
    }

    /// The row spacing, or the size of one cross, when none is given.
    pub fn default_spacing_mm(self) -> f64 {
        match self {
            FillStitch::Tatami | FillStitch::SplitSatin => DEFAULT_DENSE_SPACING_MM,
            FillStitch::Cross => DEFAULT_CROSS_SIZE_MM,
            FillStitch::Open => DEFAULT_OPEN_SPACING_MM,
        }
    }

    /// The row spacings, or cross sizes, this fill can be sewn with.
    pub fn spacing_range(self) -> RangeInclusive<f64> {
        match self {
            FillStitch::Cross => CROSS_SIZE_MM,
            _ => FILL_SPACING_MM,
        }
    }

    /// What the spacing of this fill measures.
    fn spacing_name(self) -> &'static str {
        match self {
            FillStitch::Cross => "cross size",
            _ => "fill spacing",
        }
    }
}

/// How a shape is filled.
#[derive(Debug, Clone, PartialEq)]
pub struct FillSettings {
    pub stitch: FillStitch,
    /// The distance between rows, in millimetres; for [`FillStitch::Cross`] the size of one
    /// cross.
    pub spacing_mm: f64,
    /// The angle of the rows to the horizontal, in degrees.
    pub angle_deg: f64,
    /// The longest stitch along a tatami or open row, in millimetres.
    pub stitch_length_mm: f64,
    /// Start and end every section with lock stitches.
    pub lock_stitches: bool,
}

impl FillSettings {
    pub fn validate(&self) -> Result<(), PlanError> {
        let range = self.stitch.spacing_range();
        if !(self.spacing_mm.is_finite() && range.contains(&self.spacing_mm)) {
            return Err(PlanError::FillSpacing {
                what: self.stitch.spacing_name(),
                min: *range.start(),
                max: *range.end(),
                got: self.spacing_mm,
            });
        }
        if !(self.angle_deg.is_finite() && self.angle_deg.abs() <= MAX_FILL_ANGLE_DEG) {
            return Err(PlanError::FillAngle(self.angle_deg));
        }
        plan::RunSettings {
            stitch_length_mm: self.stitch_length_mm,
            lock_stitches: self.lock_stitches,
        }
        .validate()
    }
}

/// The stitches that fill the area inside `contours`: closed outlines, where a contour inside
/// another is a hole (even-odd). Each returned run is sewn without leaving the fabric; the
/// needle travels between runs. No runs means the area is too small to hold a row.
pub fn fill(
    contours: &[Vec<Point>],
    settings: &FillSettings,
) -> Result<Vec<Vec<Point>>, PlanError> {
    settings.validate()?;
    // Everything is worked out with the rows level and turned back at the end.
    let level = Affine::rotate(-settings.angle_deg.to_radians());
    let mut polygons: Vec<Vec<Point>> = Vec::with_capacity(contours.len());
    for contour in contours {
        if contour
            .iter()
            .any(|point| !(point.x.is_finite() && point.y.is_finite()))
        {
            return Err(PlanError::NotFinite);
        }
        if contour.len() >= 3 {
            let polygon: Vec<_> = contour.iter().map(|point| level * *point).collect();
            if polygon.iter().any(|p| !p.is_finite()) {
                return Err(PlanError::NotFinite);
            }
            polygons.push(polygon);
        }
    }
    // A cross is sewn wherever a square's centre is inside, however narrow the shape is
    // there; the other fills sew along the rows and leave out a stretch too short to sew.
    let shortest = match settings.stitch {
        FillStitch::Cross => 0.0,
        _ => SHORTEST_ROW_MM,
    };
    let rows = Rows::scan(&polygons, settings.spacing_mm, shortest)?;
    let runs = match settings.stitch {
        FillStitch::Cross => cross_runs(&rows)?,
        stitch => row_runs(&rows, &polygons, stitch, settings.stitch_length_mm)?,
    };
    let turned = Affine::rotate(settings.angle_deg.to_radians());
    // Lock stitches also occupy positions in the output.
    let mut remaining = MAX_RUN_POINTS;
    runs.into_iter()
        .filter(|run| run.len() >= 2)
        .map(|run| {
            let run: Vec<Point> = run.into_iter().map(|point| turned * point).collect();
            let run = if settings.lock_stitches {
                plan::with_locks(run)
            } else {
                run
            };
            remaining = remaining
                .checked_sub(run.len())
                .ok_or(PlanError::TooManyPoints)?;
            Ok(run)
        })
        .collect()
}

/// One stretch of a row inside the shape: where it starts and ends along the row.
type Span = (f64, f64);

/// The level rows across a shape. Row number `k` lies at `(k + 0.5) × spacing`, counted from
/// the document's origin, so shapes next to each other share their rows.
struct Rows {
    /// The number of the first row.
    first: i64,
    spacing: f64,
    /// The spans of each row, left to right.
    spans: Vec<Vec<Span>>,
}

impl Rows {
    /// The rows across `polygons`, without the spans shorter than `shortest`.
    fn scan(polygons: &[Vec<Point>], spacing: f64, shortest: f64) -> Result<Rows, PlanError> {
        let empty = Rows {
            first: 0,
            spacing,
            spans: Vec::new(),
        };
        if polygons.is_empty() {
            return Ok(empty);
        }
        let heights = || polygons.iter().flatten().map(|point| point.y);
        let (top, bottom) = (
            heights().fold(f64::INFINITY, f64::min),
            heights().fold(f64::NEG_INFINITY, f64::max),
        );
        // The first row at or below the top, and the last one above the bottom.
        let (first, last) = (
            (top / spacing - 0.5).ceil(),
            (bottom / spacing - 0.5).ceil() - 1.0,
        );
        if !(first.is_finite() && last.is_finite()) {
            return Err(PlanError::TooManyPoints);
        }
        if last < first {
            return Ok(empty);
        }
        if last - first + 1.0 > MAX_ROWS || first.abs() > 1e15 || last.abs() > 1e15 {
            return Err(PlanError::TooManyPoints);
        }
        let count = (last - first + 1.0) as usize;
        let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); count];
        let mut total = 0usize;
        for polygon in polygons {
            for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                if a.y == b.y {
                    continue;
                }
                let (upper, lower) = if a.y < b.y { (a, b) } else { (b, a) };
                // An edge owns the rows from its upper end down to, not including, its lower
                // end, so a row through a corner is cut once.
                let from = (upper.y / spacing - 0.5).ceil().max(first);
                let to = ((lower.y / spacing - 0.5).ceil() - 1.0).min(last);
                let mut row = from;
                while row <= to {
                    let y = (row + 0.5) * spacing;
                    let along = (y - upper.y) / (lower.y - upper.y);
                    if let Some(cuts) = crossings.get_mut((row - first) as usize) {
                        let x = upper.x + along * (lower.x - upper.x);
                        if !x.is_finite() {
                            return Err(PlanError::NotFinite);
                        }
                        cuts.push(x);
                    }
                    total += 1;
                    if total > MAX_RUN_POINTS {
                        return Err(PlanError::TooManyPoints);
                    }
                    row += 1.0;
                }
            }
        }
        let spans = crossings
            .into_iter()
            .map(|mut cuts| {
                cuts.sort_by(f64::total_cmp);
                cuts.as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|[from, to]| to > from && to - from >= shortest)
                    .map(|[from, to]| (*from, *to))
                    .collect()
            })
            .collect();
        Ok(Rows {
            first: first as i64,
            spacing,
            spans,
        })
    }

    /// The number of the row at `index`, counted from the document's origin.
    fn number(&self, index: usize) -> i64 {
        self.first
            .saturating_add(i64::try_from(index).unwrap_or(i64::MAX))
    }

    /// The height of the row at `index`.
    fn y(&self, index: usize) -> f64 {
        (self.number(index) as f64 + 0.5) * self.spacing
    }
}

/// Rows under each other that are sewn in one go: one span from each of a stretch of rows.
struct Section {
    /// The index of the first row.
    first_row: usize,
    spans: Vec<Span>,
}

/// Where sewing a section starts.
#[derive(Clone, Copy)]
struct Entry {
    from_top: bool,
    from_left: bool,
}

impl Entry {
    const ALL: [Entry; 4] = [
        Entry {
            from_top: true,
            from_left: true,
        },
        Entry {
            from_top: true,
            from_left: false,
        },
        Entry {
            from_top: false,
            from_left: true,
        },
        Entry {
            from_top: false,
            from_left: false,
        },
    ];
}

impl Section {
    /// The index of the row sewn at `step`, and its span.
    fn row(&self, entry: Entry, step: usize) -> Option<(usize, Span)> {
        let index = if entry.from_top {
            step
        } else {
            self.spans.len().checked_sub(step + 1)?
        };
        Some((self.first_row + index, *self.spans.get(index)?))
    }

    /// The first needle position when sewing starts at `entry`.
    fn start(&self, rows: &Rows, entry: Entry) -> Option<Point> {
        let (row, (left, right)) = self.row(entry, 0)?;
        Some(Point::new(
            if entry.from_left { left } else { right },
            rows.y(row),
        ))
    }
}

fn overlap(a: &Span, b: &Span) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// Splits the rows into sections. A span continues the section of the span above it when the
/// two lie over each other and over nothing else; where the shape forks or two arms meet, new
/// sections start.
fn sections(
    rows: &Rows,
    mut connected: impl FnMut(usize, Span, Span) -> Result<bool, PlanError>,
) -> Result<Vec<Section>, PlanError> {
    let mut sections: Vec<Section> = Vec::new();
    // The section each span of the row above belongs to.
    let mut above: Vec<usize> = Vec::new();
    let mut spans_above: &[Span] = &[];
    for (row, spans) in rows.spans.iter().enumerate() {
        let mut here = Vec::with_capacity(spans.len());
        for (at, span) in spans.iter().enumerate() {
            // The spans of a row lie left to right and apart, so the ones over `span` are
            // neighbours: the first that ends right of where it starts, and those after it.
            let first = spans_above.partition_point(|other| other.1 <= span.0);
            let over = |index: usize| spans_above.get(index).filter(|other| overlap(other, span));
            let continued = match (over(first), over(first + 1)) {
                // For the same reason the span above lies over nothing else when it is clear
                // of the spans next to this one.
                (Some(other), None)
                    if [at.checked_sub(1), at.checked_add(1)]
                        .into_iter()
                        .flatten()
                        .filter_map(|beside| spans.get(beside))
                        .all(|beside| !overlap(other, beside)) =>
                {
                    if connected(row - 1, *other, *span)? {
                        above.get(first).copied()
                    } else {
                        None
                    }
                }
                _ => None,
            };
            let index = continued.unwrap_or_else(|| {
                sections.push(Section {
                    first_row: row,
                    spans: Vec::new(),
                });
                sections.len() - 1
            });
            if let Some(section) = sections.get_mut(index) {
                section.spans.push(*span);
            }
            here.push(index);
        }
        above = here;
        spans_above = spans;
    }
    Ok(sections)
}

/// Sews every section of `rows`, the nearest one next, joining sections that start where the
/// last one ended.
fn row_runs(
    rows: &Rows,
    polygons: &[Vec<Point>],
    stitch: FillStitch,
    stitch_length: f64,
) -> Result<Vec<Vec<Point>>, PlanError> {
    let mut joins = Joins::new(rows, polygons)?;
    let sections = sections(rows, |row, above, below| {
        // A section can be sewn from any corner. Check both possible
        // connections before grouping the spans into one continuous run.
        let (left, right) = if stitch == FillStitch::SplitSatin {
            (below.1, below.0)
        } else {
            below
        };
        Ok(joins.inside(
            row,
            Point::new(above.0, rows.y(row)),
            Point::new(left, rows.y(row + 1)),
        )? && joins.inside(
            row,
            Point::new(above.1, rows.y(row)),
            Point::new(right, rows.y(row + 1)),
        )?)
    })?;
    let mut waiting: Vec<Option<Section>> = sections.into_iter().map(Some).collect();
    let sorted = waiting.len() <= MAX_SORTED_SECTIONS;
    let mut runs: Vec<Vec<Point>> = Vec::new();
    let mut at: Option<Point> = None;
    // The row and the span the needle stopped on.
    let mut ended: Option<(usize, Span)> = None;
    let mut total = 0usize;
    let step = match stitch {
        FillStitch::SplitSatin => SPLIT_LENGTH_MM,
        _ => stitch_length,
    };
    for turn in 0..waiting.len() {
        let pick = if sorted {
            waiting
                .iter()
                .enumerate()
                .filter_map(|(index, section)| {
                    let (entry, away) = nearest(rows, section.as_ref()?, at)?;
                    Some((index, entry, away))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))
        } else {
            waiting
                .get(turn)
                .and_then(Option::as_ref)
                .and_then(|section| nearest(rows, section, at))
                .map(|(entry, away)| (turn, entry, away))
        };
        let Some((index, entry, away)) = pick else {
            break;
        };
        let Some(section) = waiting.get_mut(index).and_then(Option::take) else {
            break;
        };
        let budget = MAX_RUN_POINTS.saturating_sub(total);
        let points = match stitch {
            FillStitch::SplitSatin => sew_split_satin(rows, &section, entry, budget)?,
            _ => sew_rows(rows, &section, entry, stitch_length, budget)?,
        };
        // The needle sews on into this section only where the shape itself carries on: from
        // the row it stopped on to the next one, between spans that lie over each other.
        // Anything else is a way across open fabric, which is travelled, not sewn.
        let carries_on = match (ended, section.row(entry, 0), at, points.first()) {
            (Some((row, span)), Some((next, start)), Some(from), Some(to)) => {
                away <= JOIN_ROWS * rows.spacing
                    && row.abs_diff(next) == 1
                    && overlap(&span, &start)
                    && joins.inside(row.min(next), from, *to)?
            }
            _ => false,
        };
        match runs.last_mut() {
            Some(run) if carries_on => {
                let previous = run.len();
                let mut points = points.into_iter();
                // The way there runs along the edge; a long one is divided.
                if let Some(first) = points.next() {
                    push_line(run, first, step);
                }
                // Include any intermediate positions between sections.
                total += run.len() - previous + points.len();
                if total > MAX_RUN_POINTS {
                    return Err(PlanError::TooManyPoints);
                }
                for point in points {
                    push(run, point);
                }
            }
            _ => {
                total += points.len();
                if total > MAX_RUN_POINTS {
                    return Err(PlanError::TooManyPoints);
                }
                runs.push(points);
            }
        }
        at = runs.last().and_then(|run| run.last()).copied();
        ended = section.row(entry, section.spans.len().saturating_sub(1));
    }
    Ok(runs)
}

/// The corner of `section` nearest to the needle at `at`, and how far away it is. With the
/// needle nowhere yet, sewing starts at the top left.
fn nearest(rows: &Rows, section: &Section, at: Option<Point>) -> Option<(Entry, f64)> {
    Entry::ALL
        .into_iter()
        .filter_map(|entry| {
            let start = section.start(rows, entry)?;
            Some((entry, at.map_or(0.0, |at| at.distance(start))))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// A section as rows of stitches no longer than `stitch_length`, sewn there and back. The
/// needle positions inside a row sit on a grid counted from the document's origin and shifted
/// from row to row ([`STAGGER`]), so they line up neither with the rows next to them nor
/// differently in the section next door. More than `budget` positions are refused.
fn sew_rows(
    rows: &Rows,
    section: &Section,
    entry: Entry,
    stitch_length: f64,
    budget: usize,
) -> Result<Vec<Point>, PlanError> {
    let short_end = (SHORT_END.0 * stitch_length).min(SHORT_END.1);
    let mut out: Vec<Point> = Vec::new();
    for step in 0..section.spans.len() {
        let Some((row, (left, right))) = section.row(entry, step) else {
            continue;
        };
        let y = rows.y(row);
        let forward = entry.from_left == step.is_multiple_of(2);
        let (from, to) = if forward {
            (left, right)
        } else {
            (right, left)
        };
        // Checked before the row is laid out, so a shape too large to sew costs no memory.
        if !fits(
            &out,
            Point::new(from, y),
            right - left,
            stitch_length,
            budget,
        ) {
            return Err(PlanError::TooManyPoints);
        }
        let shift = STAGGER
            .get(rows.number(row).rem_euclid(4) as usize)
            .copied()
            .unwrap_or(0.0)
            * stitch_length;
        let first = shift + ((left - shift) / stitch_length).ceil() * stitch_length;
        // Counted, not added up: far from the origin a step can be too small to move a
        // coordinate, and a loop that waits for it to pass the row's end would never end.
        let positions = ((right - first) / stitch_length).ceil().max(0.0) as usize;
        let mut inner: Vec<f64> = (0..positions)
            .map(|index| first + index as f64 * stitch_length)
            .filter(|x| *x > left && *x < right)
            .collect();
        settle(left, right, &mut inner, stitch_length, short_end);
        if !forward {
            inner.reverse();
        }
        // The step from the row before runs along the edge; a long one is divided.
        push_line(&mut out, Point::new(from, y), stitch_length);
        for x in inner {
            push(&mut out, Point::new(x, y));
        }
        push(&mut out, Point::new(to, y));
    }
    Ok(out)
}

/// Moves or drops the needle positions next to a row's ends so that no stitch there is
/// shorter than `short_end` and none longer than `stitch_length`.
fn settle(left: f64, right: f64, inner: &mut Vec<f64>, stitch_length: f64, short_end: f64) {
    if let Some(first) = inner.first().copied()
        && first - left < short_end
    {
        let next = inner.get(1).copied().unwrap_or(right);
        match inner.first_mut() {
            Some(first) if next - left > stitch_length => *first = (left + next) / 2.0,
            _ => {
                inner.remove(0);
            }
        }
    }
    if let Some(last) = inner.last().copied()
        && right - last < short_end
    {
        let before = inner
            .len()
            .checked_sub(2)
            .and_then(|index| inner.get(index))
            .copied()
            .unwrap_or(left);
        match inner.last_mut() {
            Some(last) if right - before > stitch_length => *last = (before + right) / 2.0,
            _ => {
                inner.pop();
            }
        }
    }
}

/// A section as satin: the needle goes from one edge to the other and one row on with every
/// crossing. A crossing longer than [`SPLIT_LENGTH_MM`] is divided into equal stitches; in
/// every second row the dividing positions are shifted by half a stitch, so they form no line.
/// More than `budget` positions are refused.
fn sew_split_satin(
    rows: &Rows,
    section: &Section,
    entry: Entry,
    budget: usize,
) -> Result<Vec<Point>, PlanError> {
    let mut out: Vec<Point> = Vec::new();
    let count = section.spans.len();
    for step in 0..count {
        let Some((row, (left, right))) = section.row(entry, step) else {
            continue;
        };
        let y = rows.y(row);
        let shifted = rows.number(row).rem_euclid(2) == 1;
        let from_left = entry.from_left == step.is_multiple_of(2);
        let (near, far) = if from_left {
            (left, right)
        } else {
            (right, left)
        };
        let along = if count == 1 { right - left } else { 0.0 };
        if !fits(&out, Point::new(near, y), along, SPLIT_LENGTH_MM, budget) {
            return Err(PlanError::TooManyPoints);
        }
        push_split(&mut out, Point::new(near, y), shifted);
        // A single row has no row to cross to: it is sewn from end to end.
        if count == 1 {
            push_split(&mut out, Point::new(far, y), shifted);
        }
    }
    Ok(out)
}

/// Whether `out` stays within `budget` positions when the needle sews on to `to` and then
/// `along` millimetres further, in stitches of `length`.
fn fits(out: &[Point], to: Point, along: f64, length: f64, budget: usize) -> bool {
    let way = out.last().map_or(0.0, |from| from.distance(to));
    // A few more than the stitches: both ends, and the positions a shifted row adds.
    out.len() as f64 + (way + along) / length + 4.0 <= budget as f64
}

/// Adds the stitch to `to`, divided into equal parts no longer than [`SPLIT_LENGTH_MM`].
/// `shifted` moves the dividing positions by half a part.
fn push_split(out: &mut Vec<Point>, to: Point, shifted: bool) {
    if let Some(from) = out.last().copied() {
        let parts = (from.distance(to) / SPLIT_LENGTH_MM).ceil();
        if parts >= 2.0 {
            let mut part = 1.0;
            while part < parts || (shifted && part <= parts) {
                let along = if shifted { part - 0.5 } else { part } / parts;
                push(out, from.lerp(to, along));
                part += 1.0;
            }
        }
    }
    push(out, to);
}

/// The crosses of every grid square whose centre is inside the shape. A row of squares is
/// sewn as a zigzag of diagonals to its end, one stitch up its last square's side, and the
/// other diagonals back, which ends a square below where it started: at the start of the next
/// row when that begins in the same column. Rows under each other are sewn as one section,
/// like the rows of the other fills, so an arm of the shape is finished before the next.
fn cross_runs(rows: &Rows) -> Result<Vec<Vec<Point>>, PlanError> {
    let size = rows.spacing;
    // The squares of each row whose centre is inside, as stretches along the row.
    let mut stretches: Vec<Vec<Span>> = Vec::with_capacity(rows.spans.len());
    for spans in &rows.spans {
        let mut row: Vec<Span> = Vec::new();
        for (left, right) in spans {
            let (from, to) = (
                (left / size - 0.5).ceil() * size,
                ((right / size - 0.5).floor() + 1.0) * size,
            );
            if to <= from {
                continue;
            }
            match row.last_mut() {
                Some(last) if from <= last.1 => last.1 = last.1.max(to),
                _ => row.push((from, to)),
            }
        }
        stretches.push(row);
    }
    // Count merged stretches. Every cross adds two positions and each stretch
    // turns once. Its start may coincide with the end of the previous row.
    let minimum: f64 = stretches
        .iter()
        .flatten()
        .map(|(left, right)| 2.0 * ((right - left) / size).round() + 1.0)
        .sum();
    if !minimum.is_finite() || minimum > MAX_RUN_POINTS as f64 {
        return Err(PlanError::TooManyPoints);
    }
    let grid = Rows {
        first: rows.first,
        spacing: size,
        spans: stretches,
    };
    let mut waiting: Vec<Option<Section>> = sections(&grid, |_, _, _| Ok(true))?
        .into_iter()
        .map(Some)
        .collect();
    let sorted = waiting.len() <= MAX_SORTED_SECTIONS;
    let top_left = Entry {
        from_top: true,
        from_left: true,
    };
    let mut runs: Vec<Vec<Point>> = Vec::new();
    let mut total = 0usize;
    // The row of crosses sewn last.
    let mut ended: Option<Span> = None;
    for turn in 0..waiting.len() {
        let at = runs.last().and_then(|run| run.last()).copied();
        // The section whose first square is nearest; the first found to begin with.
        let pick = if sorted {
            waiting
                .iter()
                .enumerate()
                .filter_map(|(index, section)| {
                    let start = section.as_ref()?.start(&grid, top_left)?;
                    Some((index, at.map_or(0.0, |at| at.distance(start))))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(index, _)| index)
        } else {
            Some(turn)
        };
        let Some(section) = pick.and_then(|index| waiting.get_mut(index)?.take()) else {
            break;
        };
        for step in 0..section.spans.len() {
            let Some((row, (left, right))) = section.row(top_left, step) else {
                continue;
            };
            let (top, bottom) = (grid.y(row) - size / 2.0, grid.y(row) + size / 2.0);
            let count = ((right - left) / size).round() as usize;
            // There: top, bottom, top … along the grid lines; back: the other corners.
            let corner = |node: usize, there: bool| {
                let upper = node.is_multiple_of(2) == there;
                Point::new(left + node as f64 * size, if upper { top } else { bottom })
            };
            let start = corner(0, true);
            // The way to this row is sewn where crosses lie along it: those of the row sewn
            // last or of this one, which then reach each other.
            let joined = runs
                .last()
                .and_then(|run| run.last())
                .is_some_and(|at| reaches(*at, start, size))
                && ended.is_some_and(|(from, to)| {
                    left <= to + COINCIDENT_MM && from <= right + COINCIDENT_MM
                });
            ended = Some((left, right));
            if !joined {
                runs.push(Vec::new());
            }
            let Some(run) = runs.last_mut() else {
                continue;
            };
            // To a joined row: along the grid line between the two rows, a square at a time.
            let previous = run.len();
            push_line(run, start, size);
            total += run.len() - previous + count * 2 + 1;
            if total > MAX_RUN_POINTS {
                return Err(PlanError::TooManyPoints);
            }
            for node in 1..=count {
                push(run, corner(node, true));
            }
            for node in (0..=count).rev() {
                push(run, corner(node, false));
            }
        }
    }
    Ok(runs)
}

/// The needle at `at` can sew its way to `start`: both lie on one grid line, a few crosses
/// apart at most.
fn reaches(at: Point, start: Point, size: f64) -> bool {
    (at.y - start.y).abs() < COINCIDENT_MM
        && (at.x - start.x).abs() <= JOIN_CROSSES * size + COINCIDENT_MM
}

/// Adds a needle position unless the needle is already there.
fn push(out: &mut Vec<Point>, point: Point) {
    if out
        .last()
        .is_none_or(|last| last.distance(point) >= COINCIDENT_MM)
    {
        out.push(point);
    }
}

/// Adds the way to `to` in equal stitches no longer than `stitch_length`.
fn push_line(out: &mut Vec<Point>, to: Point, stitch_length: f64) {
    if let Some(from) = out.last().copied() {
        let parts = (from.distance(to) / stitch_length).ceil();
        let mut part = 1.0;
        while part < parts {
            push(out, from.lerp(to, part / parts));
            part += 1.0;
        }
    }
    push(out, to);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(stitch: FillStitch) -> FillSettings {
        FillSettings {
            stitch,
            spacing_mm: stitch.default_spacing_mm(),
            angle_deg: 0.0,
            stitch_length_mm: 2.5,
            lock_stitches: false,
        }
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<Point> {
        vec![
            Point::new(x, y),
            Point::new(x + width, y),
            Point::new(x + width, y + height),
            Point::new(x, y + height),
        ]
    }

    #[test]
    fn a_joined_cross_row_reuses_its_start() {
        let mut options = settings(FillStitch::Cross);
        options.spacing_mm = 1.0;
        let runs = fill(&[rect(0.0, 0.0, 976.0, 256.0)], &options).unwrap();
        assert_eq!(needle_positions(&runs), 499_969);
    }

    #[test]
    fn empty_contours_and_overflowing_row_bounds_are_different() {
        let mut options = settings(FillStitch::Tatami);
        options.spacing_mm = 0.2;
        assert!(fill(&[], &options).unwrap().is_empty());
        assert!(fill(&[rect(0.0, 1e308, 4.0, 1e307)], &options).is_err());
    }

    #[test]
    fn a_gap_between_consecutive_rows_requires_travel() {
        for stitch in [FillStitch::Tatami, FillStitch::Open, FillStitch::SplitSatin] {
            let mut options = settings(stitch);
            options.spacing_mm = 0.4;
            let solid = [rect(0.0, 0.0, 4.0, 0.8)];
            assert_eq!(fill(&solid, &options).unwrap().len(), 1);
            for bottom in [0.3, 0.48] {
                // The second gap misses even a sample halfway between the rows.
                let separate = [rect(0.0, 0.0, 4.0, bottom), rect(0.0, 0.5, 4.0, 0.3)];
                let runs = fill(&separate, &options).unwrap();
                assert_eq!(runs.len(), 2, "{stitch:?} {bottom}");
                assert!(stitches(&runs).iter().all(|(a, b)| a.y == b.y));
            }
        }
    }

    #[test]
    fn cross_fill_includes_locks_in_the_point_limit() {
        let mut options = settings(FillStitch::Cross);
        options.spacing_mm = 1.0;
        let shape = [rect(0.0, 0.0, (MAX_RUN_POINTS / 2 - 1) as f64, 1.0)];
        assert_eq!(
            needle_positions(&fill(&shape, &options).unwrap()),
            MAX_RUN_POINTS
        );
        options.lock_stitches = true;
        assert!(matches!(
            fill(&shape, &options),
            Err(PlanError::TooManyPoints)
        ));
    }

    fn circle(centre: Point, radius: f64) -> Vec<Point> {
        (0..90)
            .map(|step| {
                let angle = f64::from(step) * std::f64::consts::TAU / 90.0;
                centre + kurbo::Vec2::new(angle.cos(), angle.sin()) * radius
            })
            .collect()
    }

    fn stitches(runs: &[Vec<Point>]) -> Vec<(Point, Point)> {
        runs.iter()
            .flat_map(|run| run.windows(2).map(|pair| (pair[0], pair[1])))
            .collect()
    }

    fn needle_positions(runs: &[Vec<Point>]) -> usize {
        runs.iter().map(Vec::len).sum()
    }

    fn longest(runs: &[Vec<Point>]) -> f64 {
        stitches(runs)
            .iter()
            .map(|(a, b)| a.distance(*b))
            .fold(0.0, f64::max)
    }

    /// How far `point` is from the nearest stitch.
    fn away(runs: &[Vec<Point>], point: Point) -> f64 {
        stitches(runs)
            .iter()
            .map(|(a, b)| {
                let along = ((point - *a).dot(*b - *a) / (*b - *a).hypot2()).clamp(0.0, 1.0);
                a.lerp(*b, along).distance(point)
            })
            .fold(f64::INFINITY, f64::min)
    }

    fn inside(point: Point, x: f64, y: f64, width: f64, height: f64, slack: f64) -> bool {
        point.x >= x - slack
            && point.x <= x + width + slack
            && point.y >= y - slack
            && point.y <= y + height + slack
    }

    /// The needle positions that are not on the left or right edge, by row, top to bottom.
    fn inner_by_row(run: &[Point], left: f64, right: f64) -> Vec<Vec<f64>> {
        let mut rows: Vec<(f64, Vec<f64>)> = Vec::new();
        for point in run {
            if (point.x - left).abs() < 1e-6 || (point.x - right).abs() < 1e-6 {
                continue;
            }
            match rows.iter_mut().find(|(y, _)| (y - point.y).abs() < 1e-6) {
                Some((_, row)) => row.push(point.x),
                None => rows.push((point.y, vec![point.x])),
            }
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, row)| row).collect()
    }

    /// The smallest distance along the rows between needle positions of rows next to each
    /// other.
    fn closest_between_rows(rows: &[Vec<f64>]) -> f64 {
        rows.windows(2)
            .flat_map(|pair| {
                pair[0]
                    .iter()
                    .flat_map(|a| pair[1].iter().map(move |b| (a - b).abs()))
            })
            .fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn tatami_covers_the_shape_with_stitches_no_longer_than_asked() {
        let tatami = settings(FillStitch::Tatami);
        let runs = fill(&[rect(10.0, 10.0, 30.0, 20.0)], &tatami).unwrap();
        assert_eq!(
            runs.len(),
            1,
            "a rectangle is sewn without leaving the fabric"
        );
        assert!(
            runs.iter()
                .flatten()
                .all(|p| inside(*p, 10.0, 10.0, 30.0, 20.0, 1e-6))
        );
        assert!(longest(&runs) <= tatami.stitch_length_mm + 1e-9);
        // No spot inside is further from a stitch than the rows are apart.
        for step in 0..150 {
            let probe = Point::new(
                10.3 + f64::from(step % 15) * 2.1,
                10.3 + f64::from(step / 15) * 2.1,
            );
            assert!(away(&runs, probe) <= tatami.spacing_mm, "{probe:?}");
        }
        let wider = FillSettings {
            spacing_mm: 0.8,
            ..tatami.clone()
        };
        let sparse = fill(&[rect(10.0, 10.0, 30.0, 20.0)], &wider).unwrap();
        assert!(needle_positions(&sparse) < needle_positions(&runs));

        // Lock stitches step along the first stitch and back.
        let locked = fill(
            &[rect(10.0, 10.0, 30.0, 20.0)],
            &FillSettings {
                lock_stitches: true,
                ..tatami
            },
        )
        .unwrap();
        assert!(needle_positions(&locked) > needle_positions(&runs));
        assert_eq!(locked[0][0], locked[0][2]);
    }

    #[test]
    fn tatami_needle_positions_do_not_line_up_from_row_to_row() {
        let tatami = settings(FillStitch::Tatami);
        let runs = fill(&[rect(10.0, 10.0, 30.0, 20.0)], &tatami).unwrap();
        let rows = inner_by_row(&runs[0], 10.0, 40.0);
        assert!(rows.len() > 40);
        assert!(closest_between_rows(&rows) > 0.2 * tatami.stitch_length_mm);
    }

    #[test]
    fn split_satin_runs_from_edge_to_edge_and_divides_only_long_rows() {
        let satin = settings(FillStitch::SplitSatin);
        // Narrower than the longest stitch: every needle position is on an edge, the edges
        // taking turns.
        let narrow = fill(&[rect(10.0, 10.0, 5.0, 20.0)], &satin).unwrap();
        assert_eq!(narrow.len(), 1);
        assert!(
            narrow[0]
                .iter()
                .all(|p| (p.x - 10.0).abs() < 1e-6 || (p.x - 15.0).abs() < 1e-6)
        );
        assert!(narrow[0].windows(2).all(|pair| pair[0].x != pair[1].x));
        assert!(narrow[0].len() > 40);

        // Wider: the rows are divided, no stitch is too long, and the dividing positions of
        // rows next to each other are apart.
        let wide = fill(&[rect(10.0, 10.0, 30.0, 20.0)], &satin).unwrap();
        assert!(longest(&wide) <= SPLIT_LENGTH_MM + 1e-9);
        let mut crossings: Vec<Vec<f64>> = vec![Vec::new()];
        for point in &wide[0] {
            if (point.x - 10.0).abs() < 1e-6 || (point.x - 40.0).abs() < 1e-6 {
                crossings.push(Vec::new());
            } else if let Some(crossing) = crossings.last_mut() {
                crossing.push(point.x);
            }
        }
        crossings.retain(|crossing| !crossing.is_empty());
        assert!(crossings.len() > 40);
        assert!(closest_between_rows(&crossings) > 1.0);
    }

    #[test]
    fn an_open_fill_leaves_the_fabric_showing_between_its_rows() {
        let shape = [rect(10.0, 10.0, 30.0, 20.0)];
        let open = settings(FillStitch::Open);
        let runs = fill(&shape, &open).unwrap();
        let tatami = fill(&shape, &settings(FillStitch::Tatami)).unwrap();
        assert_eq!(runs.len(), 1);
        assert!(needle_positions(&runs) * 3 < needle_positions(&tatami));
        assert!(longest(&runs) <= open.stitch_length_mm + 1e-9);
        let mut heights: Vec<f64> = runs[0].iter().map(|p| p.y).collect();
        heights.sort_by(f64::total_cmp);
        heights.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        assert!(heights.len() >= 9);
        assert!(
            heights
                .windows(2)
                .all(|pair| pair[1] - pair[0] > 0.9 * open.spacing_mm)
        );
    }

    #[test]
    fn a_hole_is_left_open_and_everything_round_it_is_filled() {
        let ring = [rect(0.0, 0.0, 40.0, 40.0), rect(15.0, 15.0, 10.0, 10.0)];
        for stitch in [FillStitch::Tatami, FillStitch::SplitSatin, FillStitch::Open] {
            let fill_settings = settings(stitch);
            let runs = fill(&ring, &fill_settings).unwrap();
            let in_hole = |p: Point| inside(p, 15.0, 15.0, 10.0, 10.0, -0.01);
            for (a, b) in stitches(&runs) {
                assert!(
                    !in_hole(a) && !in_hole(a.midpoint(b)),
                    "{stitch:?} {a:?} {b:?}"
                );
            }
            // Above, left of, right of and below the hole.
            for probe in [(20.0, 7.0), (7.0, 20.0), (33.0, 20.0), (20.0, 33.0)] {
                assert!(
                    away(&runs, Point::from(probe)) <= fill_settings.spacing_mm,
                    "{stitch:?} {probe:?}"
                );
            }
            // The needle has to leave the fabric to get to the far side of the hole.
            let solid = fill(&ring[..1], &fill_settings).unwrap();
            assert!(runs.len() > solid.len(), "{stitch:?}");
        }
    }

    #[test]
    fn cross_stitch_gives_every_square_inside_both_diagonals() {
        let cross = settings(FillStitch::Cross);
        let size = cross.spacing_mm;
        let centre = Point::new(20.0, 20.0);
        let runs = fill(&[circle(centre, 9.0)], &cross).unwrap();
        let sewn = stitches(&runs);
        let has = |a: Point, b: Point| {
            sewn.iter().any(|(p, q)| {
                (p.distance(a) < 1e-6 && q.distance(b) < 1e-6)
                    || (p.distance(b) < 1e-6 && q.distance(a) < 1e-6)
            })
        };
        let mut crosses = 0;
        for column in 0..20 {
            for row in 0..20 {
                let (x, y) = (f64::from(column) * size, f64::from(row) * size);
                let (rising, falling) = (
                    has(Point::new(x, y + size), Point::new(x + size, y)),
                    has(Point::new(x, y), Point::new(x + size, y + size)),
                );
                let middle = Point::new(x + size / 2.0, y + size / 2.0);
                // Squares whose centre is at the outline may go either way.
                let from_edge = middle.distance(centre) - 9.0;
                if from_edge < -0.1 {
                    assert!(rising && falling, "{column} {row}");
                    crosses += 1;
                } else if from_edge > 0.1 {
                    assert!(!rising && !falling, "{column} {row}");
                }
            }
        }
        assert!(crosses > 40);
        // No stitch is longer than a diagonal, and rows that start near each other are sewn
        // in one go.
        assert!(longest(&runs) <= size * std::f64::consts::SQRT_2 + 1e-9);
        assert!(runs.len() < 9, "{}", runs.len());
        let bigger = FillSettings {
            spacing_mm: 3.0,
            ..cross
        };
        let fewer = fill(&[circle(centre, 9.0)], &bigger).unwrap();
        assert!(needle_positions(&fewer) < needle_positions(&runs));
    }

    #[test]
    fn the_fill_angle_turns_the_rows() {
        let shape = [rect(10.0, 10.0, 20.0, 20.0)];
        let level = settings(FillStitch::Tatami);
        let upright = FillSettings {
            angle_deg: 90.0,
            ..level.clone()
        };
        let slanted = FillSettings {
            angle_deg: 45.0,
            ..level.clone()
        };
        // The long stitches lie along the rows.
        let along = |runs: &[Vec<Point>]| -> Vec<kurbo::Vec2> {
            stitches(runs)
                .iter()
                .map(|(a, b)| *b - *a)
                .filter(|stitch| stitch.hypot() > 1.0)
                .collect()
        };
        let runs = fill(&shape, &level).unwrap();
        assert!(along(&runs).iter().all(|s| s.y.abs() < 1e-6));
        let runs = fill(&shape, &upright).unwrap();
        assert!(along(&runs).iter().all(|s| s.x.abs() < 1e-6));
        let runs = fill(&shape, &slanted).unwrap();
        assert!(
            along(&runs)
                .iter()
                .all(|s| (s.x.abs() - s.y.abs()).abs() < 1e-6)
        );
        assert!(
            runs.iter()
                .flatten()
                .all(|p| inside(*p, 10.0, 10.0, 20.0, 20.0, 1e-6))
        );
    }

    #[test]
    fn areas_too_small_are_left_out_and_bad_input_is_refused() {
        let tatami = settings(FillStitch::Tatami);
        for stitch in FillStitch::ALL {
            assert_eq!(FillStitch::parse(stitch.name()), Some(stitch));
            let runs = fill(&[rect(10.0, 10.0, 0.1, 0.1)], &settings(stitch)).unwrap();
            assert!(runs.is_empty(), "{stitch:?}");
        }
        assert_eq!(FillStitch::parse("zigzag"), None);
        let refused = |change: fn(&mut FillSettings)| {
            let mut bad = settings(FillStitch::Tatami);
            change(&mut bad);
            fill(&[rect(10.0, 10.0, 20.0, 20.0)], &bad).unwrap_err()
        };
        assert!(matches!(
            refused(|s| s.spacing_mm = 0.05),
            PlanError::FillSpacing { .. }
        ));
        assert!(matches!(
            refused(|s| {
                s.stitch = FillStitch::Cross;
                s.spacing_mm = 0.5;
            }),
            PlanError::FillSpacing { .. }
        ));
        assert!(matches!(
            refused(|s| s.angle_deg = f64::NAN),
            PlanError::FillAngle(_)
        ));
        assert!(matches!(
            refused(|s| s.stitch_length_mm = 0.0),
            PlanError::StitchLength(_)
        ));
        let mut broken = rect(10.0, 10.0, 20.0, 20.0);
        broken[1].x = f64::NAN;
        assert_eq!(fill(&[broken], &tatami), Err(PlanError::NotFinite));
        // More rows than a fill may have.
        assert_eq!(
            fill(&[rect(0.0, 0.0, 10.0, 100_000.0)], &tatami),
            Err(PlanError::TooManyPoints)
        );
    }

    #[test]
    fn a_cross_is_sewn_wherever_a_centre_is_inside_however_narrow_the_shape() {
        // 0.2 mm wide, across the centre of the square from 0 to 2 mm.
        let sliver = rect(0.9, 0.0, 0.2, 2.0);
        let crosses = fill(std::slice::from_ref(&sliver), &settings(FillStitch::Cross)).unwrap();
        assert!(needle_positions(&crosses) >= 4, "{crosses:?}");
        // A row of stitches along it would be too short to sew.
        let rows = fill(&[sliver], &settings(FillStitch::Tatami)).unwrap();
        assert!(rows.is_empty(), "{rows:?}");
    }

    #[test]
    fn the_needle_sews_on_where_the_shape_carries_on_and_not_across_a_gap() {
        // Two parts half a millimetre apart: nearer than a row is to the next.
        let parts = [rect(0.0, 0.0, 4.0, 6.0), rect(4.5, 0.0, 4.0, 6.0)];
        for stitch in [FillStitch::Tatami, FillStitch::SplitSatin, FillStitch::Open] {
            let runs = fill(&parts, &settings(stitch)).unwrap();
            assert!(runs.len() >= 2, "{stitch:?}");
            for (from, to) in stitches(&runs) {
                let (left, right) = (from.x.min(to.x), from.x.max(to.x));
                assert!(
                    !(left < 4.2 && right > 4.3),
                    "{stitch:?}: {from:?} to {to:?}"
                );
            }
        }
        // A bar with two legs under it: the needle goes from the bar into a leg without
        // leaving the fabric, so the three sections make fewer than three runs.
        let bar_and_legs = vec![
            Point::new(0.0, 0.0),
            Point::new(30.0, 0.0),
            Point::new(30.0, 20.0),
            Point::new(20.0, 20.0),
            Point::new(20.0, 4.0),
            Point::new(10.0, 4.0),
            Point::new(10.0, 20.0),
            Point::new(0.0, 20.0),
        ];
        let runs = fill(&[bar_and_legs], &settings(FillStitch::Tatami)).unwrap();
        assert!(runs.len() < 3, "{}", runs.len());
        assert!(longest(&runs) <= 2.5 + 1e-6);
    }

    #[test]
    fn shapes_far_too_large_or_far_from_the_origin_come_back_at_once() {
        let mut dense = settings(FillStitch::Tatami);
        dense.spacing_mm = 0.2;
        dense.stitch_length_mm = 0.5;
        // Twenty million stitches: refused before they are laid out.
        assert_eq!(
            fill(&[rect(0.0, 0.0, 2_000.0, 1_000.0)], &dense),
            Err(PlanError::TooManyPoints)
        );
        // Rows a thousand kilometres long.
        assert_eq!(
            fill(
                &[rect(0.0, 0.0, 1e9, 10.0)],
                &settings(FillStitch::SplitSatin)
            ),
            Err(PlanError::TooManyPoints)
        );
        // So far out that half a millimetre no longer moves a coordinate.
        let far = 2f64.powi(53);
        let runs = fill(&[rect(far, 0.0, 4.0, 2.0)], &dense).unwrap();
        assert!(needle_positions(&runs) < 1_000);
    }
}
