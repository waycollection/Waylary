//! The pictures that are on the screen, opened on threads of their own and let go of again.

use crate::android::{Item, Kind, Phone, Pixels};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{App, RenderImage, Window};
use image::{Frame, RgbaImage};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Condvar, Mutex},
    time::Instant,
};

pub type Which = (i64, Kind);

/// A picture that should be there.
#[derive(Clone, Copy)]
pub struct Want {
    which: Which,
    is_video: bool,
    shape: (f32, f32),
}

#[derive(Default)]
struct Queue {
    /// The most wanted last.
    wanted: Vec<Want>,
    /// Being opened now.
    busy: HashSet<Which>,
}

struct Shown {
    /// None if it can't be opened.
    image: Option<Arc<RenderImage>>,
    /// Since when it's on the graphics chip. None if it isn't yet: it goes there when it's drawn
    /// for the first time.
    since: Option<Instant>,
    used: u64,
}

pub struct Pictures {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    shown: HashMap<Which, Shown>,
    /// How much can still go to the graphics chip in this frame.
    left: usize,
    /// Whether something had to wait for the next one.
    waits: bool,
    /// Whether whole pictures wait, since something large moves.
    holds: bool,
    frame: u64,
}

/// How many threads open pictures. More would leave none for drawing.
const THREADS: usize = 4;
/// How many bytes go to the graphics chip in one frame, unless one alone has more: that takes time
/// from the frame.
const EACH_FRAME: usize = 1_150_000;
/// How many are kept for scrolling back.
const KEPT: usize = 260;

impl Pictures {
    /// Also gives where opened pictures come from: they go to [`Self::opened`].
    pub fn new(phone: &Phone) -> (Self, UnboundedReceiver<(Which, Option<Pixels>)>) {
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (gives, opened) = unbounded();
        for _ in 0..THREADS {
            let (phone, queue, gives) = (phone.clone(), queue.clone(), gives.clone());
            std::thread::Builder::new().name("pictures".into()).spawn(move || open_all(&phone, &queue, &gives)).expect("threads can be started");
        }
        (Self { queue, shown: HashMap::new(), left: 0, waits: false, holds: false, frame: 0 }, opened)
    }

    pub fn opened(&mut self, which: Which, pixels: Option<Pixels>) {
        let image = pixels.and_then(|pixels| RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)).map(|pixels| Arc::new(RenderImage::new(vec![Frame::new(pixels)])));
        self.shown.insert(which, Shown { image, since: None, used: self.frame });
    }

    /// A picture, if it's there, and since when.
    pub fn get(&mut self, which: Which) -> Option<(Arc<RenderImage>, Instant)> {
        let shown = self.shown.get_mut(&which)?;
        shown.used = self.frame;
        let image = shown.image.clone()?;
        if let Some(since) = shown.since {
            return Some((image, since));
        }
        // Counted when it's drawn, not when it's opened: after a fast fling many are open that were
        // never seen, and going back all of them would go to the chip in one frame.
        let size = image.size(0);
        let bytes = size.width.0 as usize * size.height.0 as usize * 4;
        if self.holds && matches!(which.1, Kind::Whole(..)) || self.left < EACH_FRAME && bytes > self.left {
            self.waits = true;
            return None;
        }
        self.left = self.left.saturating_sub(bytes);
        let now = Instant::now();
        shown.since = Some(now);
        Some((image, now))
    }

    /// Begins a frame. Whole pictures wait while something large moves: until then the library's
    /// own do.
    pub fn begin(&mut self, moves: bool) {
        self.frame += 1;
        (self.left, self.waits, self.holds) = (EACH_FRAME, false, moves);
    }

    /// Ends a frame: these are wanted, the most important first, and no others. Lets go of what
    /// wasn't used for the longest time. Gives whether some wait for the next frame.
    pub fn end(&mut self, wanted: Vec<Want>, window: &mut Window, cx: &mut App) -> bool {
        let (queue, woken) = &*self.queue;
        let mut queue = queue.lock().unwrap();
        let has = |which: &Which| self.shown.contains_key(which);
        let busy = &queue.busy;
        let missing: Vec<_> = wanted.into_iter().filter(|want| !has(&want.which) && !busy.contains(&want.which)).rev().collect();
        let is_any = !missing.is_empty();
        queue.wanted = missing;
        drop(queue);
        if is_any {
            woken.notify_all();
        }
        let too_many = self.shown.len().saturating_sub(KEPT);
        if too_many > 0 {
            let mut old: Vec<_> = self.shown.iter().filter(|(_, shown)| shown.used + 2 < self.frame).map(|(which, shown)| (shown.used, *which)).collect();
            old.sort_unstable_by_key(|(used, _)| *used);
            for (_, which) in old.into_iter().take(too_many) {
                if let Some(Shown { image: Some(image), .. }) = self.shown.remove(&which) {
                    cx.drop_image(image, Some(window));
                }
            }
        }
        self.waits
    }

    pub fn want(item: &Item, kind: Kind) -> Want {
        Want { which: (item.id, kind), is_video: item.plays.is_some(), shape: (item.width, item.height) }
    }
}

fn open_all(phone: &Phone, (queue, woken): &(Mutex<Queue>, Condvar), gives: &UnboundedSender<(Which, Option<Pixels>)>) {
    let (mut count, mut took) = (0, std::time::Duration::ZERO);
    loop {
        let Want { which, is_video, shape } = {
            let mut queue = queue.lock().unwrap();
            loop {
                if let Some(next) = queue.wanted.pop() {
                    queue.busy.insert(next.which);
                    break next;
                }
                queue = woken.wait(queue).unwrap();
            }
        };
        let began = Instant::now();
        let pixels = phone.picture(which.0, is_video, shape, which.1);
        (count, took) = (count + 1, took + began.elapsed());
        if count == 25 {
            log::debug!("pictures: {:.1} ms to open one", took.as_secs_f32() * 1000. / count as f32);
            (count, took) = (0, std::time::Duration::ZERO);
        }
        if gives.unbounded_send((which, pixels)).is_err() {
            return;
        }
        queue.lock().unwrap().busy.remove(&which);
    }
}
