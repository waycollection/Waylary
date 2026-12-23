//! Where each photo is in the library.

use crate::motion::Rect;

pub const COLUMNS: usize = 3;
const BETWEEN: f32 = 2.;
/// Above the first day, under the title, and above the others.
pub const FIRST: f32 = 104.;
const HEADING: f32 = 52.;
/// Under the last one: the glass bar floats there.
const LAST: f32 = 120.;

#[derive(Debug, Default)]
pub struct Section {
    pub day: usize,
    pub top: f32,
    pub bottom: f32,
    /// Which of the places are its own.
    pub places: std::ops::Range<usize>,
}

#[derive(Debug, Default)]
pub struct Layout {
    pub sections: Vec<Section>,
    pub places: Vec<Rect>,
    pub height: f32,
}

impl Layout {
    /// `days` has the day of each photo, in order. The first photo of a day with enough others is
    /// four times as large. `first` is how much is free above them all.
    pub fn new(days: &[usize], width: f32, first: f32) -> Self {
        let cell = (width - BETWEEN * (COLUMNS - 1) as f32) / COLUMNS as f32;
        let step = cell + BETWEEN;
        let mut layout = Self { places: Vec::with_capacity(days.len()), ..Self::default() };
        let mut top = 0.;
        let mut start = 0;
        while start < days.len() {
            let day = days[start];
            let end = start + days[start..].iter().take_while(|other| **other == day).count();
            let below = top + if start == 0 { first } else { HEADING };
            let count = end - start;
            let has_large = count >= 5;
            for at in 0..count {
                let rect = |column: usize, row: usize, size: f32| Rect::new(column as f32 * step, below + row as f32 * step, size, size);
                layout.places.push(match (has_large, at) {
                    (true, 0) => rect(0, 0, cell * 2. + BETWEEN),
                    (true, 1 | 2) => rect(2, at - 1, cell),
                    (true, at) => rect((at - 3) % COLUMNS, (at - 3) / COLUMNS + 2, cell),
                    (false, at) => rect(at % COLUMNS, at / COLUMNS, cell),
                });
            }
            let rows = if has_large { 2 + (count - 3).div_ceil(COLUMNS) } else { count.div_ceil(COLUMNS) };
            let bottom = below + rows as f32 * step;
            layout.sections.push(Section { day, top, bottom, places: start..end });
            (top, start) = (bottom, end);
        }
        layout.height = top + LAST;
        layout
    }

    /// The photos between two heights, and the days that are there.
    pub fn between(&self, top: f32, bottom: f32) -> (Vec<usize>, &[Section]) {
        let first = self.sections.partition_point(|section| section.bottom < top);
        let last = self.sections.partition_point(|section| section.top <= bottom);
        let sections = &self.sections[first..last.max(first)];
        let places = sections.iter().flat_map(|section| {
            // Photos of a day only ever go down, so what's far above or below is skipped fast.
            let own = &self.places[section.places.clone()];
            let from = own.partition_point(|place| place.y + place.h * 2.1 < top);
            let to = own.partition_point(|place| place.y <= bottom);
            (from..to.max(from)).map(|at| section.places.start + at)
        });
        (places.collect(), sections)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days() -> Vec<usize> {
        [1, 2, 5, 9, 40, 3, 700, 4].iter().enumerate().flat_map(|(day, count)| std::iter::repeat_n(day, *count)).collect()
    }

    #[test]
    fn nothing_overlaps_or_sticks_out() {
        let layout = Layout::new(&days(), 392., FIRST);
        assert_eq!(layout.places.len(), days().len());
        for (at, one) in layout.places.iter().enumerate() {
            assert!(one.x >= 0. && one.x + one.w <= 392.01 && one.y + one.h < layout.height);
            for other in &layout.places[at + 1..layout.places.len().min(at + 9)] {
                let apart = one.x + one.w <= other.x + 0.01 || other.x + other.w <= one.x + 0.01 || one.y + one.h <= other.y + 0.01 || other.y + other.h <= one.y + 0.01;
                assert!(apart, "{one:?} {other:?}");
            }
        }
    }

    #[test]
    fn everything_on_the_screen_is_found() {
        let layout = Layout::new(&days(), 392., FIRST);
        let mut top = 0.;
        while top < layout.height {
            let (found, _) = layout.between(top, top + 850.);
            let seen: Vec<_> = (0..layout.places.len()).filter(|at| layout.places[*at].y + layout.places[*at].h > top && layout.places[*at].y < top + 850.).collect();
            assert!(seen.iter().all(|at| found.contains(at)), "at {top}");
            assert!(found.len() < seen.len() + 14, "at {top}: {} for {}", found.len(), seen.len());
            top += 97.;
        }
        assert!(layout.between(0., 100.).1.len() == 1 && Layout::new(&[], 392., FIRST).between(0., 800.).0.is_empty());
    }
}
