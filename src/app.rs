//! The screens: the library, the albums, and a photo over all of it.

use crate::{
    android::{self, Given, Item, Kind, Library, Phone},
    icons,
    layout::Layout,
    motion::{GAP, Rect, Spring, Viewer},
    pictures::{Pictures, Want},
};
use futures::StreamExt;
use gpui::{Bounds, Glass, GlassShape, PinchEvent, RenderImage, ScrollDelta, ScrollHandle, ScrollWheelEvent, SharedString, TouchEvent, TouchPhase, canvas, point, size, svg};
use std::{rc::Rc, sync::Arc, time::Instant};
use waykit::{App, ClickEvent, Context, Div, FontWeight, IntoElement, Render, Stateful, Theme, Window, WindowOptions, div, prelude::*, px, rgb, rgba};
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

/// Where the person is, from left to right as pages lie beside each other.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Place {
    Library,
    Albums,
    /// In one of them.
    Album,
}

/// A grid of photos: the library, or an album.
#[derive(Default)]
struct Grid {
    album: Option<usize>,
    /// Which of the library's.
    photos: Vec<usize>,
    layout: Layout,
    laid_out: Option<f32>,
    scroll: ScrollHandle,
}

impl Grid {
    fn new(album: Option<usize>, library: &Library) -> Self {
        let mut grid = Self { album, ..Self::default() };
        grid.fill(library);
        grid
    }

    fn fill(&mut self, library: &Library) {
        self.photos = (0..library.items.len()).filter(|at| self.album.is_none_or(|album| library.items[*at].album == album)).collect();
        self.laid_out = None;
    }

