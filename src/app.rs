//! The screens: the library, the albums, and a photo over all of it.

use crate::{
    android::{self, Given, Item, Kind, Library, Phone},
    favorites::Favorites,
    icons,
    layout::{FIRST, Layout},
    motion::{GAP, Rect, Spring, Viewer},
    pictures::{Pictures, Want},
    search,
    video::{State, Video},
};
use futures::StreamExt;
use gpui::{Bounds, DevicePixels, Glass, GlassShape, LongPressEvent, PinchEvent, RenderImage, ScrollDelta, ScrollHandle, ScrollWheelEvent, SharedString, TouchEvent, TouchPhase, VideoFrameParams, VideoPixels, canvas, point, size, svg};
use std::{
    collections::HashSet,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use waykit::{App, ClickEvent, Context, Div, Entity, FontWeight, IntoElement, Render, Stateful, Theme, Window, WindowOptions, div, components::{ButtonSize, TextArea, TextAreaEvent}, prelude::*, px, rgb, rgba};
use waykit_android::{AndroidApp, AndroidPlatform};

const LABEL: u32 = 0xffffff;
/// Where a photo isn't there yet.
const SHADE: u32 = 0x161618;
/// How long one takes to appear, in seconds.
const APPEARS: f32 = 0.16;
/// The glass bar's, and how far it's from the bottom.
const TAB: f32 = 104.;
const BAR: f32 = 60.;
const UP: f32 = 30.;
/// Between the bar and the round glass for searching.
const ASIDE: f32 = 10.;
const BLUE: u32 = 0x0a84ff;
const PINK: u32 = 0xff375f;
/// How long the buttons stay once a video plays.
const STAY: Duration = Duration::from_millis(2600);

/// Where the person is, from left to right as pages lie beside each other.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Place {
    Library,
    Albums,
    /// In one of them.
    Album,
    Search,
}

/// Which photos a grid has.
#[derive(Clone, Copy, Default, PartialEq)]
enum Shows {
    #[default]
    All,
    Album(usize),
    Favorites,
    /// What was searched for.
    Found,
}

/// A grid of photos: the library, or an album.
#[derive(Default)]
struct Grid {
    shows: Shows,
    /// Which of the library's.
    photos: Vec<usize>,
    layout: Layout,
    laid_out: Option<f32>,
    scroll: ScrollHandle,
}

impl Grid {
    fn new(shows: Shows) -> Self {
        Self { shows, ..Self::default() }
    }

    fn fill(&mut self, library: &Library, favorites: &Favorites, words: &[String]) {
        let is_in = |item: &Item| match self.shows {
            Shows::All => true,
            Shows::Album(album) => item.album == album,
            Shows::Favorites => favorites.has(item.id),
            Shows::Found => !words.is_empty() && (search::is_found(words, &item.says) || favorites.has(item.id) && search::is_found(words, &format!("favorites favourites {}", item.says))),
        };
        self.photos = library.items.iter().enumerate().filter(|(_, item)| is_in(item)).map(|(at, _)| at).collect();
        self.laid_out = None;
    }

    fn place(&self) -> Place {
        match self.shows {
            Shows::All => Place::Library,
            Shows::Album(_) | Shows::Favorites => Place::Album,
            Shows::Found => Place::Search,
        }
    }

    /// The photo at a place on the screen.
    fn under(&self, (x, y): (f32, f32)) -> Option<usize> {
        let y = y + self.scrolled();
        let (seen, _) = self.layout.between(y, y);
        seen.into_iter().find(|at| {
            let place = self.layout.places[*at];
            x >= place.x && x <= place.x + place.w + 2. && y >= place.y && y <= place.y + place.h + 2.
        })
    }

    fn lay_out(&mut self, library: &Library, width: f32) {
        if self.laid_out.replace(width) != Some(width) {
            let days: Vec<_> = self.photos.iter().map(|at| library.items[*at].day).collect();
            // Under the field to type in.
            self.layout = Layout::new(&days, width, if self.shows == Shows::Found { FIRST + 62. } else { FIRST });
        }
    }

    fn scrolled(&self) -> f32 {
        -f32::from(self.scroll.offset().y)
    }

    /// Where a photo is on the screen.
    fn cell(&self, at: usize) -> Rect {
        self.layout.places.get(at).map_or(Rect::default(), |place| place.moved(0., -self.scrolled()))
    }
}

/// A finger on glass: which piece swells, and where it glows.
struct Press {
    piece: Option<Rect>,
    at: (f32, f32),
    strength: Spring,
}

/// A finger that chooses all photos it goes over.
struct Sweep {
    from: usize,
    /// Whether it chooses them, or lets go of them.
    chooses: bool,
    /// What was chosen when it began.
    before: HashSet<i64>,
    at: (f32, f32),
}

struct Waylary {
    phone: Phone,
    library: Library,
    /// None as long as Android hasn't said.
    allowed: Option<bool>,
    is_loaded: bool,
    place: Place,
    /// The page that's leaving, and how far the new one has come: from 0 to 1.
    turn: Option<(Place, Spring)>,
    home: Grid,
    /// The album that's open, or was until its page is gone.
    album: Option<Grid>,
    found: Grid,
    typed: Entity<TextArea>,
    favorites: Favorites,
    /// The chosen photos, while there's choosing.
    chosen: Option<HashSet<i64>>,
    /// How far the bar has become the one for chosen photos.
    chooses: Spring,
    /// How much of the button to choose photos is there.
    pill: Spring,
    sweep: Option<Sweep>,
    video: Option<Video>,
    /// Since when the buttons are there, or were touched.
    buttons_since: Instant,
    /// Where a finger wants the video to be, from 0 to 1.
    scrubs: Option<f32>,
    albums_scroll: ScrollHandle,
    pictures: Pictures,
    viewer: Option<Viewer>,
    /// The finger's latest ways, to know how fast it lets go.
    dragged: bool,
    press: Press,
    /// Where the drop on the bar is: 0 at the library, 1 at the albums.
    drop: Spring,
    last_step: Option<Instant>,
    /// Whether favorites may have changed under an open photo.
    is_stale: bool,
}

