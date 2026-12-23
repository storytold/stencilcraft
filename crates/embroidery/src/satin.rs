//! Satin stitch along a line: where the needle goes down when a polyline is sewn as a band of
//! side-to-side stitches as wide as the line is drawn.
//!
//! The line is the band's centre. The needle alternates between the band's two edges while
//! advancing along the centre by the chosen spacing, so the thread lies across the line. The
//! direction across is taken from the line's course a little before and after each position:
//! round a curve or a corner the stitches fan out instead of jumping from one direction to the
//! next.
//!
//! On the inside of a tight bend or a corner the stitches crowd together; there every other
//! one stops short of the edge, so the needle does not keep hitting one spot.
//!
//! Pure geometry in millimetres; the algorithm is our own. It sews no underlay, and a corner
//! comes out rounded on its outside.

use kurbo::{Point, Vec2};

use crate::plan::{self, MAX_RUN_POINTS, PlanError};

/// The narrowest line sewn as satin, in millimetres. A thinner line is a running stitch.
pub const MIN_SATIN_WIDTH_MM: f64 = 1.0;
/// The widest satin band, in millimetres. Our own cautious limit: a longer stitch lies loose on
/// the fabric.
pub const MAX_SATIN_WIDTH_MM: f64 = 10.0;
/// The closest satin stitches can be asked for, in millimetres along the line.
pub const MIN_SATIN_SPACING_MM: f64 = 0.2;
/// The furthest apart satin stitches can be asked for, in millimetres along the line.
pub const MAX_SATIN_SPACING_MM: f64 = 5.0;
/// The satin spacing used when none is given, in millimetres along the line.
pub const DEFAULT_SATIN_SPACING_MM: f64 = 0.4;

/// A line shorter than this, in millimetres, is too small to sew.
const SHORTEST_LINE_MM: f64 = 0.3;
/// Needle positions on one edge are crowded when they are closer together than this share of
/// their distance on a straight line.
const CROWDED: f64 = 0.5;
/// How far across its half of the band a shortened stitch reaches.
const SHORTENED: f64 = 0.6;
/// Directions shorter than this, in millimetres, are no direction.
const NO_DIRECTION_MM: f64 = 1e-9;

/// How a line is turned into a satin band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SatinSettings {
    /// The band's width, in millimetres.
    pub width_mm: f64,
    /// How far the band advances along the line with each stitch, in millimetres.
    pub spacing_mm: f64,
    /// Start and end the band with lock stitches on its centre, where the band covers them.
    pub lock_stitches: bool,
}

impl SatinSettings {
    pub fn validate(&self) -> Result<(), PlanError> {
        let width = self.width_mm;
        if !width.is_finite() || !(MIN_SATIN_WIDTH_MM..=MAX_SATIN_WIDTH_MM).contains(&width) {
            return Err(PlanError::SatinWidth(width));
        }
        validate_spacing(self.spacing_mm)
    }
}

/// Whether `spacing` can be asked for.
pub fn validate_spacing(spacing: f64) -> Result<(), PlanError> {
    if !spacing.is_finite() || !(MIN_SATIN_SPACING_MM..=MAX_SATIN_SPACING_MM).contains(&spacing) {
        return Err(PlanError::SatinSpacing(spacing));
    }
    Ok(())
}

