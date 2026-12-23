//! Turning a video's pictures. Phones film upright by lying on their side, and only note it down.

use std::sync::Arc;

/// Buffers for turned pictures, used again and again: new ones of that size cost a phone more than
/// the turning.
#[derive(Default)]
pub struct Turner {
    buffers: Vec<Arc<[u8]>>,
}

impl Turner {
    /// A picture of four bytes a pixel, turned to the right by a quarter, a half or three quarters.
    pub fn turn(&mut self, (width, height): (usize, usize), from: &[u8], degrees: u16) -> (usize, usize, Arc<[u8]>) {
        let length = width * height * 4;
        let at = self.buffers.iter().position(|buffer| buffer.len() == length && Arc::strong_count(buffer) == 1);
        // Other sizes are from before.
        self.buffers.retain(|buffer| buffer.len() == length);
        let mut buffer = match at {
            Some(_) => {
                let at = self.buffers.iter().position(|buffer| Arc::strong_count(buffer) == 1).expect("it was there before");
                self.buffers.swap_remove(at)
            }
            None => Arc::from(vec![0; length]),
        };
        let to = Arc::get_mut(&mut buffer).expect("nobody else has it").as_chunks_mut::<4>().0;
        let from = &from.as_chunks::<4>().0[..width * height];
        let shape = if degrees % 180 == 0 { (width, height) } else { (height, width) };
        if degrees == 180 {
            to.iter_mut().zip(from.iter().rev()).for_each(|(to, from)| *to = *from);
        } else {
            // In small squares, so that what's read stays close by.
            const SQUARE: usize = 16;
            for top in (0..height).step_by(SQUARE) {
                for left in (0..width).step_by(SQUARE) {
                    for y in top..(top + SQUARE).min(height) {
                        for x in left..(left + SQUARE).min(width) {
                            let (column, row) = if degrees == 90 { (height - 1 - y, x) } else { (y, width - 1 - x) };
                            to[row * height + column] = from[y * width + x];
                        }
                    }
                }
            }
        }
        self.buffers.push(buffer.clone());
        (shape.0, shape.1, buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(degrees: u16) -> (usize, usize, Vec<u8>) {
        // 1 2 3
        // 4 5 6
        let from: Vec<u8> = (1..=6).flat_map(|n| [n; 4]).collect();
        let (width, height, to) = Turner::default().turn((3, 2), &from, degrees);
        (width, height, to.iter().step_by(4).copied().collect())
    }

    #[test]
    fn it_turns_to_the_right() {
        assert_eq!(turned(90), (2, 3, vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(turned(180), (3, 2, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(turned(270), (2, 3, vec![3, 6, 2, 5, 1, 4]));
    }

    #[test]
    fn four_quarters_are_none_and_buffers_are_used_again() {
        let (width, height) = (50, 37);
        let first: Vec<u8> = (0..width * height * 4).map(|n| (n * 7 % 251) as u8).collect();
        let mut turner = Turner::default();
        let mut picture = (width, height, Arc::from(first.clone()));
        for _ in 0..4 {
            picture = turner.turn((picture.0, picture.1), &picture.2, 90);
        }
        assert_eq!((picture.0, picture.1, &*picture.2), (width, height, &*first));
        assert!(turner.buffers.len() <= 2, "{}", turner.buffers.len());
    }
}
