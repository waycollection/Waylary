//! How things move: on springs that can be caught, turned around or let go at any moment. Nothing
//! here draws, so all of it can be tried without a phone.

/// Where a number is on its way to where it should be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub at: f32,
    pub speed: f32,
    pub to: f32,
    /// How quickly it gets there: about there after 5 / stiffness seconds.
    pub stiffness: f32,
    /// 1 stops right there; less swings past it a little.
    pub damping: f32,
}

impl Spring {
    pub const fn new(at: f32, stiffness: f32, damping: f32) -> Self {
        Self { at, speed: 0., to: at, stiffness, damping }
    }

    /// Holds it there, as a finger does.
    pub fn hold(&mut self, at: f32) {
        (self.at, self.to, self.speed) = (at, at, 0.);
    }

    /// It's the same however the time is cut into frames.
    pub fn step(&mut self, seconds: f32) {
        let (away, w) = (self.at - self.to, self.stiffness);
        if self.damping >= 1. {
            let (rest, fall) = (self.speed + w * away, (-w * seconds).exp());
            self.at = self.to + (away + rest * seconds) * fall;
            self.speed = (rest - w * (away + rest * seconds)) * fall;
        } else {
            let z = self.damping;
            let swing = w * (1. - z * z).sqrt();
            let (sin, cos) = (swing * seconds).sin_cos();
            let (rest, fall) = ((self.speed + z * w * away) / swing, (-z * w * seconds).exp());
            self.at = self.to + (away * cos + rest * sin) * fall;
            self.speed = ((rest * swing - z * w * away) * cos - (away * swing + z * w * rest) * sin) * fall;
        }
    }

    /// Goes there at once if it's as good as there. Gives whether it is.
    pub fn settle(&mut self, close: f32) -> bool {
        let is_there = (self.at - self.to).abs() < close && self.speed.abs() < close * 12.;
        if is_there {
            self.hold(self.to);
        }
        is_there
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn middle(&self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }

    /// The largest place in this one for something of that shape.
    pub fn fit(&self, (width, height): (f32, f32)) -> Rect {
        let scale = (self.w / width.max(1.)).min(self.h / height.max(1.));
        self.around(width * scale, height * scale)
    }

    /// The smallest place of that shape that covers all of this one.
    pub fn cover(&self, (width, height): (f32, f32)) -> Rect {
        let scale = (self.w / width.max(1.)).max(self.h / height.max(1.));
        self.around(width * scale, height * scale)
    }

    fn around(&self, w: f32, h: f32) -> Rect {
        let (x, y) = self.middle();
        Rect::new(x - w / 2., y - h / 2., w, h)
    }

    /// Larger or smaller, with the point `about` staying where it is.
    pub fn scaled(&self, by: f32, about: (f32, f32)) -> Rect {
        Rect::new(about.0 + (self.x - about.0) * by, about.1 + (self.y - about.1) * by, self.w * by, self.h * by)
    }

    pub fn moved(&self, x: f32, y: f32) -> Rect {
        Rect::new(self.x + x, self.y + y, self.w, self.h)
    }

    /// Brought back so that no more of the room is left empty than has to be.
    fn within(&self, room: &Rect) -> Rect {
        let side = |at: f32, length: f32, start: f32, space: f32| if length <= space { start + (space - length) / 2. } else { at.clamp(start + space - length, start) };
        Rect::new(side(self.x, self.w, room.x, room.w), side(self.y, self.h, room.y, room.h), self.w, self.h)
    }
}

/// What a finger does with the open photo.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pull {
    /// To the photo beside it.
    Aside,
    /// Down and away, back to the library.
    Away,
    /// Around in a photo that's larger than the screen.
    Around,
}

/// The open photo. It's one rectangle on springs: opening, pulling and zooming only change where
/// that wants to be, so each can take over from any other in the middle.
#[derive(Clone, Debug)]
pub struct Viewer {
    pub index: usize,
    count: usize,
    room: Rect,
    /// Its shape: width and height.
    shape: (f32, f32),
    sides: [Spring; 4],
    /// How dark it is behind: 1 hides the library.
    pub dark: Spring,
    /// How far all photos are moved aside.
    pub aside: Spring,
    /// How much of the buttons is there.
    pub buttons: Spring,
    pull: Option<Pull>,
    /// Where the finger went in all, since it began.
    pulled: (f32, f32),
    pub is_closing: bool,
    pinching: bool,
}

/// Between two photos.
pub const GAP: f32 = 18.;
/// From which speed letting go is a flick, in points a second.
const FLICK: f32 = 90.;
/// How far a photo can be pinched larger than it fits.
const MOST_ZOOM: f32 = 6.;

