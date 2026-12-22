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
    since: Instant,
    used: u64,
}

pub struct Pictures {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    shown: HashMap<Which, Shown>,
    /// Opened, but not on the graphics chip yet.
    ready: Vec<(Which, Option<Pixels>)>,
    frame: u64,
}

/// How many threads open pictures. More would leave none for drawing.
const THREADS: usize = 4;
/// How many bytes go to the graphics chip in one frame, unless one alone has more: that takes time
/// from the frame.
const EACH_FRAME: usize = 850_000;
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
        (Self { queue, shown: HashMap::new(), ready: Vec::new(), frame: 0 }, opened)
    }

    pub fn opened(&mut self, which: Which, pixels: Option<Pixels>) {
        self.ready.push((which, pixels));
    }

    /// A picture, if it's there, and since when.
    pub fn get(&mut self, which: Which) -> Option<(Arc<RenderImage>, Instant)> {
        let shown = self.shown.get_mut(&which)?;
        shown.used = self.frame;
        Some((shown.image.clone()?, shown.since))
    }

    /// Begins a frame. Whole pictures wait while something large moves: until then the library's
    /// own do. Gives whether there are more for the next frame.
    pub fn begin(&mut self, moves: bool) -> bool {
        self.frame += 1;
        let mut left = EACH_FRAME;
        let mut waiting = Vec::new();
        for (which, pixels) in std::mem::take(&mut self.ready) {
            let bytes = pixels.as_ref().map_or(0, |pixels| pixels.bgra.len());
            if moves && matches!(which.1, Kind::Whole(..)) || left < EACH_FRAME && bytes > left {
                waiting.push((which, pixels));
                continue;
            }
            left = left.saturating_sub(bytes);
            let image = pixels.and_then(|pixels| RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)).map(|pixels| Arc::new(RenderImage::new(vec![Frame::new(pixels)])));
            self.shown.insert(which, Shown { image, since: Instant::now(), used: self.frame });
        }
        self.ready = waiting;
        !self.ready.is_empty()
    }

    /// Ends a frame: these are wanted, the most important first, and no others. Lets go of what
    /// wasn't used for the longest time.
    pub fn end(&mut self, wanted: Vec<Want>, window: &mut Window, cx: &mut App) {
        let (queue, woken) = &*self.queue;
        let mut queue = queue.lock().unwrap();
        let has = |which: &Which| self.shown.contains_key(which) || self.ready.iter().any(|(ready, _)| ready == which);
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
    }

    pub fn want(item: &Item, kind: Kind) -> Want {
        Want { which: (item.id, kind), is_video: item.plays.is_some(), shape: (item.width, item.height) }
    }
}

fn open_all(phone: &Phone, (queue, woken): &(Mutex<Queue>, Condvar), gives: &UnboundedSender<(Which, Option<Pixels>)>) {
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
        let pixels = phone.picture(which.0, is_video, shape, which.1);
        if gives.unbounded_send((which, pixels)).is_err() {
            return;
        }
        queue.lock().unwrap().busy.remove(&which);
    }
}