impl Waylary {
    fn new(phone: Phone, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| TextArea::single_line(cx).size(ButtonSize::ExtraLarge).placeholder("Albums, days, names"));
        cx.subscribe(&typed, |this, _, event: &TextAreaEvent, cx| {
            if matches!(event, TextAreaEvent::Changed) {
                this.find(cx);
            }
        })
        .detach();
        cx.observe_window_activation(window, |this, window, _| {
            // Nobody wants to hear a video from an app that's gone.
            if !window.is_window_active() {
                this.play(false);
            }
        })
        .detach();
        let favorites = Favorites::read(phone.folder().map(|folder| folder.join("favorites")));
        let (pictures, mut opened) = Pictures::new(&phone);
        cx.spawn(async move |this, cx| {
            while let Some((which, pixels)) = opened.next().await {
                let is_there = this.update(cx, |this, cx| {
                    this.pictures.opened(which, pixels);
                    cx.notify();
                });
                if is_there.is_err() {
                    break;
                }
            }
        })
        .detach();
        if let Some(mut given) = android::given() {
            cx.spawn(async move |this, cx| {
                while let Some(given) = given.next().await {
                    if this.update(cx, |this, cx| this.given(given, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        Self {
            phone,
            library: Library::default(),
            allowed: None,
            is_loaded: false,
            place: Place::Library,
            turn: None,
            home: Grid::default(),
            album: None,
            found: Grid::new(Shows::Found),
            typed,
            favorites,
            chosen: None,
            chooses: Spring::new(0., 17., 0.82),
            pill: Spring::new(0., 15., 0.85),
            sweep: None,
            video: None,
            buttons_since: Instant::now(),
            scrubs: None,
            albums_scroll: ScrollHandle::new(),
            pictures,
            viewer: None,
            dragged: false,
            press: Press { piece: None, at: (0., 0.), strength: Spring::new(0., 18., 0.6) },
            drop: Spring::new(0., 17., 0.72),
            last_step: None,
            is_stale: false,
        }
    }

    fn given(&mut self, given: Given, cx: &mut Context<Self>) {
        match given {
            Given::Allowed(yes) => self.allowed = Some(yes),
            Given::Library(library) => {
                // The open photo stays open, wherever it is now.
                let open = self.viewer.as_ref().and_then(|viewer| Some(self.item(viewer.index)?.id));
                let album = self.album.as_ref().and_then(|grid| if let Shows::Album(at) = grid.shows { self.library.albums.get(at).cloned() } else { None });
                self.library = library;
                self.is_loaded = true;
                self.favorites.give(std::mem::take(&mut self.library.favorites));
                // Albums can have gone, and others have come before it.
                if let (Some(grid), Some(name)) = (&mut self.album, album) {
                    match self.library.albums.iter().position(|other| *other == name) {
                        Some(at) => grid.shows = Shows::Album(at),
                        None => {
                            (self.album, self.turn, self.viewer) = (None, None, None);
                            self.place = Place::Albums;
                        }
                    }
                }
                self.fill_all(cx);
                if let Some(chosen) = &mut self.chosen {
                    let there: HashSet<_> = self.library.items.iter().map(|item| item.id).collect();
                    chosen.retain(|id| there.contains(id));
                }
                let now = open.and_then(|open| self.grid().photos.iter().position(|at| self.library.items[*at].id == open));
                let count = self.grid().photos.len();
                self.viewer = self.viewer.take().zip(now).map(|(mut viewer, now)| {
                    viewer.is_at(now, count);
                    viewer
                });
            }
            Given::Back => self.back(),
        }
        cx.notify();
    }

    fn fill_all(&mut self, cx: &App) {
        let words = search::words(&self.typed.read(cx).text(cx));
        for grid in [Some(&mut self.home), self.album.as_mut(), Some(&mut self.found)].into_iter().flatten() {
            grid.fill(&self.library, &self.favorites, &words);
        }
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let words = search::words(&self.typed.read(cx).text(cx));
        self.found.fill(&self.library, &self.favorites, &words);
        self.found.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    /// The photos that are on this page, or were on the one before.
    fn grid(&self) -> &Grid {
        match self.place {
            Place::Search => &self.found,
            Place::Album => self.album.as_ref().unwrap_or(&self.home),
            _ => &self.home,
        }
    }

    fn has_photos(&self) -> bool {
        self.place != Place::Albums && !self.grid().photos.is_empty()
    }

    fn choose(&mut self, begins: bool) {
        self.chosen = begins.then(HashSet::new);
        self.sweep = None;
        self.chooses.to = if begins { 1. } else { 0. };
    }

    fn chosen_items(&self) -> Vec<Arc<Item>> {
        let Some(chosen) = &self.chosen else { return Vec::new() };
        self.library.items.iter().filter(|item| chosen.contains(&item.id)).cloned().collect()
    }

    fn love(&mut self, ids: &[i64], cx: &mut Context<Self>) {
        self.favorites.turn(ids);
        // An open photo stays where it is until it's closed, also if it isn't one any more.
        if self.viewer.is_none() {
            self.fill_all(cx);
        }
        cx.notify();
    }

    /// Holding a photo chooses it, and all others the finger goes over from there.
    fn held(&mut self, event: &LongPressEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = (f32::from(event.position.x), f32::from(event.position.y));
        match event.phase {
            TouchPhase::Started if self.viewer.is_none() && self.turn.is_none() && self.place != Place::Albums => {
                let Some((from, id)) = self.grid().under(at).and_then(|from| Some((from, self.item(from)?.id))) else { return };
                if self.chosen.is_none() {
                    self.choose(true);
                }
                let before = self.chosen.clone().unwrap_or_default();
                self.sweep = Some(Sweep { from, chooses: !before.contains(&id), before, at });
                self.sweep_to(at);
                // It's ours: lifting the finger is no tap, and moving it scrolls nothing.
                window.capture_long_press(&cx.entity());
                window.prevent_default();
            }
            TouchPhase::Moved => self.sweep_to(at),
            _ => self.sweep = None,
        }
        cx.notify();
    }

    fn sweep_to(&mut self, at: (f32, f32)) {
        let Some(sweep) = &mut self.sweep else { return };
        sweep.at = at;
        let (from, chooses, mut chosen) = (sweep.from, sweep.chooses, sweep.before.clone());
        let Some(to) = self.grid().under(at) else { return };
        for at in from.min(to)..=from.max(to) {
            let Some(id) = self.item(at).map(|item| item.id) else { continue };
            if chooses { chosen.insert(id) } else { chosen.remove(&id) };
        }
        self.chosen = Some(chosen);
    }

    /// Plays the open video, or holds it.
    fn play(&mut self, plays: bool) {
        if let Some(video) = self.video.as_mut().filter(|video| video.plays != plays) {
            video.play(plays);
            waykit_android::keep_awake(plays);
        }
        self.buttons_since = Instant::now();
    }

    fn start_video(&mut self, item: &Item, window: &Window, cx: &mut Context<Self>) {
        if self.video.as_ref().is_some_and(|video| video.id == item.id) {
            let state = self.video.as_ref().map(Video::state).unwrap_or_default();
            let plays = self.video.as_ref().is_some_and(|video| video.plays) && !state.has_ended;
            if !plays && let Some(video) = &mut self.video {
                // An ended one still counts as playing.
                video.plays = false;
            }
            self.play(!plays);
            return;
        }
        let Some(file) = self.phone.file(item) else { return };
        let (room, scale) = (window.viewport_size(), window.scale_factor());
        let shown = Rect::new(0., 0., f32::from(room.width) * scale, f32::from(room.height) * scale).fit((item.width, item.height));
        let (video, mut news) = Video::open(item.id, file, item.turned, (shown.w.ceil() as u32, shown.h.ceil() as u32));
        self.video = Some(video);
        self.buttons_since = Instant::now();
        waykit_android::keep_awake(true);
        cx.spawn(async move |this, cx| {
            while news.next().await.is_some() {
                // Only the newest one is drawn.
                while news.try_recv().is_ok() {}
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn stop_video(&mut self) {
        if self.video.take().is_some() {
            waykit_android::keep_awake(false);
        }
        self.scrubs = None;
    }

    fn item(&self, at: usize) -> Option<&Arc<Item>> {
        self.library.items.get(*self.grid().photos.get(at)?)
    }

    fn back(&mut self) {
        if self.viewer.as_ref().is_some_and(|viewer| !viewer.is_closing) {
            self.close();
        } else if self.chosen.is_some() {
            self.choose(false);
        } else {
            match self.place {
                Place::Album => self.go(Place::Albums),
                Place::Albums | Place::Search => self.go(Place::Library),
                Place::Library => self.phone.leave(),
            }
        }
    }

    fn go(&mut self, to: Place) {
        self.choose(false);
        if to == self.place {
            // Pressed again, it goes to the top.
            let scroll = if to == Place::Albums { &self.albums_scroll } else { &self.grid().scroll };
            scroll.set_offset(point(px(0.), px(0.)));
            return;
        }
        let from = std::mem::replace(&mut self.place, to);
        self.drop.to = match to {
            Place::Library => 0.,
            Place::Albums | Place::Album => 1.,
            Place::Search => 2.,
        };
        // Turned around halfway, it goes back from where it is.
        let come = match self.turn.take() {
            Some((leaving, come)) if leaving == to => Spring { at: 1. - come.at, speed: -come.speed, ..come },
            _ => Spring::new(0., 14., 1.),
        };
        self.turn = Some((from, Spring { to: 1., ..come }));
    }

    fn close(&mut self) {
        self.play(false);
        let Some(index) = self.viewer.as_ref().map(|viewer| viewer.index) else { return };
        let grid = self.grid();
        let height = f32::from(grid.scroll.bounds().size.height);
        // It goes back to where it's from, so that has to be on the screen.
        let cell = grid.cell(index);
        if cell.y < 100. || cell.y + cell.h > height - 100. {
            let most = (grid.layout.height - height).max(0.);
            let to = (grid.scrolled() + cell.y - (height - cell.h) / 2.).clamp(0., most);
            grid.scroll.set_offset(point(px(0.), px(-to)));
        }
        let cell = grid.cell(index);
        if let Some(viewer) = &mut self.viewer {
            viewer.close(cell);
        }
    }

    /// Moves on everything that moves. Gives whether anything still does.
    fn step(&mut self) -> bool {
        let now = Instant::now();
        // After a rest the time since the last frame says nothing.
        let seconds = self.last_step.replace(now).map_or(1. / 90., |last| (now - last).as_secs_f32().min(1. / 20.));
        self.drop.step(seconds);
        self.press.strength.step(seconds);
        self.chooses.step(seconds);
        self.pill.to = if self.has_photos() && self.viewer.as_ref().is_none_or(|viewer| viewer.is_closing) { 1. } else { 0. };
        self.pill.step(seconds);
        let mut moves = !self.drop.settle(0.002);
        moves |= !self.chooses.settle(0.002);
        moves |= !self.pill.settle(0.002);
        if let Some((_, come)) = &mut self.turn {
            come.step(seconds);
            if come.settle(0.0004) {
                self.turn = None;
                if self.place != Place::Album {
                    self.album = None;
                }
            }
            moves = true;
        }
        moves |= !self.press.strength.settle(0.004);
        if let Some(mut viewer) = self.viewer.take() {
            moves |= viewer.step(seconds, |at| self.item(at).map_or((1., 1.), |item| (item.width, item.height)));
            let open = self.item(viewer.index).map(|item| item.id);
            if viewer.is_gone() || self.video.as_ref().is_some_and(|video| Some(video.id) != open) {
                self.stop_video();
            }
            if !viewer.is_gone() {
                self.viewer = Some(viewer);
            } else if self.grid().shows != Shows::All {
                self.is_stale = true;
            }
        }
        // Held near an edge, the photos go on by themselves.
        if let Some(at) = self.sweep.as_ref().map(|sweep| sweep.at) {
            let grid = self.grid();
            let height = f32::from(grid.scroll.bounds().size.height);
            let speed = if at.1 < 130. { at.1 - 130. } else { (at.1 - (height - 130.)).max(0.) };
            let to = (grid.scrolled() + speed * 9. * seconds).clamp(0., (grid.layout.height - height).max(0.));
            if speed != 0. && to != grid.scrolled() {
                grid.scroll.set_offset(point(px(0.), px(-to)));
                self.sweep_to(at);
                moves = true;
            }
        }
        if !moves {
            self.last_step = None;
        }
        moves
    }

    fn touched(&mut self, event: &TouchEvent, pieces: &[Rect], line: Option<Rect>, cx: &mut Context<Self>) {
        let at = (f32::from(event.position.x), f32::from(event.position.y));
        self.buttons_since = Instant::now();
        if let Some(line) = line {
            let there = ((at.0 - line.x) / line.w).clamp(0., 1.);
            let is_on = at.0 > line.x - 12. && at.0 < line.x + line.w + 12. && at.1 > line.y - 22. && at.1 < line.y + line.h + 22.;
            match event.phase {
                TouchPhase::Started if is_on => self.scrubs = Some(there),
                TouchPhase::Moved if self.scrubs.is_some() => self.scrubs = Some(there),
                TouchPhase::Started | TouchPhase::Moved => {}
                _ => {
                    self.scrubs = None;
                }
            }
            let length = self.length_of_open();
            if let (Some(there), Some(video), Some(length)) = (self.scrubs, &mut self.video, length) {
                video.seek(length.mul_f32(there));
                cx.notify();
            }
        }
        match event.phase {
            TouchPhase::Started => {
                let near = |piece: &&Rect| at.0 > piece.x - 6. && at.0 < piece.x + piece.w + 6. && at.1 > piece.y - 6. && at.1 < piece.y + piece.h + 6.;
                if let Some(piece) = pieces.iter().find(near) {
                    self.press.piece = Some(*piece);
                    self.press.strength.to = 1.;
                }
            }
            TouchPhase::Moved => {}
            _ => self.press.strength.to = 0.,
        }
        if self.press.piece.is_some() {
            self.press.at = at;
            cx.notify();
        }
    }
}

impl Waylary {
    fn length_of_open(&self) -> Option<Duration> {
        let item = self.item(self.viewer.as_ref()?.index)?;
        Some(Duration::from_millis(item.plays?.into()))
    }
}

// Drawing.

fn bounds(rect: Rect) -> Bounds<gpui::Pixels> {
    Bounds::new(point(px(rect.x), px(rect.y)), size(px(rect.w), px(rect.h)))
}

fn icon(data: &'static [u8], length: f32) -> impl IntoElement {
    tinted(data, length, LABEL, 1.)
}

fn tinted(data: &'static [u8], length: f32, color: u32, there: f32) -> impl IntoElement {
    svg().data(data).size(px(length)).text_color(rgba(color << 8 | (there.clamp(0., 1.) * 255.) as u32))
}

fn heart(is_loved: bool, length: f32, there: f32) -> impl IntoElement {
    if is_loved { tinted(icons::LOVED, length, PINK, there) } else { tinted(icons::HEART, length, LABEL, there) }
}

fn between(from: Rect, to: Rect, there: f32) -> Rect {
    let mix = |from: f32, to: f32| from + (to - from) * there;
    Rect::new(mix(from.x, to.x), mix(from.y, to.y), mix(from.w, to.w), mix(from.h, to.h))
}

fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(32.)).line_height(px(40.)).font_weight(FontWeight::BOLD).child(text.into())
}

/// Dark from the top down to nothing, so the title can be read over photos. Of plain strips, which
/// phones draw far faster than a gradient.
fn shade() -> Div {
    const HEIGHT: f32 = 140.;
    const STRIPS: usize = 48;
    let strip = HEIGHT / STRIPS as f32;
    div().absolute().left_0().right_0().top_0().h(px(HEIGHT)).children((0..STRIPS).map(|at| {
        let left = 1. - at as f32 / STRIPS as f32;
        // It ends softly.
        div().absolute().left_0().right_0().top(px(at as f32 * strip)).h(px(strip)).bg(rgba((0.62 * left * left * (3. - 2. * left) * 255.) as u32))
    }))
}

/// "0:07", "12:30", "1:02:03".
fn length(milliseconds: u32) -> String {
    let seconds = milliseconds.div_ceil(1000);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// A picture somewhere, cut to it. How it's cut goes over smoothly from a square to all of it.
fn paint(window: &mut Window, image: &Arc<RenderImage>, at: Rect, corner: f32, opacity: f32) {
    let drawn = image.size(0);
    let all = at.cover((drawn.width.0 as f32, drawn.height.0 as f32));
    window.paint_see_through_image(bounds(at), bounds(all), gpui::Corners::all(px(corner)), 0., image.clone(), 0, false, opacity).ok();
}

impl Waylary {
    /// How sharp the grid's pictures are, in the display's own pixels.
    fn small(side: f32, scale: f32) -> Kind {
        Kind::Small(if side * scale > 400. { 640 } else { 320 })
    }

    fn grid_page(&mut self, grid: &mut Grid, window: &mut Window, wanted: &mut Vec<Want>, cx: &mut Context<Self>) -> (Stateful<Div>, bool) {
        let (room, scale) = (window.viewport_size(), window.scale_factor());
        let (width, height) = (f32::from(room.width), f32::from(room.height));
        grid.lay_out(&self.library, width);
        let top = grid.scrolled();
        let (mut cells, mut appearing) = (Vec::new(), false);
        let (seen, sections) = grid.layout.between(top - 60., top + height + 60.);
        let headings: Vec<_> = sections.iter().enumerate().filter(|(_, section)| section.places.start > 0).map(|(_, section)| (section.top, self.library.days[section.day].clone())).collect();
        // Only in its own grid: the other's photos are others.
        let is_here = grid.place() == self.place;
        let open = self.viewer.as_ref().filter(|_| is_here).map(|viewer| viewer.index);
        for at in seen {
            let (place, item) = (grid.layout.places[at], self.library.items[grid.photos[at]].clone());
            let kind = Self::small(place.w, scale);
            let is_chosen = self.chosen.as_ref().filter(|_| is_here).map(|chosen| chosen.contains(&item.id));
            let is_loved = self.favorites.has(item.id) && open != Some(at);
            wanted.push(Pictures::want(&item, kind));
            let picture = self.pictures.get((item.id, kind));
            let there = picture.as_ref().map_or(0., |(_, since)| (since.elapsed().as_secs_f32() / APPEARS).min(1.));
            appearing |= picture.is_some() && there < 1.;
            // The open one is out of its place.
            let picture = picture.filter(|_| open != Some(at));
            cells.push(
                div()
                    .id(("photo", item.id as usize))
                    .absolute()
                    .left(px(place.x))
                    .top(px(place.y))
                    .size(px(place.w))
                    .when(open != Some(at), |cell| cell.bg(rgb(SHADE)))
                    .children(picture.map(|(image, _)| {
                        canvas(|_, _, _| {}, move |place, _, window, _| {
                            let place = Rect::new(place.origin.x.into(), place.origin.y.into(), place.size.width.into(), place.size.height.into());
                            paint(window, &image, place, 0., 1.);
                        })
                        .size_full()
                    }))
                    // It appears from under its place's own color. As transparency, each would take
                    // a layer of its own as large as the screen.
                    .when(there > 0. && there < 1. && open != Some(at), |cell| cell.child(div().absolute().inset_0().bg(rgba(SHADE << 8 | ((1. - there) * 255.) as u32))))
                    .children(item.plays.filter(|_| open != Some(at)).map(|plays| div().absolute().right(px(6.)).bottom(px(4.)).text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::SEMIBOLD).child(length(plays))))
                    .when(is_loved, |cell| cell.child(div().absolute().left(px(6.)).bottom(px(6.)).child(tinted(icons::LOVED, 15., LABEL, 1.))))
                    .when(is_chosen == Some(true), |cell| {
                        cell.child(div().absolute().inset_0().bg(rgba(0xffffff59))).child(div().absolute().right(px(6.)).bottom(px(6.)).size(px(24.)).rounded(px(12.)).bg(rgb(BLUE)).border_2().border_color(rgb(LABEL)).flex().items_center().justify_center().child(icon(icons::CHECK, 14.)))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if let Some(chosen) = &mut this.chosen {
                            if !chosen.remove(&item.id) {
                                chosen.insert(item.id);
                            }
                            cx.notify();
                            return;
                        }
                        // The keyboard would stay over it.
                        window.blur(cx);
                        let room = window.viewport_size();
                        let room = Rect::new(0., 0., room.width.into(), room.height.into());
                        if this.viewer.as_ref().is_none_or(|viewer| viewer.is_closing) {
                            let grid = this.grid();
                            this.viewer = Some(Viewer::open(at, grid.photos.len(), grid.cell(at), room, (item.width, item.height)));
                        }
                        cx.notify();
                    })),
            );
        }
        let page = div()
            .id(match grid.shows {
                Shows::All => "library",
                Shows::Album(_) | Shows::Favorites => "album",
                Shows::Found => "found",
            })
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&grid.scroll)
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(grid.layout.height))
                    .children(cells)
                    .children(headings.into_iter().map(|(top, day)| div().absolute().left(px(16.)).top(px(top + 20.)).text_size(px(18.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD).child(day))),
            )
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()));
        (page, appearing)
    }

    fn albums_page(&mut self, window: &mut Window, wanted: &mut Vec<Want>, cx: &mut Context<Self>) -> Stateful<Div> {
        let width = f32::from(window.viewport_size().width);
        let side = (width - 32. - 14.) / 2.;
        let loved = self.library.items.iter().find(|item| self.favorites.has(item.id)).map(|cover| (Shows::Favorites, "Favorites".to_string(), cover.clone()));
        let albums = self.library.albums.iter().enumerate().filter_map(|(album, name)| Some((Shows::Album(album), name.clone(), self.library.items.iter().find(|item| item.album == album)?.clone())));
        let covers: Vec<_> = loved.into_iter().chain(albums).collect();
        let cards: Vec<_> = covers
            .into_iter()
            .enumerate()
            .map(|(at, (shows, name, cover))| {
                wanted.push(Pictures::want(&cover, Kind::Small(640)));
                let picture = self.pictures.get((cover.id, Kind::Small(640)));
                div()
                    .id(("album", at))
                    .w(px(side))
                    .child(div().size(px(side)).rounded(px(26.)).rounded_smoothing(1.).bg(rgb(SHADE)).children(picture.map(|(image, _)| {
                        canvas(|_, _, _| {}, move |place, _, window, _| {
                            let place = Rect::new(place.origin.x.into(), place.origin.y.into(), place.size.width.into(), place.size.height.into());
                            paint(window, &image, place, 26., 1.);
                        })
                        .size_full()
                    })))
                    .child(div().px(px(4.)).pt(px(8.)).truncate().font_weight(FontWeight::SEMIBOLD).child(name))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let mut grid = Grid::new(shows);
                        grid.fill(&this.library, &this.favorites, &[]);
                        this.album = Some(grid);
                        this.go(Place::Album);
                        cx.notify();
                    }))
            })
            .collect();
        div().id("albums").size_full().overflow_y_scroll().track_scroll(&self.albums_scroll).child(div().px(px(16.)).pt(px(112.)).pb(px(120.)).flex().flex_wrap().gap(px(14.)).gap_y(px(18.)).children(cards)).on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
    }