    fn lay_out(&mut self, library: &Library, width: f32) {
        if self.laid_out.replace(width) != Some(width) {
            let days: Vec<_> = self.photos.iter().map(|at| library.items[*at].day).collect();
            self.layout = Layout::new(&days, width);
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
    albums_scroll: ScrollHandle,
    pictures: Pictures,
    viewer: Option<Viewer>,
    /// The finger's latest ways, to know how fast it lets go.
    dragged: bool,
    press: Press,
    /// Where the drop on the bar is: 0 at the library, 1 at the albums.
    drop: Spring,
    last_step: Option<Instant>,
}

impl Waylary {
    fn new(phone: Phone, cx: &mut Context<Self>) -> Self {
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
            albums_scroll: ScrollHandle::new(),
            pictures,
            viewer: None,
            dragged: false,
            press: Press { piece: None, at: (0., 0.), strength: Spring::new(0., 18., 0.6) },
            drop: Spring::new(0., 17., 0.72),
            last_step: None,
        }
    }

    fn given(&mut self, given: Given, cx: &mut Context<Self>) {
        match given {
            Given::Allowed(yes) => self.allowed = Some(yes),
            Given::Library(library) => {
                // The open photo stays open, wherever it is now.
                let open = self.viewer.as_ref().and_then(|viewer| Some(self.item(viewer.index)?.id));
                let album = self.album.as_ref().and_then(|grid| self.library.albums.get(grid.album?).cloned());
                self.library = library;
                self.is_loaded = true;
                self.home.fill(&self.library);
                // Albums can have gone, and others have come before it.
                match (&mut self.album, album.and_then(|name| self.library.albums.iter().position(|other| *other == name))) {
                    (Some(grid), Some(at)) => {
                        grid.album = Some(at);
                        grid.fill(&self.library);
                    }
                    (Some(_), None) => {
                        (self.album, self.turn, self.viewer) = (None, None, None);
                        self.place = Place::Albums;
                    }
                    _ => {}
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

    /// The photos that are on this page, or were on the one before.
    fn grid(&self) -> &Grid {
        self.album.as_ref().filter(|_| self.place == Place::Album).unwrap_or(&self.home)
    }

    fn item(&self, at: usize) -> Option<&Item> {
        self.library.items.get(*self.grid().photos.get(at)?)
    }

    fn back(&mut self) {
        if self.viewer.as_ref().is_some_and(|viewer| !viewer.is_closing) {
            self.close();
        } else {
            match self.place {
                Place::Album => self.go(Place::Albums),
                Place::Albums => self.go(Place::Library),
                Place::Library => self.phone.leave(),
            }
        }
    }

    fn go(&mut self, to: Place) {
        if to == self.place {
            // Pressed again, it goes to the top.
            let scroll = if to == Place::Albums { &self.albums_scroll } else { &self.grid().scroll };
            scroll.set_offset(point(px(0.), px(0.)));
            return;
        }
        let from = std::mem::replace(&mut self.place, to);
        self.drop.to = if to == Place::Library { 0. } else { 1. };
        // Turned around halfway, it goes back from where it is.
        let come = match self.turn.take() {
            Some((leaving, come)) if leaving == to => Spring { at: 1. - come.at, speed: -come.speed, ..come },
            _ => Spring::new(0., 14., 1.),
        };
        self.turn = Some((from, Spring { to: 1., ..come }));
    }

    fn close(&mut self) {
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
        let mut moves = !self.drop.settle(0.002);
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
            if !viewer.is_gone() {
                self.viewer = Some(viewer);
            }
        }
        if !moves {
            self.last_step = None;
        }
        moves
    }

    fn touched(&mut self, event: &TouchEvent, pieces: &[Rect], cx: &mut Context<Self>) {
        let at = (f32::from(event.position.x), f32::from(event.position.y));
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

// Drawing.

fn bounds(rect: Rect) -> Bounds<gpui::Pixels> {
    Bounds::new(point(px(rect.x), px(rect.y)), size(px(rect.w), px(rect.h)))
}

fn icon(data: &'static [u8], length: f32) -> impl IntoElement {
    svg().data(data).size(px(length)).text_color(rgb(LABEL))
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
        let is_here = grid.album.is_some() == (self.place == Place::Album);
        let open = self.viewer.as_ref().filter(|_| is_here).map(|viewer| viewer.index);
        for at in seen {
            let (place, item) = (grid.layout.places[at], self.library.items[grid.photos[at]].clone());
            let kind = Self::small(place.w, scale);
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
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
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
            .id(if grid.album.is_some() { "album" } else { "library" })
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
        let covers: Vec<_> = self.library.albums.iter().enumerate().filter_map(|(album, name)| Some((album, name.clone(), self.library.items.iter().find(|item| item.album == album)?.clone()))).collect();
        let cards: Vec<_> = covers
            .into_iter()
            .map(|(album, name, cover)| {
                wanted.push(Pictures::want(&cover, Kind::Small(640)));
                let picture = self.pictures.get((cover.id, Kind::Small(640)));
                div()
                    .id(("album", album))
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
                        this.album = Some(Grid::new(Some(album), &this.library));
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
                .child(canvas(|_, _, _| {}, move |_, _, window, _| drawn.iter().rev().for_each(|(image, rect, there)| paint(window, image, *rect, (1. - dark) * 10., *there))).size_full())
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
        // The first step of a glide says how fast the finger was. From there the springs go on.
        let speed = if window.is_gliding() { window.glide_speed().map(|speed| (f32::from(speed.x), f32::from(speed.y))) } else { None };
        if let Some(speed) = speed {
            window.stop_gliding();
            if std::mem::take(&mut self.dragged) && viewer.let_go(speed) {
                self.close();
            }
        } else if is_over {
            if std::mem::take(&mut self.dragged) && viewer.let_go((0., 0.)) {
                self.close();
            }
        } else if x != 0. || y != 0. {
            self.dragged = true;
            viewer.drag(x, y);
        }
    }

    /// Glass, what's on it, and its pieces for the finger. All pieces are one glass: those that
    /// come close flow together.
    fn glass(&mut self, window: &Window, cx: &mut Context<Self>) -> (Div, Vec<Rect>) {
        let room = window.viewport_size();
        let (width, height) = (f32::from(room.width), f32::from(room.height));
        let there = self.viewer.as_ref().map_or(0., |viewer| viewer.buttons.at);
        let mut all = div().absolute().inset_0();
        let (mut pieces, mut is_clear) = (Vec::new(), false);
        // The bar leaves downward as a photo opens, and its buttons come in from both sides.
        let bar = Rect::new((width - TAB * 2. - 8.) / 2., height - UP - BAR + self.viewer.as_ref().map_or(0., |viewer| viewer.dark.at) * (BAR + UP + 24.), TAB * 2. + 8., BAR);
        if bar.y < height {
            pieces.push(bar);
            // The drop stretches with its speed, and gets thinner for it.
            let stretch = (self.drop.speed.abs() * 3.2).min(26.);
            let drop = Rect::new(bar.x + 4. + self.drop.at * TAB - stretch / 2., bar.y + 4. + stretch * 0.1, TAB + stretch, BAR - 8. - stretch * 0.2);
            all = all.child(div().absolute().left(px(drop.x)).top(px(drop.y)).w(px(drop.w)).h(px(drop.h)).rounded(px(drop.h / 2.)).bg(rgba(0xffffff30)));
            for (at, (place, data, name)) in [(Place::Library, icons::LIBRARY, "Library"), (Place::Albums, icons::ALBUMS, "Albums")].into_iter().enumerate() {
                all = all.child(
                    div().id(name).absolute().left(px(bar.x + 4. + TAB * at as f32)).top(px(bar.y + 4.)).w(px(TAB)).h(px(BAR - 8.)).flex().flex_col().items_center().justify_center().gap(px(1.)).text_size(px(11.)).line_height(px(14.)).font_weight(FontWeight::SEMIBOLD).child(icon(data, 23.)).child(name).occlude().on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.go(place);
                        cx.notify();
                    })),
                );
            }
        }
        if there > 0.01
            && let Some(item) = self.viewer.as_ref().and_then(|viewer| self.item(viewer.index)).cloned()
        {
            is_clear = true;
            let (above, below) = (50. - (1. - there) * 110., height - UP - 64. + (1. - there) * 110.);
            let (back, date, tools) = (Rect::new(14., above, 50., 50.), Rect::new(width / 2. - 92., above, 184., 50.), Rect::new(width / 2. - 70., below, 140., 64.));
            pieces.extend([back, date, tools]);
            let place = |rect: Rect| div().absolute().left(px(rect.x)).top(px(rect.y)).w(px(rect.w)).h(px(rect.h)).flex().items_center().justify_center().occlude();
            let (shared, thrown) = (item.clone(), item.clone());
            all = all
                .child(place(back).id("back").child(icon(icons::BACK, 26.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close();
                    cx.notify();
                })))
                .child(place(date).flex_col().text_size(px(15.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).child(div().max_w_full().px(px(12.)).truncate().child(self.library.days[item.day].clone())).child(div().text_size(px(12.)).line_height(px(15.)).child(item.time.clone())))
                .child(place(tools).children([
                    div().id("share").w(px(66.)).h(px(56.)).flex().items_center().justify_center().child(icon(icons::SHARE, 25.)).on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.phone.share(&shared))),
                    div().id("trash").w(px(66.)).h(px(56.)).flex().items_center().justify_center().child(icon(icons::TRASH, 25.)).on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.phone.trash(&thrown))),
                ]));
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
        let glass = Glass { touch: (strength > 0.01).then_some((point(px(self.press.at.0), px(self.press.at.1)), strength.min(1.))), ..look };
        let layer = canvas(|_, _, _| {}, move |_, _, window, _| window.paint_glass(&shapes, glass)).absolute().inset_0();
        (div().absolute().inset_0().child(layer).child(all), pieces)
    }

    fn not_allowed(&self, cx: &mut Context<Self>) -> Div {
        div().size_full().flex().flex_col().items_center().justify_center().gap(px(18.)).px(px(40.)).text_center().child(title("Your photos")).child(div().text_color(rgba(0xebebf5b3)).child("Waylary needs your permission to show them. They stay on this phone: it has no access to the internet.")).child(
            div().id("allow").h(px(54.)).px(px(34.)).rounded(px(27.)).bg(rgb(0x006feb)).active_style(|style| style.bg(rgb(0x005cc4))).flex().items_center().font_weight(FontWeight::SEMIBOLD).child("Allow").on_click(cx.listener(|this, _: &ClickEvent, _, _| this.phone.ask())),
        )
    }
}

impl Render for Waylary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut moves = self.step();
        let opens = self.viewer.as_ref().is_some_and(|viewer| moves && (viewer.dark.at < 1. || viewer.aside.at != 0.));
        moves |= self.pictures.begin(opens);
        let base = div().size_full().relative().overflow_hidden().bg(rgb(0)).text_color(rgb(LABEL)).text_size(px(17.)).line_height(px(22.));
        if self.allowed == Some(false) {
            return base.child(self.not_allowed(cx));
        }
        let mut wanted = Vec::new();
        let mut pages = Vec::new();
        let turn = self.turn;
        let (width, scale) = (f32::from(window.viewport_size().width), window.scale_factor());
        // On whole pixels: text between two would shimmer.
        let whole = |length: f32| px((length * scale).round() / scale);
        for place in std::iter::once(self.place).chain(turn.map(|(from, _)| from)) {
            let (page, heading) = match place {
                Place::Albums => (self.albums_page(window, &mut wanted, cx), "Albums".to_string()),
                Place::Library | Place::Album => {
                    let is_album = place == Place::Album;
                    let Some(mut grid) = (if is_album { self.album.take() } else { Some(std::mem::take(&mut self.home)) }) else { continue };
                    let (page, appearing) = self.grid_page(&mut grid, window, &mut wanted, cx);
                    moves |= appearing;
                    let is_empty = self.is_loaded && grid.photos.is_empty();
                    let heading = grid.album.and_then(|album| self.library.albums.get(album)).cloned().unwrap_or_else(|| "Library".into());
                    if is_album { self.album = Some(grid) } else { self.home = grid }
                    (page.when(is_empty, |page| page.child(div().absolute().inset_0().flex().items_center().justify_center().text_color(rgba(0xebebf5b3)).child("No photos yet"))), heading)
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
            let page = div().absolute().top_0().left(whole(left)).size_full().overflow_hidden().bg(rgb(0)).child(page).child(shade()).child(title(heading).absolute().left(px(18.)).top(px(50.)).right(px(18.)).truncate()).when(dim > 0., |page| page.child(div().absolute().inset_0().bg(rgba((dim * 255.) as u32))));
            if is_upper { pages.push(page) } else { pages.insert(0, page) }
        }
        let open = self.open_photo(window, &mut wanted, cx).map(|(open, appearing)| {
            moves |= appearing;
            open
        });
        let (glass, pieces) = self.glass(window, cx);
        self.pictures.end(wanted, window, cx);
        if moves {
            window.request_animation_frame();
        }
        let this = cx.entity().downgrade();
        base.children(pages)
            // Nothing is pressed while pages move.
            .when(turn.is_some(), |all| all.child(div().id("moving").absolute().inset_0().occlude()))
            .children(open)
            .child(glass)
            .child(
                canvas(|_, _, _| {}, move |_, _, window, _| {
                    window.on_mouse_event(move |event: &TouchEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Capture {
                            this.update(cx, |this, cx| this.touched(event, &pieces, cx)).ok();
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
        let opened = cx.open_window(WindowOptions::default(), |_, cx| cx.new(|cx| Waylary::new(phone, cx)));
        if let Err(error) = opened {
            log::error!("a window can't be opened: {error:#}");
        }
    });
    // Android may start the app again in what's left of this one, which has things made only once.
    std::process::exit(0);
}

