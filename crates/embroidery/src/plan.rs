//! Running stitch along a contour: where the needle goes down when a polyline is sewn as a
//! line of stitches.
//!
//! The contour is divided by arc length into stitches no longer than the chosen length.
//! Corners stay needle positions, so a square keeps its corners; the stretch between two
//! corners is divided evenly. A run can start and end with lock stitches: a short step along
//! the contour and back, which keeps the thread from pulling out.
//!
//! Pure geometry in millimetres; the algorithm is our own.

use kurbo::Point;

/// The shortest stitch length that can be asked for, in millimetres.
pub const MIN_STITCH_LENGTH_MM: f64 = 0.5;
/// The longest stitch length that can be asked for, in millimetres.
pub const MAX_STITCH_LENGTH_MM: f64 = 12.0;
/// The stitch length used when none is given, in millimetres.
pub const DEFAULT_STITCH_LENGTH_MM: f64 = 2.5;
/// The most needle positions one contour may produce.
pub const MAX_RUN_POINTS: usize = 500_000;

/// A direction change sharper than this, in degrees, is a corner the needle must hit.
const CORNER_DEG: f64 = 20.0;
/// Points closer together than this, in millimetres, are one point.
const COINCIDENT_MM: f64 = 0.05;
/// Stitches shorter than this, in millimetres, are merged into a neighbour.
const SHORTEST_STITCH_MM: f64 = 0.3;
/// How far a lock stitch steps along the contour, in millimetres.
pub(crate) const LOCK_STEP_MM: f64 = 0.6;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PlanError {
    #[error(
        "stitch length must be between {MIN_STITCH_LENGTH_MM} and {MAX_STITCH_LENGTH_MM} mm (got {0})"
    )]
    StitchLength(f64),
    #[error(
        "a satin band must be between {min} and {max} mm wide (got {0})",
        min = crate::satin::MIN_SATIN_WIDTH_MM,
        max = crate::satin::MAX_SATIN_WIDTH_MM
    )]
    SatinWidth(f64),
    #[error(
        "satin spacing must be between {min} and {max} mm (got {0})",
        min = crate::satin::MIN_SATIN_SPACING_MM,
        max = crate::satin::MAX_SATIN_SPACING_MM
    )]
    SatinSpacing(f64),
    #[error("{what} must be between {min} and {max} mm (got {got})")]
    FillSpacing {
        what: &'static str,
        min: f64,
        max: f64,
        got: f64,
    },
    #[error(
        "fill angle must be between -{max} and {max} degrees (got {0})",
        max = crate::fill::MAX_FILL_ANGLE_DEG
    )]
    FillAngle(f64),
    #[error("a contour point is not a finite number")]
    NotFinite,
    #[error(
        "a contour or a fill needs more than {MAX_RUN_POINTS} stitches; raise the stitch length or the spacing"
    )]
    TooManyPoints,
}

/// How a contour is turned into stitches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunSettings {
    /// The longest stitch, in millimetres.
    pub stitch_length_mm: f64,
    /// Start and end the run with lock stitches.
    pub lock_stitches: bool,
}

impl Default for RunSettings {
    fn default() -> Self {
        Self {
            stitch_length_mm: DEFAULT_STITCH_LENGTH_MM,
            lock_stitches: true,
        }
    }
}

impl RunSettings {
    pub fn validate(&self) -> Result<(), PlanError> {
        let length = self.stitch_length_mm;
        if !length.is_finite() || !(MIN_STITCH_LENGTH_MM..=MAX_STITCH_LENGTH_MM).contains(&length) {
            return Err(PlanError::StitchLength(length));
        }
        Ok(())
    }
}

/// The needle positions for sewing `points` as one run; a `closed` contour ends where it
/// starts. `None` when the contour is too small to sew: shorter than the shortest stitch.
pub fn running_stitch(
    points: &[Point],
    closed: bool,
    settings: &RunSettings,
) -> Result<Option<Vec<Point>>, PlanError> {
    settings.validate()?;
    let contour = clean(points, closed)?;
    let length: f64 = contour
        .windows(2)
        .map(|pair| match pair {
            [from, to] => from.distance(*to),
            _ => 0.0,
        })
        .sum();
    if contour.len() < 2 || length < SHORTEST_STITCH_MM {
        return Ok(None);
    }
    let mut run = divide(&contour, settings.stitch_length_mm)?;
    merge_short(&mut run);
    if run.len() < 2 {
        return Ok(None);
    }
    if settings.lock_stitches {
        run = with_locks(run);
    }
    Ok(Some(run))
}