impl Viewer {
    /// Opens a photo from its place in the library.
    pub fn open(index: usize, count: usize, from: Rect, room: Rect, shape: (f32, f32)) -> Self {
        let side = |at| Spring::new(at, 15., 1.);
        let mut viewer = Self {
            index,
            count,
            room,
            shape,
            sides: [side(from.x), side(from.y), side(from.w), side(from.h)],
            dark: Spring::new(0., 16., 1.),
            aside: Spring::new(0., 15., 1.),
            buttons: Spring::new(0., 14., 0.8),
            pull: None,
            pulled: (0., 0.),
            is_closing: false,
            pinching: false,
        };
        viewer.go(room.fit(shape));
        (viewer.dark.to, viewer.buttons.to) = (1., 1.);
        viewer
    }

    pub fn rect(&self) -> Rect {
        let [x, y, w, h] = self.sides.map(|side| side.at);
        Rect::new(x, y, w.max(1.), h.max(1.))
    }

    fn target(&self) -> Rect {
        let [x, y, w, h] = self.sides.map(|side| side.to);
        Rect::new(x, y, w, h)
    }

    fn go(&mut self, to: Rect) {
        for (side, to) in self.sides.iter_mut().zip([to.x, to.y, to.w, to.h]) {
            side.to = to;
        }
    }

    fn hold(&mut self, at: Rect) {
        for (side, at) in self.sides.iter_mut().zip([at.x, at.y, at.w, at.h]) {
            side.hold(at);
        }
    }

    /// Where photos fit when nothing is done to them.
    pub fn fitted(&self, shape: (f32, f32)) -> Rect {
        self.room.fit(shape)
    }

    pub fn is_zoomed(&self) -> bool {
        self.target().w > self.fitted(self.shape).w * 1.02
    }

    /// The library changed around it: it's another one of so many now.
    pub fn is_at(&mut self, index: usize, count: usize) {
        (self.index, self.count) = (index, count);
    }

    /// Closes it into its place in the library.
    pub fn close(&mut self, into: Rect) {
        self.is_closing = true;
        self.pull = None;
        self.go(into);
        (self.dark.to, self.buttons.to, self.aside.to) = (0., 0., 0.);
    }

    /// A finger moved by that much since the last time.
    pub fn drag(&mut self, x: f32, y: f32) {
        if self.is_closing || self.pinching {
            return;
        }
        let pull = *self.pull.get_or_insert(if self.is_zoomed() {
            Pull::Around
        } else if x.abs() > y.abs() {
            Pull::Aside
        } else {
            Pull::Away
        });
        self.pulled = (self.pulled.0 + x, self.pulled.1 + y);
        match pull {
            Pull::Aside => {
                // Past the first and the last it follows less.
                let is_end = self.aside.at + x > 0. && self.index == 0 || self.aside.at + x < 0. && self.index + 1 == self.count;
                self.aside.hold(self.aside.at + if is_end { x * 0.35 } else { x });
            }
            Pull::Away => {
                let far = (self.pulled.1.max(0.) / self.room.h).min(1.);
                let fitted = self.fitted(self.shape);
                let (_, middle) = fitted.middle();
                let up = self.pulled.1.min(0.) * 0.35;
                self.hold(fitted.scaled(1. - far * 0.55, (self.room.w / 2., middle)).moved(self.pulled.0, self.pulled.1.max(0.) + up));
                self.dark.hold((1. - far * 1.7).max(0.));
                self.buttons.to = if far > 0.03 { 0. } else { 1. };
            }
            Pull::Around => {
                let rect = self.rect().moved(x, y);
                let back = rect.within(&self.room);
                // Past an edge it follows less.
                let slow = |went: f32, at: f32, back: f32| if (at - back).abs() > 0.5 { went * 0.4 } else { went };
                self.hold(self.rect().moved(slow(x, rect.x, back.x), slow(y, rect.y, back.y)));
            }
        }
    }

