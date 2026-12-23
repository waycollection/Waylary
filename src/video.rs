//! The video that's playing: alhazen, on a thread of its own.

use crate::{turn::Turner, wish::Wish};
use alhazen_core::{FrameFormat, Player, PlayerConfig, PlayerState, Source, VideoFrame};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

enum Do {
    Play(bool),
    Seek(Duration),
}

/// A picture of the video, ready to be drawn.
#[derive(Clone)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub bgra: Arc<[u8]>,
    /// Another one for each.
    pub number: u64,
}

/// How it's going.
#[derive(Clone, Default)]
pub struct State {
    pub picture: Option<Picture>,
    pub at: Duration,
    pub has_ended: bool,
    pub has_failed: bool,
}

pub struct Video {
    /// Which of the library's.
    pub id: i64,
    /// Another one for each that was opened.
    pub number: u64,
    /// Whether it's meant to play.
    pub plays: bool,
    wish: Wish,
    does: Sender<Do>,
    state: Arc<Mutex<State>>,
}

impl Video {
    /// Opens and plays a video. `turned` is by how much its pictures have to be turned to the
    /// right, and `most` how large they're shown, after that. Something comes out of the other
    /// end whenever there's something new to draw.
    pub fn open(id: i64, file: PathBuf, turned: u16, most: (u32, u32)) -> (Self, UnboundedReceiver<()>) {
        static NUMBER: AtomicU64 = AtomicU64::new(1);
        let (does, done) = channel();
        let (news, new) = unbounded();
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        let started = std::thread::Builder::new().name("video".into()).spawn(move || {
            if let Err(error) = play(file, turned, most, &done, &shared, &news) {
                log::error!("the video can't be played: {error}");
                shared.lock().unwrap().has_failed = true;
                news.unbounded_send(()).ok();
            }
        });
        if let Err(error) = started {
            log::error!("no thread for the video: {error}");
            state.lock().unwrap().has_failed = true;
        }
        (Self { id, number: NUMBER.fetch_add(1, Ordering::Relaxed), plays: true, wish: Wish::default(), does, state }, new)
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    pub fn play(&mut self, plays: bool) {
        self.plays = plays;
        self.state.lock().unwrap().has_ended = false;
        self.does.send(Do::Play(plays)).ok();
    }

    /// Where its bar should be: at once where it was sent to, also if it takes a while itself.
    pub fn place(&mut self) -> Duration {
        let at = self.state.lock().unwrap().at;
        self.wish.place(at, Instant::now())
    }

    pub fn seek(&mut self, to: Duration) {
        self.wish.wish(to, Instant::now());
        self.does.send(Do::Seek(to)).ok();
    }
}

fn play(file: PathBuf, turned: u16, most: (u32, u32), done: &Receiver<Do>, state: &Mutex<State>, news: &UnboundedSender<()>) -> alhazen_core::Result<()> {
    let began = Instant::now();
    let most = if turned % 180 == 0 { most } else { (most.1, most.0) };
    let config = PlayerConfig { decoder_threads: 4, autoplay: true, max_output_size: Some(most), frame_formats: vec![FrameFormat::Bgra], ..PlayerConfig::default() };
    let player = Player::open(Source::File(file), config)?;
    let mut turner = Turner::default();
    let (mut last, mut number, mut had_ended) = (None, 0, false);
    let (mut counted, mut since, mut busy) = (0, Instant::now(), Duration::ZERO);
    loop {
        // Often enough to show each picture on time.
        let wait = if matches!(player.state(), PlayerState::Playing) { 3 } else { 12 };
        let mut asked = Vec::new();
        match done.recv_timeout(Duration::from_millis(wait)) {
            Ok(first) => {
                asked.push(first);
                asked.extend(done.try_iter());
            }
            Err(RecvTimeoutError::Timeout) => {}
            // It isn't shown any more.
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        // Of many places a finger went over only the last one matters.
        if let Some(to) = asked.iter().rev().find_map(|asked| if let Do::Seek(to) = asked { Some(*to) } else { None }) {
            player.seek(to);
            state.lock().unwrap().has_ended = false;
        }
        match asked.iter().rev().find_map(|asked| if let Do::Play(plays) = asked { Some(*plays) } else { None }) {
            Some(true) => {
                if matches!(player.state(), PlayerState::Ended) {
                    player.seek(Duration::ZERO);
                }
                player.play();
            }
            Some(false) => player.pause(),
            None => {}
        }
        let has_ended = matches!(player.state(), PlayerState::Ended);
        if let PlayerState::Error(error) = player.state() {
            log::error!("the video stopped: {error}");
            state.lock().unwrap().has_failed = true;
            news.unbounded_send(()).ok();
            return Ok(());
        }
        let frame = player.current_frame().filter(|frame| last != Some(frame.pts()));
        let is_new = frame.is_some() || has_ended != had_ended;
        if let Some(frame) = frame {
            let start = Instant::now();
            last = Some(frame.pts());
            if let VideoFrame::Bgra { width, height, bgra, .. } = frame {
                let (width, height, bgra) = if turned == 0 { (width as usize, height as usize, bgra) } else { turner.turn((width as usize, height as usize), &bgra, turned) };
                if number == 0 {
                    let stats = player.stats();
                    log::info!("the first picture after {} ms: {width} by {height}, {stats:?}", began.elapsed().as_millis());
                }
                number += 1;
                counted += 1;
                state.lock().unwrap().picture = Some(Picture { width, height, bgra, number });
            }
            busy += start.elapsed();
        }
        if is_new {
            let mut state = state.lock().unwrap();
            state.at = player.position();
            // Only as it happens: asked to play again, it isn't over any more.
            if has_ended != had_ended {
                (state.has_ended, had_ended) = (has_ended, has_ended);
            }
            drop(state);
            if news.unbounded_send(()).is_err() {
                return Ok(());
            }
        }
        if since.elapsed() > Duration::from_secs(2) {
            if counted > 0 {
                log::info!("video: {} pictures a second, {:.1} ms to turn each; {:?}", counted * 1000 / since.elapsed().as_millis() as u32, busy.as_secs_f32() * 1000. / counted as f32, player.stats());
            }
            (counted, since, busy) = (0, Instant::now(), Duration::ZERO);
        }
    }
}