/// The contour without repeated points; a closed one ends on its first point.
pub(crate) fn clean(points: &[Point], closed: bool) -> Result<Vec<Point>, PlanError> {
    let mut contour: Vec<Point> = Vec::with_capacity(points.len() + 1);
    for point in points {
        if !(point.x.is_finite() && point.y.is_finite()) {
            return Err(PlanError::NotFinite);
        }
        if contour
            .last()
            .is_none_or(|last| last.distance(*point) >= COINCIDENT_MM)
        {
            contour.push(*point);
        }
    }
    if closed && contour.len() >= 2 {
        let first = contour.first().copied();
        // A closing point the path already repeats is replaced by the exact first point.
        if let (Some(first), Some(last)) = (first, contour.last().copied())
            && last.distance(first) < COINCIDENT_MM
        {
            contour.pop();
        }
        if let Some(first) = first
            && contour.len() >= 2
        {
            contour.push(first);
        }
    }
    Ok(contour)
}

/// Needle positions along `contour`: its first point, every corner, its last point, and evenly
/// spaced positions between them no further apart than `stitch_length`. A closed contour
/// arrives ending on its first point, so its start is a needle position like any open end.
fn divide(contour: &[Point], stitch_length: f64) -> Result<Vec<Point>, PlanError> {
    let Some(first) = contour.first().copied() else {
        return Ok(Vec::new());
    };
    let mut run = vec![first];
    // The stretch since the last corner: its points and its length.
    let mut stretch = vec![first];
    let mut stretch_length = 0.0;
    for (index, pair) in contour.windows(2).enumerate() {
        let [from, to] = pair else { continue };
        stretch.push(*to);
        stretch_length += from.distance(*to);
        let is_last = index + 2 == contour.len();
        let next = contour.get(index + 2).copied();
        let corner = match next {
            Some(next) => turn_deg(*from, *to, next) > CORNER_DEG,
            None => true,
        };
        if corner || is_last {
            place(&stretch, stretch_length, stitch_length, &mut run)?;
            stretch.clear();
            stretch.push(*to);
            stretch_length = 0.0;
        }
    }
    Ok(run)
}

/// Adds evenly spaced positions along `stretch` to `run`, ending on its last point. The
/// stretch's first point is already in `run`.
fn place(
    stretch: &[Point],
    length: f64,
    stitch_length: f64,
    run: &mut Vec<Point>,
) -> Result<(), PlanError> {
    let Some(end) = stretch.last().copied() else {
        return Ok(());
    };
    if !length.is_finite() {
        return Err(PlanError::NotFinite);
    }
    // A hair under the exact ratio, so a stretch of exactly n stitch lengths gets n stitches.
    let count = (length / stitch_length - 1e-9).ceil().max(1.0);
    if count > MAX_RUN_POINTS as f64 || run.len() as f64 + count > MAX_RUN_POINTS as f64 {
        return Err(PlanError::TooManyPoints);
    }
    let count = count as usize;
    let spacing = length / count as f64;
    let mut wanted = 1usize;
    let mut walked = 0.0;
    for pair in stretch.windows(2) {
        let [from, to] = pair else { continue };
        let segment = from.distance(*to);
        while wanted < count && spacing * wanted as f64 <= walked + segment {
            let along = if segment > 0.0 {
                ((spacing * wanted as f64 - walked) / segment).clamp(0.0, 1.0)
            } else {
                0.0
            };
            run.push(from.lerp(*to, along));
            wanted += 1;
        }
        walked += segment;
    }
    run.push(end);
    Ok(())
}