    /// The open photo, those beside it, and the dark behind them.
    fn open_photo(&mut self, window: &mut Window, wanted: &mut Vec<Want>, cx: &mut Context<Self>) -> Option<(Stateful<Div>, bool)> {
        let viewer = self.viewer.clone()?;
        let (room, scale) = (window.viewport_size(), window.scale_factor());
        let whole = Kind::Whole((f32::from(room.width) * scale) as u16, (f32::from(room.height) * scale) as u16);
        let step = f32::from(room.width) + GAP;
        let film = self.video.as_ref().and_then(|video| Some((video.number, video.state().picture?, viewer.rect().moved(viewer.aside.at, 0.))));
        let (mut drawn, mut appearing) = (Vec::new(), false);
        for by in [0_isize, 1, -1] {
            let Some(at) = viewer.index.checked_add_signed(by) else { continue };
            let Some(item) = self.item(at).cloned() else { continue };
            wanted.insert(by.unsigned_abs().min(wanted.len()), Pictures::want(&item, whole));
            let is_aside = viewer.aside.at.abs() > 0.5;
            if by != 0 && !is_aside {
                continue;
            }
            let rect = if by == 0 { viewer.rect() } else { viewer.fitted((item.width, item.height)) };
            let rect = rect.moved(viewer.aside.at + step * by as f32, 0.);
            // The sharp one comes in over the library's, which has the very same frame.
            let sharp = self.pictures.get((item.id, whole)).map(|(image, since)| (image, (since.elapsed().as_secs_f32() / 0.2).min(1.)));
            let there = sharp.as_ref().map_or(0., |(_, there)| *there);
            appearing |= sharp.is_some() && there < 1.;
            drawn.extend(sharp.map(|(image, there)| (image, rect, there)));
            if there < 1. {
                let small = [320, 640].into_iter().rev().find_map(|side| self.pictures.get((item.id, Kind::Small(side))));
                drawn.extend(small.map(|(image, _)| (image, rect, 1.)));
            }
        }
        let dark = viewer.dark.at.clamp(0., 1.);
        let open =
            div()
                .id("open")
                .absolute()
                .inset_0()
                .when(!viewer.is_closing, |open| open.occlude())
                .bg(rgba((dark * 255.) as u32))
                .child(canvas(|_, _, _| {}, move |_, _, window, _| {
                    drawn.iter().rev().for_each(|(image, rect, there)| paint(window, image, *rect, (1. - dark) * 10., *there));
                    if let Some((video, picture, rect)) = &film {
                        let all = rect.cover((picture.width as f32, picture.height as f32));
                        let shape = size(DevicePixels(picture.width as i32), DevicePixels(picture.height as i32));
                        window.paint_video(bounds(*rect), bounds(all), gpui::Corners::all(px((1. - dark) * 10.)), 0., VideoFrameParams { video: *video, size: shape, number: picture.number, pixels: VideoPixels::Bgra(&picture.bgra) });
                    }
                }).size_full())
                .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, window, cx| this.dragged(event, window, cx)))
                .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                    let Some(viewer) = &mut this.viewer else { return };
                    let is_over = matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled);
                    if !is_over {
                        viewer.pinch(event.delta, (event.position.x.into(), event.position.y.into()));
                    } else if viewer.end_pinch() {
                        this.close();
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    let Some(viewer) = this.viewer.as_mut().filter(|viewer| !viewer.is_closing) else { return };
                    let shows = if viewer.buttons.to > 0.5 { 0. } else { 1. };
                    viewer.buttons.to = shows;
                    this.buttons_since = Instant::now();
                    if event.click_count() == 2 {
                        let at = event.position();
                        viewer.zoom((at.x.into(), at.y.into()));
                    }
                    cx.notify();
                }));
        Some((open, appearing))
    }

    fn dragged(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        cx.stop_propagation();
        cx.notify();
        let ScrollDelta::Pixels(by) = event.delta else { return };
        let (x, y) = (f32::from(by.x), f32::from(by.y));
        let is_over = matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        // Lifting the finger says how fast it was. From there the springs go on, not the glide.
        if is_over || window.is_gliding() {
            let speed = window.glide_speed().map_or((0., 0.), |speed| (f32::from(speed.x), f32::from(speed.y)));
            window.stop_gliding();
            if std::mem::take(&mut self.dragged) && viewer.let_go(speed) {
                self.close();
            }
        } else if x != 0. || y != 0. {
            self.dragged = true;
            viewer.drag(x, y);
        }
    }

    /// Glass, what's on it, and its pieces for the finger. All pieces are one glass: those that
    /// come close flow together.
    fn glass(&mut self, window: &Window, cx: &mut Context<Self>) -> (Div, Vec<Rect>, Option<Rect>) {
        let room = window.viewport_size();
        let (width, height) = (f32::from(room.width), f32::from(room.height));
        let there = self.viewer.as_ref().map_or(0., |viewer| viewer.buttons.at);
        let mut all = div().absolute().inset_0();
        let (mut pieces, mut is_clear, mut line) = (Vec::new(), false, None);
        let place = |rect: Rect| div().absolute().left(px(rect.x)).top(px(rect.y)).w(px(rect.w)).h(px(rect.h)).flex().items_center().justify_center();
        let dark = self.viewer.as_ref().map_or(0., |viewer| viewer.dark.at);
        // The bar leaves downward as a photo opens, and its buttons come in from both sides.
        // Choosing photos, it takes in the round one beside it, and has other buttons.
        let y = height - UP - BAR + dark * (BAR + UP + 24.);
        let left = (width - TAB * 2. - 8. - ASIDE - BAR) / 2.;
        let chooses = self.chooses.at;
        let wide = Rect::new(16., y, width - 32., BAR);
        let bar = between(Rect::new(left, y, TAB * 2. + 8., BAR), wide, chooses);
        let round = between(Rect::new(left + TAB * 2. + 8. + ASIDE, y, BAR, BAR), Rect::new(wide.x + wide.w - BAR / 2. - 6., y + BAR / 2. - 6., 12., 12.), chooses.clamp(0., 1.));
        let label = |there: f32| rgba(LABEL << 8 | (there.clamp(0., 1.) * 255.) as u32);
        if y < height {
            pieces.extend([bar, round]);
            let there = 1. - chooses * 2.;
            if there > 0. {
                // The drop stretches with its speed, and gets thinner for it.
                let stretch = (self.drop.speed.abs() * 3.2).min(26.);
                let stops = [(left + 4., TAB), (left + 4. + TAB, TAB), (round.x + 4., BAR - 8.)];
                let from = (self.drop.at.max(0.) as usize).min(1);
                let part = self.drop.at - from as f32;
                let (x, w) = (stops[from].0 + (stops[from + 1].0 - stops[from].0) * part, stops[from].1 + (stops[from + 1].1 - stops[from].1) * part);
                let drop = Rect::new(x - stretch / 2., y + 4. + stretch * 0.1, w + stretch, BAR - 8. - stretch * 0.2);
                all = all.child(div().absolute().left(px(drop.x)).top(px(drop.y)).w(px(drop.w)).h(px(drop.h)).rounded(px(drop.h / 2.)).bg(rgba(0xffffff00 | (there * 48.) as u32)));
                for (at, (to, data, name)) in [(Place::Library, icons::LIBRARY, "Library"), (Place::Albums, icons::ALBUMS, "Albums")].into_iter().enumerate() {
                    all = all.child(place(Rect::new(left + 4. + TAB * at as f32, y + 4., TAB, BAR - 8.)).id(name).flex_col().gap(px(1.)).text_size(px(11.)).line_height(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(label(there)).child(tinted(data, 23., LABEL, there)).child(name).occlude().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        window.blur(cx);
                        this.go(to);
                        cx.notify();
                    })));
                }
                all = all.child(place(round).id("search").child(tinted(icons::SEARCH, 25., LABEL, there)).occlude().on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.go(Place::Search);
                    let typed = this.typed.clone();
                    typed.update(cx, |typed, cx| typed.focus(window, cx));
                    cx.notify();
                })));
            }
            let there = chooses * 2. - 1.;
            if there > 0. {
                let count = self.chosen.as_ref().map_or(0, HashSet::len);
                let there = if count == 0 { there * 0.4 } else { there };
                let says = match count {
                    0 => "Choose photos".to_string(),
                    count => format!("{count} chosen"),
                };
                let is_loved = count > 0 && self.chosen.iter().flatten().all(|id| self.favorites.has(*id));
                let button = |at: f32| Rect::new(if at < 0. { wide.x + wide.w + at * 60. - 2. } else { wide.x + 2. + at * 60. }, y, 60., BAR);
                all = all
                    .child(place(wide).text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(label(chooses * 2. - 1.)).child(says).occlude())
                    .child(place(button(0.)).id("share-chosen").child(tinted(icons::SHARE, 25., LABEL, there)).on_click(cx.listener(|this, _: &ClickEvent, _, _| {
                        let items = this.chosen_items();
                        if !items.is_empty() {
                            this.phone.share(&items);
                        }
                    })))
                    .child(place(button(-2.)).id("love-chosen").child(heart(is_loved, 25., there)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let ids: Vec<_> = this.chosen.iter().flatten().copied().collect();
                        if !ids.is_empty() {
                            this.love(&ids, cx);
                            this.choose(false);
                        }
                    })))
                    .child(place(button(-1.)).id("trash-chosen").child(tinted(icons::TRASH, 25., LABEL, there)).on_click(cx.listener(|this, _: &ClickEvent, _, _| {
                        let items = this.chosen_items();
                        if !items.is_empty() {
                            this.phone.trash(&items);
                        }
                    })));
            }
        }
        if self.pill.at > 0.01 {
            let pill = Rect::new(width - 14. - 84., 51. - (1. - self.pill.at) * 110., 84., 38.);
            pieces.push(pill);
            let begins = self.chosen.is_none();
            all = all.child(place(pill).id("choose").text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(if begins { "Select" } else { "Cancel" }).occlude().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.blur(cx);
                this.choose(begins);
                cx.notify();
            })));
        }
        if there > 0.01
            && let Some(item) = self.viewer.as_ref().and_then(|viewer| self.item(viewer.index)).cloned()
        {
            // A finger that goes on from a button still moves the photo.
            is_clear = true;
            let (above, below) = (50. - (1. - there) * 110., height - UP - 64. + (1. - there) * 190.);
            let (back, date, tools) = (Rect::new(14., above, 50., 50.), Rect::new(width / 2. - 92., above, 184., 50.), Rect::new(width / 2. - 103., below, 206., 64.));
            pieces.extend([back, date, tools]);
            let (shared, thrown, id) = (item.clone(), item.clone(), item.id);
            let tool = |name: &'static str| div().id(name).w(px(66.)).h(px(56.)).flex().items_center().justify_center();
            all = all
                .child(place(back).block_mouse_except_scroll().id("back").child(icon(icons::BACK, 26.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close();
                    cx.notify();
                })))
                .child(place(date).block_mouse_except_scroll().flex_col().text_size(px(15.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).child(div().max_w_full().px(px(12.)).truncate().child(self.library.days[item.day].clone())).child(div().text_size(px(12.)).line_height(px(15.)).child(item.time.clone())))
                .child(place(tools).block_mouse_except_scroll().children([
                    tool("share").child(icon(icons::SHARE, 25.)).on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.phone.share(std::slice::from_ref(&shared)))),
                    tool("love").child(heart(self.favorites.has(id), 26., 1.)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.love(&[id], cx))),
                    tool("trash").child(icon(icons::TRASH, 25.)).on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.phone.trash(std::slice::from_ref(&thrown)))),
                ]));
            if let Some(length) = item.plays.map(|plays| Duration::from_millis(plays.max(1).into())) {
                let at = self.video.as_mut().map(Video::place).unwrap_or_default();
                let video = self.video.as_ref().filter(|video| video.id == id);
                let state = video.map(Video::state).unwrap_or_default();
                let plays = video.is_some_and(|video| video.plays);
                let button = if video.is_some() {
                    let strip = Rect::new(16., below - 76., width - 32., 48.);
                    let track = Rect::new(strip.x + 100., strip.y + strip.h / 2. - 2.5, strip.w - 160., 5.);
                    let at = self.scrubs.unwrap_or(at.as_secs_f32() / length.as_secs_f32()).clamp(0., 1.);
                    let time = |part: f32| self::length((length.as_millis() as f32 * part) as u32);
                    pieces.push(strip);
                    line = Some(track);
                    let bit = |rect: Rect, alpha: u32| div().absolute().left(px(rect.x)).top(px(rect.y)).w(px(rect.w)).h(px(rect.h)).rounded(px(rect.h / 2.)).bg(rgba(0xffffff00 | alpha));
                    let words = || div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD);
                    all = all
                        .child(place(strip).occlude())
                        .child(bit(track, 0x4d))
                        .child(bit(Rect { w: (track.w * at).max(5.), ..track }, 0xff))
                        .child(place(Rect::new(strip.x + 48., strip.y, 48., strip.h)).child(words().child(time(at))))
                        .child(place(Rect::new(track.x + track.w + 6., strip.y, 50., strip.h)).child(words().child(time(1.))));
                    Rect::new(strip.x + 2., strip.y, 48., strip.h)
                } else {
                    let side = 78. * there.min(1.);
                    let button = Rect::new((width - side) / 2., (height - side) / 2., side, side);
                    pieces.push(button);
                    button
                };
                let size = if video.is_some() { 24. } else { 38. * there };
                all = all
                    .child(place(button).block_mouse_except_scroll().id("play").child(icon(if plays { icons::PAUSE } else { icons::PLAY }, size)).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.start_video(&item, window, cx);
                        cx.notify();
                    })))
                    .when(state.has_failed, |all| all.child(place(Rect::new(30., height / 2. - 30., width - 60., 60.)).font_weight(FontWeight::SEMIBOLD).child("This video can\u{2019}t be played")));
            }
        }
        let strength = self.press.strength.at.clamp(0., 1.3);
        let shapes: Vec<_> = pieces
            .iter()
            .map(|piece| {
                // The pressed one swells.
                let is_pressed = self.press.piece.is_some_and(|pressed| pressed.w == piece.w && (pressed.x - piece.x).abs() < 1.);
                let by = if is_pressed { strength * 4. } else { 0. };
                GlassShape { bounds: bounds(Rect::new(piece.x - by, piece.y - by * 0.7, piece.w + by * 2., piece.h + by * 1.4)), corner_radius: px(100.), corner_smoothing: 1. }
            })
            .collect();
        let look = if is_clear { Glass::clear() } else { Glass { blur: px(7.), ..Glass::regular(true) } };
        // Pieces keep to themselves, and only reach for each other while something goes over from
        // one to the other: the drop to the round one, or the bar taking that in.
        let crosses = |there: f32| if there > 0. && there < 1. { (there * std::f32::consts::PI).sin() } else { 0. };
        let look = Glass { melt: px(12. + 32. * crosses(self.drop.at - 1.).max(crosses(self.chooses.at))), ..look };
        let glass = Glass { touch: (strength > 0.01).then_some((point(px(self.press.at.0), px(self.press.at.1)), strength.min(1.))), ..look };
        // What's at the top and what's at the bottom are glass of their own: together, all of the
        // screen between them would be read for it, too.
        let (above, below): (Vec<_>, Vec<_>) = shapes.into_iter().partition(|shape: &GlassShape| shape.bounds.center().y < px(height / 2.));
        let layer = canvas(|_, _, _| {}, move |_, _, window, _| {
            for shapes in [&above, &below].into_iter().filter(|shapes| !shapes.is_empty()) {
                window.paint_glass(shapes, glass);
            }
        })
        .absolute()
        .inset_0();
        (div().absolute().inset_0().child(layer).child(all), pieces, line)
    }

    /// What can be searched for, before anything is typed.
    fn ideas(&self, cx: &mut Context<Self>) -> Div {
        let ideas = ["Today", "Yesterday", "Videos", "Favorites"].into_iter().map(String::from).chain(self.library.albums.iter().take(10).cloned());
        div().absolute().left(px(16.)).right(px(16.)).top(px(FIRST + 66.)).flex().flex_wrap().gap(px(8.)).children(ideas.enumerate().map(|(at, idea)| {
            div().id(("idea", at)).h(px(38.)).px(px(16.)).rounded(px(19.)).bg(rgb(0x1c1c1e)).active_style(|style| style.bg(rgb(0x3a3a3c))).flex().items_center().text_size(px(15.)).child(idea.clone()).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                window.blur(cx);
                this.typed.clone().update(cx, |typed, cx| typed.set_text(&idea, cx));
                this.find(cx);
            }))
        }))
    }

    /// Takes the buttons away while a video plays, and brings them back at its end. Gives whether
    /// something moves for that.
    fn look_after_video(&mut self) -> bool {
        let State { has_ended, has_failed, .. } = self.video.as_ref().map(Video::state).unwrap_or_default();
        let (Some(video), Some(viewer)) = (&mut self.video, &mut self.viewer) else { return false };
        if !video.plays || viewer.is_closing {
            return false;
        }
        if has_ended || has_failed {
            video.plays = false;
            waykit_android::keep_awake(false);
            viewer.buttons.to = 1.;
            return true;
        }
        let hides = viewer.buttons.to > 0. && self.scrubs.is_none() && self.buttons_since.elapsed() > STAY;
        if hides {
            viewer.buttons.to = 0.;
        }
        hides
    }

    fn not_allowed(&self, cx: &mut Context<Self>) -> Div {
        div().size_full().flex().flex_col().items_center().justify_center().gap(px(18.)).px(px(40.)).text_center().child(title("Your photos")).child(div().text_color(rgba(0xebebf5b3)).child("Waylary needs your permission to show them. They stay on this phone: it has no access to the internet.")).child(
            div().id("allow").h(px(54.)).px(px(34.)).rounded(px(27.)).bg(rgb(0x006feb)).active_style(|style| style.bg(rgb(0x005cc4))).flex().items_center().font_weight(FontWeight::SEMIBOLD).child("Allow").on_click(cx.listener(|this, _: &ClickEvent, _, _| this.phone.ask())),
        )
    }
}