/// The needle positions for sewing `points` as one satin band; a `closed` line ends where it
/// starts. `None` when the line is too small to sew.
pub fn satin_column(
    points: &[Point],
    closed: bool,
    settings: &SatinSettings,
) -> Result<Option<Vec<Point>>, PlanError> {
    settings.validate()?;
    let Some(line) = Centreline::new(plan::clean(points, closed)?, closed) else {
        return Ok(None);
    };
    let half = settings.width_mm / 2.0;
    // Whole stitches that divide the line evenly and advance by no more than the spacing. A
    // closed band needs an even number, so that its last stitch lands on its first needle
    // position.
    let stitches = (line.length / settings.spacing_mm - 1e-9).ceil().max(1.0);
    // The band has a position more than it has stitches, one more again when a closed band
    // is made even, and six for its lock stitches.
    if stitches + 8.0 > MAX_RUN_POINTS as f64 {
        return Err(PlanError::TooManyPoints);
    }
    let mut stitches = stitches as usize;
    if closed {
        stitches = (stitches + stitches % 2).max(2);
    }
    let step = line.length / stitches as f64;
    // The stretch of line a direction is taken from: wide enough to turn the stitches
    // gradually round a corner, short enough to follow the line.
    let reach = half.min(line.length / 4.0);

    let lock = settings
        .lock_stitches
        .then(|| plan::LOCK_STEP_MM.min(line.length / 2.0));
    let mut band = Vec::with_capacity(stitches + 7);
    if let Some(lock) = lock {
        band.extend([line.point(0.0), line.point(lock), line.point(0.0)]);
    }
    let mut across = None;
    let (mut left, mut right) = (Edge::default(), Edge::default());
    // The band's first needle position, where a closed band ends.
    let mut first: Option<Point> = None;
    for index in 0..=stitches {
        let along = index as f64 * step;
        // Where the line doubles back on itself there is no direction; the last one stands.
        across = line.across(along, reach).or(across);
        let Some(across) = across else {
            continue;
        };
        let (side, edge) = if index.is_multiple_of(2) {
            (half, &mut left)
        } else {
            (-half, &mut right)
        };
        let centre = line.point(along);
        let position = match first {
            // Back at the start the needle goes down where it first did, crowded or not.
            Some(first) if closed && index == stitches => first,
            _ => {
                // On a straight line an edge gets a needle position every second stitch.
                let reach_across = edge.next(centre + across * side, 2.0 * step * CROWDED);
                centre + across * side * reach_across
            }
        };
        first = first.or(Some(position));
        band.push(position);
    }
    if band.len() < 2 {
        return Ok(None);
    }
    if let Some(lock) = lock {
        let end = if closed { 0.0 } else { line.length };
        let back = if closed { lock } else { line.length - lock };
        band.extend([line.point(end), line.point(back), line.point(end)]);
    }
    Ok(Some(band))
}

/// One edge of the band: where its last needle position would lie, and whether that stitch
/// was shortened.
#[derive(Default)]
struct Edge {
    last: Option<Point>,
    shortened: bool,
}

impl Edge {
    /// How far towards `position` on this edge the next stitch reaches: all the way, or short
    /// of it when the edge's positions lie closer together than `crowded` and the stitch
    /// before was a full one.
    fn next(&mut self, position: Point, crowded: f64) -> f64 {
        let is_crowded = self
            .last
            .is_some_and(|last| last.distance(position) < crowded);
        self.last = Some(position);
        self.shortened = is_crowded && !self.shortened;
        if self.shortened { SHORTENED } else { 1.0 }
    }
}

/// A polyline measured by the distance along it.
struct Centreline {
    points: Vec<Point>,
    /// The distance along the line to each point.
    at: Vec<f64>,
    length: f64,
    closed: bool,
}

impl Centreline {
    /// `None` when the line is too short to sew.
    fn new(points: Vec<Point>, closed: bool) -> Option<Self> {
        let mut at = Vec::with_capacity(points.len());
        let mut length = 0.0;
        let mut previous = points.first().copied()?;
        for point in &points {
            length += previous.distance(*point);
            at.push(length);
            previous = *point;
        }
        (points.len() >= 2 && length >= SHORTEST_LINE_MM).then_some(Self {
            points,
            at,
            length,
            closed,
        })
    }

    /// The point `along` millimetres from the start. Past an end, a closed line carries on
    /// round and an open one stays at the end.
    fn point(&self, along: f64) -> Point {
        let along = if self.closed {
            along.rem_euclid(self.length)
        } else {
            along.clamp(0.0, self.length)
        };
        // The first point further along, and the one before it.
        let after = self
            .at
            .partition_point(|distance| *distance <= along)
            .clamp(1, self.points.len().saturating_sub(1));
        let (Some(from), Some(to), Some(start), Some(end)) = (
            self.points.get(after - 1),
            self.points.get(after),
            self.at.get(after - 1),
            self.at.get(after),
        ) else {
            return self.points.first().copied().unwrap_or_default();
        };
        if end - start <= 0.0 {
            return *to;
        }
        from.lerp(*to, ((along - start) / (end - start)).clamp(0.0, 1.0))
    }

