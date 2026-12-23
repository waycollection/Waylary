//! Where a video's bar is. A video takes a moment to go somewhere else, and the bar doesn't wait
//! for it: it's where the finger put it, until the video is there, too.

use std::time::{Duration, Instant};

/// How close the video has to come.
const CLOSE: Duration = Duration::from_millis(700);
/// After this long it won't come any more, and the bar shows where it really is.
const PATIENCE: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Wish(Option<(Duration, Instant)>);

impl Wish {
    pub fn wish(&mut self, to: Duration, now: Instant) {
        self.0 = Some((to, now));
    }

    /// Where the bar should be, with the video at `at`.
    pub fn place(&mut self, at: Duration, now: Instant) -> Duration {
        match self.0 {
            Some((to, since)) if at.abs_diff(to) > CLOSE && now.duration_since(since) < PATIENCE => to,
            // From here on they go together, but never back for a last small step.
            Some((to, since)) if at < to && now.duration_since(since) < PATIENCE => to,
            _ => {
                self.0 = None;
                at
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn the_bar_stays_where_it_was_put_until_the_video_is_there() {
        let (mut wish, start) = (Wish::default(), Instant::now());
        assert_eq!(wish.place(ms(1000), start), ms(1000));
        for (to, before) in [(9000, 1000), (1000, 9000)] {
            wish.wish(ms(to), start);
            // Pictures from before still come.
            assert_eq!(wish.place(ms(before), start), ms(to));
            assert_eq!(wish.place(ms(before + 60), start + ms(300)), ms(to));
            // It lands a bit before that, and plays on.
            assert_eq!(wish.place(ms(to - 200), start + ms(400)), ms(to));
            assert_eq!(wish.place(ms(to + 10), start + ms(600)), ms(to + 10));
            assert_eq!(wish.place(ms(to + 2000), start + ms(2600)), ms(to + 2000));
        }
    }

    #[test]
    fn a_video_that_wont_go_wins_in_the_end() {
        let (mut wish, start) = (Wish::default(), Instant::now());
        wish.wish(ms(9000), start);
        assert_eq!(wish.place(ms(1000), start + ms(3900)), ms(9000));
        assert_eq!(wish.place(ms(1000), start + ms(4100)), ms(1000));
    }
}