impl Render for Waylary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t0 = Instant::now();
        let mut moves = self.step();
        if std::mem::take(&mut self.is_stale) {
            self.fill_all(cx);
        }
        moves |= self.look_after_video();
        let opens = self.viewer.as_ref().is_some_and(|viewer| moves && (viewer.dark.at < 1. || viewer.aside.at != 0.));
        self.pictures.begin(opens);
        let base = div().size_full().relative().overflow_hidden().bg(rgb(0)).text_color(rgb(LABEL)).text_size(px(17.)).line_height(px(22.));
        if self.allowed == Some(false) {
            return base.child(self.not_allowed(cx));
        }
        // Under an open photo there's nothing to see, and a video needs the time.
        let is_covered = self.viewer.as_ref().is_some_and(|viewer| viewer.dark.at >= 1. && !viewer.is_closing);
        let t1 = Instant::now();
        let mut wanted = Vec::new();
        let mut pages = Vec::new();
        let turn = self.turn;
        let (width, scale) = (f32::from(window.viewport_size().width), window.scale_factor());
        // On whole pixels: text between two would shimmer.
        let whole = |length: f32| px((length * scale).round() / scale);
        for place in std::iter::once(self.place).chain(turn.map(|(from, _)| from)).filter(|_| !is_covered) {
            let (page, heading) = match place {
                Place::Albums => (self.albums_page(window, &mut wanted, cx), "Albums".to_string()),
                Place::Library | Place::Album | Place::Search => {
                    let mut grid = match place {
                        Place::Search => std::mem::take(&mut self.found),
                        Place::Album => {
                            let Some(grid) = self.album.take() else { continue };
                            grid
                        }
                        _ => std::mem::take(&mut self.home),
                    };
                    let (page, appearing) = self.grid_page(&mut grid, window, &mut wanted, cx);
                    moves |= appearing;
                    let is_empty = self.is_loaded && grid.photos.is_empty();
                    let heading = match grid.shows {
                        Shows::All => "Library".to_string(),
                        Shows::Album(album) => self.library.albums.get(album).cloned().unwrap_or_default(),
                        Shows::Favorites => "Favorites".into(),
                        Shows::Found => "Search".into(),
                    };
                    match place {
                        Place::Search => self.found = grid,
                        Place::Album => self.album = Some(grid),
                        _ => self.home = grid,
                    }
                    let is_blank = place == Place::Search && self.typed.read(cx).is_empty(cx);
                    let says = if place == Place::Search { "Nothing found" } else { "No photos yet" };
                    (
                        page.when(is_empty && !is_blank, |page| page.child(div().absolute().inset_0().flex().items_center().justify_center().text_color(rgba(0xebebf5b3)).child(says)))
                            .when(is_blank, |page| page.child(self.ideas(cx))),
                        heading,
                    )
                }
            };
            // The page further on lies over the other, which moves off a little and dims.
            let (left, dim, is_upper) = match turn {
                None => (0., 0., true),
                Some((from, come)) => {
                    let other = if place == from { self.place } else { from };
                    let there = if place == from { 1. - come.at } else { come.at };
                    if place > other { (width * (1. - there), 0., true) } else { (-0.3 * width * (1. - there), 0.5 * (1. - there), false) }
                }
            };
            let page = div().absolute().top_0().left(whole(left)).size_full().overflow_hidden().bg(rgb(0)).child(page).child(shade()).child(title(heading).absolute().left(px(18.)).top(px(50.)).right(px(110.)).truncate()).when(place == Place::Search, |page| page.child(div().absolute().left(px(16.)).right(px(16.)).top(px(FIRST - 2.)).child(self.typed.clone()))).when(dim > 0., |page| page.child(div().absolute().inset_0().bg(rgba((dim * 255.) as u32))));
            if is_upper { pages.push(page) } else { pages.insert(0, page) }
        }
        let open = self.open_photo(window, &mut wanted, cx).map(|(open, appearing)| {
            moves |= appearing;
            open
        });
        let (glass, pieces, line) = self.glass(window, cx);
        let t2 = Instant::now();
        moves |= self.pictures.end(wanted, window, cx);
        if t0.elapsed().as_millis() > 9 {
            log::debug!("slow making: begin {:?}, pages {:?}, end {:?}", t1 - t0, t2 - t1, t2.elapsed());
        }
        if moves {
            window.request_animation_frame();
        }
        let (this, holds) = (cx.entity().downgrade(), cx.entity().downgrade());
        base.children(pages)
            // Nothing is pressed while pages move.
            .when(turn.is_some(), |all| all.child(div().id("moving").absolute().inset_0().occlude()))
            .children(open)
            .child(glass)
            .child(
                canvas(|_, _, _| {}, move |_, _, window, _| {
                    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                        if phase == gpui::DispatchPhase::Capture {
                            holds.update(cx, |this, cx| this.held(event, window, cx)).ok();
                        }
                    });
                    window.on_mouse_event(move |event: &TouchEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Capture {
                            this.update(cx, |this, cx| this.touched(event, &pieces, line, cx)).ok();
                        }
                    });
                })
                .absolute()
                .size_0(),
            )
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("waylary"));
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));
    let phone = Phone(app.clone());
    gpui::Application::with_platform(Rc::new(AndroidPlatform::new(app))).run(|cx: &mut App| {
        Theme::black().apply(cx);
        let opened = cx.open_window(WindowOptions::default(), |window, cx| cx.new(|cx| Waylary::new(phone, window, cx)));
        if let Err(error) = opened {
            log::error!("a window can't be opened: {error:#}");
        }
    });
    // Android may start the app again in what's left of this one, which has things made only once.
    std::process::exit(0);
}