/// The change of direction at `at`, in degrees: 0 for straight on, 180 for a reversal.
fn turn_deg(from: Point, at: Point, to: Point) -> f64 {
    let (a, b) = (at - from, to - at);
    let (la, lb) = (a.hypot(), b.hypot());
    if la <= 0.0 || lb <= 0.0 {
        return 0.0;
    }
    (a.dot(b) / (la * lb)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// Drops positions that would make a stitch shorter than [`SHORTEST_STITCH_MM`]. The first
/// and last positions always stay.
fn merge_short(run: &mut Vec<Point>) {
    let Some(last) = run.last().copied() else {
        return;
    };
    let mut kept: Vec<Point> = Vec::with_capacity(run.len());
    for point in run.iter().copied() {
        if kept
            .last()
            .is_none_or(|previous| previous.distance(point) >= SHORTEST_STITCH_MM)
        {
            kept.push(point);
        }
    }
    // The end of the run is a fixed position: when it was dropped, it replaces the position
    // that stood too close before it.
    if kept.last().is_some_and(|end| end.distance(last) > 0.0) {
        if kept.len() > 1 {
            kept.pop();
        }
        kept.push(last);
    }
    *run = kept;
}

/// `run` with a lock stitch at each end: a short step along the first stitch and back before
/// it, and a short step back along the last stitch and forth after it.
pub(crate) fn with_locks(run: Vec<Point>) -> Vec<Point> {
    let (Some(first), Some(second)) = (run.first().copied(), run.get(1).copied()) else {
        return run;
    };
    let (Some(last), Some(before_last)) = (
        run.last().copied(),
        run.len().checked_sub(2).and_then(|i| run.get(i)).copied(),
    ) else {
        return run;
    };
    let mut locked = Vec::with_capacity(run.len() + 4);
    locked.push(first);
    locked.push(lock_point(first, second));
    locked.extend(run.iter().copied());
    locked.push(lock_point(last, before_last));
    locked.push(last);
    locked
}

/// The point a lock stitch steps to: [`LOCK_STEP_MM`] from `end` towards `towards`, or the
/// neighbour itself when the stitch is not much longer than that.
fn lock_point(end: Point, towards: Point) -> Point {
    let length = end.distance(towards);
    if length <= LOCK_STEP_MM * 1.5 {
        towards
    } else {
        end.lerp(towards, LOCK_STEP_MM / length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> RunSettings {
        RunSettings {
            lock_stitches: false,
            ..RunSettings::default()
        }
    }

    fn points(list: &[(f64, f64)]) -> Vec<Point> {
        list.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn longest_stitch(run: &[Point]) -> f64 {
        run.windows(2)
            .map(|w| w[0].distance(w[1]))
            .fold(0.0, f64::max)
    }

    fn shortest_stitch(run: &[Point]) -> f64 {
        run.windows(2)
            .map(|w| w[0].distance(w[1]))
            .fold(f64::INFINITY, f64::min)
    }

    /// The distance from `p` to the nearest point of the polyline `line`.
    fn distance_to(line: &[Point], p: Point) -> f64 {
        line.windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let ab = b - a;
                let t = if ab.hypot2() > 0.0 {
                    ((p - a).dot(ab) / ab.hypot2()).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                a.lerp(b, t).distance(p)
            })
            .fold(f64::INFINITY, f64::min)
    }

    fn circle(radius: f64, steps: usize) -> Vec<Point> {
        (0..steps)
            .map(|i| {
                let angle = std::f64::consts::TAU * i as f64 / steps as f64;
                Point::new(radius * angle.cos(), radius * angle.sin())
            })
            .collect()
    }

    #[test]
    fn a_line_is_divided_into_equal_stitches_no_longer_than_asked() {
        let run = running_stitch(&points(&[(0.0, 0.0), (11.0, 0.0)]), false, &plain())
            .unwrap()
            .unwrap();
        assert_eq!(run.first(), Some(&Point::new(0.0, 0.0)));
        assert_eq!(run.last(), Some(&Point::new(11.0, 0.0)));
        assert!(longest_stitch(&run) <= 2.5 + 1e-9);
        assert!(longest_stitch(&run) - shortest_stitch(&run) < 1e-9);
        // A shorter stitch length means more stitches.
        let fine = running_stitch(
            &points(&[(0.0, 0.0), (11.0, 0.0)]),
            false,
            &RunSettings {
                stitch_length_mm: 1.0,
                lock_stitches: false,
            },
        )
        .unwrap()
        .unwrap();
        assert!(fine.len() > run.len());
        // A length that divides the line exactly gives exactly that many stitches.
        let exact = running_stitch(&points(&[(0.0, 0.0), (10.0, 0.0)]), false, &plain())
            .unwrap()
            .unwrap();
        assert_eq!(exact.len(), 5);
    }

    #[test]
    fn corners_stay_needle_positions() {
        let square = points(&[(0.0, 0.0), (7.0, 0.0), (7.0, 7.0), (0.0, 7.0)]);
        let run = running_stitch(&square, true, &plain()).unwrap().unwrap();
        for corner in &square {
            assert!(
                run.iter().any(|p| p.distance(*corner) < 1e-9),
                "{corner:?} missing from {run:?}"
            );
        }
        assert_eq!(
            run.first(),
            run.last(),
            "a closed contour ends at its start"
        );
        assert!(longest_stitch(&run) <= 2.5 + 1e-9);
    }

    #[test]
    fn a_closing_point_the_path_repeats_makes_no_extra_stitch() {
        let open_list = points(&[(0.0, 0.0), (7.0, 0.0), (7.0, 7.0), (0.0, 7.0)]);
        let repeated = points(&[(0.0, 0.0), (7.0, 0.0), (7.0, 7.0), (0.0, 7.0), (0.0, 0.0)]);
        assert_eq!(
            running_stitch(&open_list, true, &plain()).unwrap(),
            running_stitch(&repeated, true, &plain()).unwrap()
        );
    }

    #[test]
    fn a_smooth_curve_is_spaced_by_arc_length_and_stays_on_the_curve() {
        let outline = circle(20.0, 256);
        let run = running_stitch(&outline, true, &plain()).unwrap().unwrap();
        let mut closed = outline.clone();
        closed.push(outline[0]);
        for p in &run {
            assert!(distance_to(&closed, *p) < 1e-6);
        }
        assert!(longest_stitch(&run) <= 2.5 + 1e-9);
        // Even spacing: no stitch much shorter than the longest.
        assert!(shortest_stitch(&run) > 0.9 * longest_stitch(&run));
        // About circumference / stitch length stitches, not one per flattening step.
        assert!(run.len() < 60, "{}", run.len());
    }

    #[test]
    fn tiny_details_do_not_make_tiny_stitches() {
        // A zigzag of 0.1 mm teeth: every vertex is a corner.
        let teeth: Vec<Point> = (0..200)
            .map(|i| Point::new(i as f64 * 0.1, if i % 2 == 0 { 0.0 } else { 0.1 }))
            .collect();
        let run = running_stitch(&teeth, false, &plain()).unwrap().unwrap();
        assert_eq!(run.first(), teeth.first());
        assert_eq!(run.last(), teeth.last());
        assert!(
            shortest_stitch(&run) >= 0.3 - 1e-9,
            "{}",
            shortest_stitch(&run)
        );
        assert!(run.len() < teeth.len());
    }

    #[test]
    fn lock_stitches_sit_on_the_contour_at_both_ends() {
        let line = points(&[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0)]);
        let bare = running_stitch(&line, false, &plain()).unwrap().unwrap();
        let locked = running_stitch(&line, false, &RunSettings::default())
            .unwrap()
            .unwrap();
        assert_eq!(locked.len(), bare.len() + 4);
        assert_eq!(locked.first(), bare.first());
        assert_eq!(locked.last(), bare.last());
        for p in &locked {
            assert!(distance_to(&line, *p) < 1e-9);
        }
        // The lock steps away from the end and comes back to it.
        assert_eq!(locked[0], locked[2]);
        assert_ne!(locked[0], locked[1]);
        assert!(locked[0].distance(locked[1]) < bare[0].distance(bare[1]));
        let n = locked.len();
        assert_eq!(locked[n - 1], locked[n - 3]);
        assert_ne!(locked[n - 1], locked[n - 2]);
        assert!(longest_stitch(&locked) <= 2.5 + 1e-9);
    }

    #[test]
    fn a_short_run_locks_onto_its_neighbour() {
        let short = points(&[(0.0, 0.0), (0.5, 0.0)]);
        let locked = running_stitch(&short, false, &RunSettings::default())
            .unwrap()
            .unwrap();
        assert!(locked.iter().all(|p| distance_to(&short, *p) < 1e-9));
        assert!(shortest_stitch(&locked) >= 0.3);
    }

    #[test]
    fn contours_too_small_to_sew_are_skipped_and_bad_input_refused() {
        let settings = RunSettings::default();
        assert_eq!(running_stitch(&[], false, &settings), Ok(None));
        assert_eq!(
            running_stitch(&points(&[(1.0, 1.0)]), true, &settings),
            Ok(None)
        );
        assert_eq!(
            running_stitch(&points(&[(1.0, 1.0), (1.01, 1.0)]), false, &settings),
            Ok(None)
        );
        // Shorter than the shortest stitch, with or without lock stitches on top of it.
        for settings in [settings, plain()] {
            assert_eq!(
                running_stitch(&points(&[(1.0, 1.0), (1.2, 1.0)]), false, &settings),
                Ok(None)
            );
        }
        assert_eq!(
            running_stitch(&points(&[(0.0, 0.0), (f64::NAN, 1.0)]), false, &settings),
            Err(PlanError::NotFinite)
        );
        for length in [0.0, 0.49, 12.1, f64::NAN, f64::INFINITY, -1.0] {
            let bad = RunSettings {
                stitch_length_mm: length,
                lock_stitches: true,
            };
            assert!(
                matches!(
                    running_stitch(&points(&[(0.0, 0.0), (5.0, 0.0)]), false, &bad),
                    Err(PlanError::StitchLength(_))
                ),
                "{length}"
            );
        }
        // A contour so long that it would need more stitches than the cap.
        let long = points(&[(0.0, 0.0), (1.0e7, 0.0)]);
        assert_eq!(
            running_stitch(
                &long,
                false,
                &RunSettings {
                    stitch_length_mm: 0.5,
                    lock_stitches: false
                }
            ),
            Err(PlanError::TooManyPoints)
        );
    }
}
