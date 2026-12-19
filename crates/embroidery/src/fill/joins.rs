//! A stitch between adjacent rows can cross a gap narrower than the row spacing.
//! Test the whole segment against the same even-odd contours as the scan.

use super::{MAX_RUN_POINTS, PlanError, Point, Rows};

pub(super) struct Joins {
    /// Non-horizontal edges in each strip between two rows, ordered top to bottom per edge.
    strips: Vec<Vec<(Point, Point)>>,
    remaining: usize,
    events: Vec<(f64, u8)>,
}

impl Joins {
    pub(super) fn new(rows: &Rows, polygons: &[Vec<Point>]) -> Result<Self, PlanError> {
        let mut strips = vec![Vec::new(); rows.spans.len().saturating_sub(1)];
        // Bound both the index and the work for strips with many disjoint spans.
        let mut capacity = MAX_RUN_POINTS * 2;
        for polygon in polygons {
            for (&a, &b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                if a.y == b.y {
                    continue;
                }
                let (a, b) = if a.y < b.y { (a, b) } else { (b, a) };
                let index = |y: f64| y / rows.spacing - 0.5 - rows.first as f64;
                let first = index(a.y).floor() as usize;
                let end = (index(b.y).ceil() as usize).min(strips.len());
                if let Some(covered) = strips.get_mut(first..end) {
                    capacity = capacity
                        .checked_sub(covered.len())
                        .ok_or(PlanError::TooManyPoints)?;
                    for strip in covered {
                        strip.push((a, b));
                    }
                }
            }
        }
        Ok(Self {
            strips,
            remaining: MAX_RUN_POINTS * 32,
            events: Vec::new(),
        })
    }

    pub(super) fn inside(&mut self, row: usize, from: Point, to: Point) -> Result<bool, PlanError> {
        let Some(edges) = self.strips.get(row) else {
            return Ok(false);
        };
        self.remaining = self
            .remaining
            .checked_sub(edges.len())
            .ok_or(PlanError::TooManyPoints)?;
        let (top, bottom) = if from.y < to.y {
            (from, to)
        } else {
            (to, from)
        };
        self.events.clear();
        // Sweep a horizontal ray from the proposed stitch to the right. The
        // parity changes at edge ends. An edge crossing the stitch cuts a
        // hole in the run. An edge coincident with it is itself sewable.
        const RIGHT: u8 = 1;
        const BOUNDARY: u8 = 2;
        const EPS: f64 = 1e-9;
        for &(a, b) in edges {
            let lo = top.y.max(a.y);
            let hi = bottom.y.min(b.y);
            if hi <= lo {
                continue;
            }
            let x = |p: Point, q: Point, y| p.x + (y - p.y) / (q.y - p.y) * (q.x - p.x);
            let offset = |y| x(a, b, y) - x(top, bottom, y);
            let (d0, d1): (f64, f64) = (offset(lo), offset(hi));
            if !(d0.is_finite() && d1.is_finite()) {
                return Err(PlanError::NotFinite);
            }
            if d0.min(d1) < -EPS {
                if d0.max(d1) > EPS {
                    return Ok(false);
                }
                continue;
            }
            let mask = if d0.max(d1) > EPS { RIGHT } else { BOUNDARY };
            self.events.extend([(lo, mask), (hi, mask)]);
        }
        self.events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut last = top.y;
        let mut parity = 0;
        for &(y, mask) in &self.events {
            if y > last && parity == 0 {
                return Ok(false);
            }
            parity ^= mask;
            last = y;
        }
        Ok(last == bottom.y)
    }
}