    /// The unit direction across the line at `along`, from the line's course `reach` before
    /// and after. `None` where the line has no direction there.
    fn across(&self, along: f64, reach: f64) -> Option<Vec2> {
        let course = self.point(along + reach) - self.point(along - reach);
        let length = course.hypot();
        (length > NO_DIRECTION_MM).then(|| Vec2::new(-course.y, course.x) / length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(width_mm: f64) -> SatinSettings {
        SatinSettings {
            width_mm,
            spacing_mm: DEFAULT_SATIN_SPACING_MM,
            lock_stitches: false,
        }
    }

    fn points(list: &[(f64, f64)]) -> Vec<Point> {
        list.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn circle(radius: f64, steps: usize) -> Vec<Point> {
        (0..steps)
            .map(|i| {
                let angle = std::f64::consts::TAU * i as f64 / steps as f64;
                Point::new(radius * angle.cos(), radius * angle.sin())
            })
            .collect()
    }

    /// The distance from `p` to the polyline `line`.
    fn distance_to(line: &[Point], p: Point) -> f64 {
        line.windows(2)
            .map(|pair| {
                let (a, b) = (pair[0], pair[1]);
                let along = ((p - a).dot(b - a) / (b - a).hypot2()).clamp(0.0, 1.0);
                p.distance(a.lerp(b, along))
            })
            .fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn a_straight_line_becomes_a_band_of_its_width_sewn_side_to_side() {
        let line = points(&[(0.0, 0.0), (40.0, 0.0)]);
        let band = satin_column(&line, false, &settings(4.0)).unwrap().unwrap();
        // Every needle position is on an edge of the band, and they alternate.
        for pair in band.windows(2) {
            assert!((pair[0].y.abs() - 2.0).abs() < 1e-9, "{:?}", pair[0]);
            assert!(pair[0].y * pair[1].y < 0.0, "{pair:?} are on one side");
            // The band advances, by no more than the spacing.
            let advance = pair[1].x - pair[0].x;
            assert!(advance > 0.0 && advance <= DEFAULT_SATIN_SPACING_MM + 1e-9);
        }
        // The band covers the line from end to end.
        assert!(band.first().unwrap().x.abs() < 1e-9);
        assert!((band.last().unwrap().x - 40.0).abs() < 1e-9);
    }

    #[test]
    fn a_wider_line_makes_a_wider_band_and_closer_spacing_more_stitches() {
        let line = points(&[(0.0, 0.0), (0.0, 30.0)]);
        let reach = |band: &[Point]| band.iter().map(|p| p.x.abs()).fold(0.0, f64::max);
        let narrow = satin_column(&line, false, &settings(2.0)).unwrap().unwrap();
        let wide = satin_column(&line, false, &settings(6.0)).unwrap().unwrap();
        assert!(reach(&wide) > reach(&narrow));
        let dense = satin_column(
            &line,
            false,
            &SatinSettings {
                spacing_mm: 0.2,
                ..settings(2.0)
            },
        )
        .unwrap()
        .unwrap();
        assert!(dense.len() > narrow.len());
    }

    #[test]
    fn a_closed_curve_is_followed_all_the_way_round_and_ends_where_it_starts() {
        let radius = 20.0;
        let ring = circle(radius, 180);
        let band = satin_column(&ring, true, &settings(3.0)).unwrap().unwrap();
        let mut inside = 0;
        for point in &band {
            // On a curve the stitches stay across the line: each end is half the width from
            // the circle, inside or outside it.
            let from_centre = point.to_vec2().hypot();
            assert!(
                ((from_centre - radius).abs() - 1.5).abs() < 0.05,
                "{point:?}"
            );
            inside += usize::from(from_centre < radius);
        }
        assert!(inside * 2 >= band.len() - 1 && inside * 2 <= band.len() + 1);
        assert!(band.first().unwrap().distance(*band.last().unwrap()) < 1e-6);
        // The stitches reach every part of the ring.
        for target in &ring {
            assert!(band.iter().any(|p| p.distance(*target) < 2.0), "{target:?}");
        }
        // A shape smaller than its band, where every stitch crowds the one before, closes too.
        let square = points(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        let mut wide_apart = settings(2.5);
        wide_apart.spacing_mm = 2.0;
        let band = satin_column(&square, true, &wide_apart).unwrap().unwrap();
        assert!(band.first().unwrap().distance(*band.last().unwrap()) < 1e-6);
    }

    #[test]
    fn stitches_turn_gradually_round_a_corner_and_stay_within_the_band() {
        let corner = points(&[(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)]);
        let band = satin_column(&corner, false, &settings(4.0))
            .unwrap()
            .unwrap();
        let mut turned = 0;
        for pair in band.windows(2) {
            assert!(distance_to(&corner, pair[0]) <= 2.0 + 1e-6, "{:?}", pair[0]);
            let stitch = pair[1] - pair[0];
            // A stitch that is neither across the first leg nor across the second.
            turned += usize::from(stitch.x.abs() > 1.0 && stitch.y.abs() > 1.0);
        }
        assert!(
            turned > 2,
            "{turned} stitches lie between the two directions"
        );
    }

    #[test]
    fn stitches_crowded_inside_a_corner_stop_short_of_the_edge() {
        // The closest two successive needle positions on one edge come to each other. Two
        // stitches apart is the next position on the same edge.
        let closest = |line: &[Point], closed: bool, width: f64| -> f64 {
            let band = satin_column(line, closed, &settings(width))
                .unwrap()
                .unwrap();
            band.windows(3)
                .map(|three| three[0].distance(three[2]))
                .fold(f64::INFINITY, f64::min)
        };
        // Inside a right-angled corner the edge is far shorter than the line, so its needle
        // positions would nearly fall on one spot; every other stitch stopping short keeps
        // them apart.
        let corner = points(&[(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)]);
        assert!(closest(&corner, false, 6.0) > DEFAULT_SATIN_SPACING_MM * 0.75);
        // A gentle curve needs no short stitches: every one reaches its edge.
        let ring = circle(20.0, 180);
        let band = satin_column(&ring, true, &settings(3.0)).unwrap().unwrap();
        assert!(
            band.iter()
                .all(|p| ((p.to_vec2().hypot() - 20.0).abs() - 1.5).abs() < 0.05)
        );
        assert!(closest(&ring, true, 3.0) > DEFAULT_SATIN_SPACING_MM * 0.75);
    }

    #[test]
    fn lock_stitches_sit_on_the_line_under_the_band() {
        let line = points(&[(0.0, 0.0), (30.0, 0.0)]);
        let locked = satin_column(
            &line,
            false,
            &SatinSettings {
                lock_stitches: true,
                ..settings(4.0)
            },
        )
        .unwrap()
        .unwrap();
        let plain = satin_column(&line, false, &settings(4.0)).unwrap().unwrap();
        assert!(locked.len() > plain.len());
        for end in [&locked[..3], &locked[locked.len() - 3..]] {
            assert!(end.iter().all(|p| p.y.abs() < 1e-9), "{end:?}");
            assert_eq!(end[0], end[2]);
            assert_ne!(end[0], end[1]);
        }
        assert_eq!(locked[0], line[0]);
        assert_eq!(locked[locked.len() - 1], line[1]);
    }

    #[test]
    fn lines_too_small_are_skipped_and_bad_input_refused() {
        let ok = settings(3.0);
        assert_eq!(satin_column(&[], false, &ok), Ok(None));
        assert_eq!(
            satin_column(&points(&[(0.0, 0.0), (0.1, 0.0)]), false, &ok),
            Ok(None)
        );
        assert_eq!(
            satin_column(&points(&[(0.0, 0.0), (f64::NAN, 0.0)]), false, &ok),
            Err(PlanError::NotFinite)
        );
        let line = points(&[(0.0, 0.0), (10.0, 0.0)]);
        for width in [0.5, 10.5, f64::NAN] {
            let result = satin_column(&line, false, &settings(width));
            assert!(
                matches!(result, Err(PlanError::SatinWidth(_))),
                "{result:?}"
            );
        }
        for spacing_mm in [0.1, 6.0, f64::INFINITY] {
            let result = satin_column(
                &line,
                false,
                &SatinSettings {
                    spacing_mm,
                    ..settings(3.0)
                },
            );
            assert!(
                matches!(result, Err(PlanError::SatinSpacing(_))),
                "{result:?}"
            );
        }
        // A line that doubles back on itself everywhere still comes out finite.
        let spike = points(&[(0.0, 0.0), (5.0, 0.0), (0.0, 0.0)]);
        let band = satin_column(&spike, false, &ok)
            .unwrap()
            .unwrap_or_default();
        assert!(band.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }
}