    /// The finger let go at that speed, in points a second. Gives whether the photo should close:
    /// into where is for the library to say.
    pub fn let_go(&mut self, speed: (f32, f32)) -> bool {
        let pulled = std::mem::take(&mut self.pulled);
        match self.pull.take() {
            Some(Pull::Aside) => {
                let step = self.room.w + GAP;
                // A flick is enough, however short: it's the way it goes that says what's meant. And
                // one the other way means to stay.
                let way = if speed.0.abs() > FLICK { speed.0 } else { self.aside.at.signum() * (self.aside.at.abs() - step * 0.45).max(0.) };
                let by = if way < 0. && self.aside.at < 0. && self.index + 1 < self.count {
                    1
                } else if way > 0. && self.aside.at > 0. && self.index > 0 {
                    -1
                } else {
                    0
                };
                (self.aside.speed, self.aside.to) = (speed.0, -step * by as f32);
                false
            }
            Some(Pull::Away) => {
                if pulled.1 > self.room.h * 0.16 || speed.1 > 650. && pulled.1 > 0. {
                    self.sides[0].speed = speed.0;
                    self.sides[1].speed = speed.1;
                    return true;
                }
                self.go(self.fitted(self.shape));
                (self.dark.to, self.buttons.to) = (1., 1.);
                false
            }
            Some(Pull::Around) => {
                // It goes on a little, as if thrown.
                let to = self.rect().moved(speed.0 * 0.16, speed.1 * 0.16).within(&self.room);
                self.go(to);
                (self.sides[0].speed, self.sides[1].speed) = speed;
                false
            }
            None => false,
        }
    }

    /// Two fingers around `about` made it that much larger: 0.1 is a tenth.
    pub fn pinch(&mut self, by: f32, about: (f32, f32)) {
        if self.is_closing {
            return;
        }
        self.pinching = true;
        self.pull = None;
        let (rect, fitted) = (self.rect(), self.fitted(self.shape));
        let zoom = rect.w / fitted.w;
        // Past the smallest and the largest it follows less.
        let by = if zoom < 1. && by < 0. || zoom > MOST_ZOOM && by > 0. { by * 0.35 } else { by };
        self.hold(rect.scaled((1. + by).max(0.2), about));
        self.buttons.to = if by > 0. && zoom > 1.05 { 0. } else { self.buttons.to };
    }

    /// The fingers let go. Gives whether it was pinched so small that it should close.
    pub fn end_pinch(&mut self) -> bool {
        if !std::mem::take(&mut self.pinching) {
            return false;
        }
        let (rect, fitted) = (self.rect(), self.fitted(self.shape));
        let zoom = rect.w / fitted.w;
        if zoom < 0.72 {
            return true;
        }
        if zoom <= 1.03 {
            self.go(fitted);
            self.buttons.to = 1.;
        } else {
            let right = (MOST_ZOOM / zoom).min(1.);
            self.go(rect.scaled(right, (self.room.w / 2., self.room.h / 2.)).within(&self.room));
        }
        false
    }

    /// Two taps: larger around there, or back.
    pub fn zoom(&mut self, about: (f32, f32)) {
        let fitted = self.fitted(self.shape);
        if self.is_zoomed() {
            self.go(fitted);
            self.buttons.to = 1.;
        } else {
            // At least twice, and enough to fill the screen.
            let fill = (self.room.w / fitted.w).max(self.room.h / fitted.h);
            self.go(fitted.scaled(fill.max(2.2), about).within(&self.room));
            self.buttons.to = 0.;
        }
    }

    /// Moves everything on. `shape_of` gives the shape of another photo when it's that one's turn.
    /// Gives whether anything still moves.
    pub fn step(&mut self, seconds: f32, shape_of: impl Fn(usize) -> (f32, f32)) -> bool {
        for spring in self.sides.iter_mut().chain([&mut self.dark, &mut self.aside, &mut self.buttons]) {
            spring.step(seconds);
        }
        let step = self.room.w + GAP;
        // More than half on the way to the next one, that's the open one from then on.
        if self.pull != Some(Pull::Aside) && self.aside.to != 0. && self.aside.at.abs() > step * 0.5 {
            let by = -self.aside.to.signum();
            self.index = (self.index as f32 + by) as usize;
            self.shape = shape_of(self.index);
            self.hold(self.fitted(self.shape));
            self.aside.at += by * step;
            self.aside.to = 0.;
        }
        let mut is_still = self.aside.settle(0.06);
        is_still &= self.dark.settle(0.004);
        is_still &= self.buttons.settle(0.004);
        for side in &mut self.sides {
            // Finer than a pixel, or the last bit would show as a jump.
            is_still &= side.settle(0.06);
        }
        !is_still
    }

    /// Whether it's closed all the way.
    pub fn is_gone(&self) -> bool {
        self.is_closing && self.dark.at < 0.01 && self.sides.iter().all(|side| (side.at - side.to).abs() < 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Rect = Rect::new(0., 0., 390., 844.);
    const CELL: Rect = Rect::new(130., 400., 128., 128.);
    const WIDE: (f32, f32) = (4000., 3000.);

    fn opened(index: usize) -> Viewer {
        let mut viewer = Viewer::open(index, 5, CELL, ROOM, WIDE);
        run(&mut viewer, 1.5);
        viewer
    }

    fn run(viewer: &mut Viewer, seconds: f32) {
        for _ in 0..(seconds * 90.) as usize {
            viewer.step(1. / 90., |_| WIDE);
        }
    }

    fn near(one: Rect, other: Rect) -> bool {
        [one.x - other.x, one.y - other.y, one.w - other.w, one.h - other.h].iter().all(|off| off.abs() < 1.)
    }

    #[test]
    fn springs_are_the_same_at_any_frame_rate() {
        for damping in [1., 0.7] {
            let mut slow = Spring::new(0., 15., damping);
            (slow.to, slow.speed) = (100., 300.);
            let mut fast = slow;
            (0..12).for_each(|_| slow.step(1. / 60.));
            (0..24).for_each(|_| fast.step(1. / 120.));
            assert!((slow.at - fast.at).abs() < 0.05 && (slow.speed - fast.speed).abs() < 0.5, "{slow:?} {fast:?}");
        }
    }

    #[test]
    fn it_grows_from_its_cell_and_goes_back() {
        let mut viewer = Viewer::open(2, 5, CELL, ROOM, WIDE);
        assert_eq!(viewer.rect(), CELL);
        run(&mut viewer, 1.5);
        assert!(near(viewer.rect(), ROOM.fit(WIDE)));
        assert_eq!(viewer.dark.at, 1.);
        viewer.close(CELL);
        run(&mut viewer, 1.5);
        assert!(viewer.is_gone() && near(viewer.rect(), CELL));
    }

    #[test]
    fn caught_while_opening_it_does_not_jump() {
        let mut viewer = Viewer::open(2, 5, CELL, ROOM, WIDE);
        run(&mut viewer, 0.08);
        let before = viewer.rect();
        viewer.close(CELL);
        viewer.step(1. / 90., |_| WIDE);
        let after = viewer.rect();
        assert!((before.w - after.w).abs() < 25., "{before:?} {after:?}");
    }

    #[test]
    fn pulled_down_far_or_fast_it_closes() {
        for (way, speed, closes) in [(30., 0., false), (30., 900., true), (220., 0., true), (-200., 0., false)] {
            let mut viewer = opened(2);
            (0..10).for_each(|_| viewer.drag(0., way / 10.));
            assert_eq!(viewer.let_go((0., speed)), closes, "{way} at {speed}");
            if !closes {
                run(&mut viewer, 1.5);
                assert!(near(viewer.rect(), ROOM.fit(WIDE)));
            }
        }
    }

    #[test]
    fn swiped_it_goes_one_on_and_not_past_the_ends() {
        for (start, way, speed, end) in [(2, -300., 0., 3), (2, 300., 0., 1), (2, -40., -1500., 3), (2, -40., 0., 2), (2, -14., -160., 3), (2, 14., 160., 1), (2, -250., 400., 2), (0, 300., 2000., 0), (4, -300., -2000., 4)] {
            let mut viewer = opened(start);
            (0..10).for_each(|_| viewer.drag(way / 10., 0.));
            assert!(!viewer.let_go((speed, 0.)));
            run(&mut viewer, 2.);
            assert_eq!((viewer.index, viewer.aside.at), (end, 0.), "from {start} by {way} at {speed}");
        }
    }

    #[test]
    fn zoomed_it_moves_around_but_leaves_no_edge_open() {
        let mut viewer = opened(1);
        viewer.zoom((100., 420.));
        run(&mut viewer, 1.5);
        assert!(viewer.is_zoomed());
        (0..60).for_each(|_| viewer.drag(40., 10.));
        assert!(!viewer.let_go((900., 0.)));
        run(&mut viewer, 2.);
        let rect = viewer.rect();
        assert!(rect.x <= 1. && rect.x + rect.w >= ROOM.w - 1., "{rect:?}");
        assert_eq!(viewer.index, 1);
        viewer.zoom((100., 420.));
        run(&mut viewer, 1.5);
        assert!(near(viewer.rect(), ROOM.fit(WIDE)));
    }

    #[test]
    fn pinched_small_it_closes_and_a_little_it_comes_back() {
        for (by, closes) in [(-0.02, false), (-0.12, true)] {
            let mut viewer = opened(1);
            (0..12).for_each(|_| viewer.pinch(by, (195., 420.)));
            assert_eq!(viewer.end_pinch(), closes, "{by}: {:?}", viewer.rect());
        }
    }
}
