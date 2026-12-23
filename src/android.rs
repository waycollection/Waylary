//! What Waylary asks Android for, and what Android gives it.

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};
use waykit_android::{
    AndroidApp, java,
    jni::{
        JNIEnv,
        errors::Result,
        objects::{JByteBuffer, JClass, JIntArray, JLongArray, JObjectArray, JString, JValue},
        sys::{jboolean, jint, jlong},
    },
};

/// A photo or a video.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: i64,
    pub width: f32,
    pub height: f32,
    /// How long it plays, in milliseconds. None for photos.
    pub plays: Option<u32>,
    pub day: usize,
    pub album: usize,
    /// "14:02".
    pub time: String,
    /// By how much a video's pictures have to be turned to the right.
    pub turned: u16,
    /// What it can be found by, in lower case.
    pub says: String,
}

/// Everything there is, newest first.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub items: Vec<Arc<Item>>,
    pub days: Vec<String>,
    pub albums: Vec<String>,
    /// Android's favorites.
    pub favorites: HashSet<i64>,
}

pub enum Given {
    Library(Library),
    Allowed(bool),
    /// The person wants to go back.
    Back,
}

type Line = (UnboundedSender<Given>, Mutex<Option<UnboundedReceiver<Given>>>);
/// Android can give something before there's a window.
static GIVEN: LazyLock<Line> = LazyLock::new(|| {
    let (gives, given) = unbounded();
    (gives, Mutex::new(Some(given)))
});

pub fn given() -> Option<UnboundedReceiver<Given>> {
    GIVEN.1.lock().unwrap().take()
}

fn give(given: Given) {
    GIVEN.0.unbounded_send(given).ok();
}

fn texts(env: &mut JNIEnv, from: &JObjectArray) -> Result<Vec<String>> {
    (0..env.get_array_length(from)?)
        .map(|at| {
            let text = JString::from(env.get_object_array_element(from, at)?);
            let read = env.get_string(&text)?.into();
            env.delete_local_ref(text)?;
            Ok(read)
        })
        .collect()
}

fn numbers(env: &mut JNIEnv, from: &JIntArray) -> Result<Vec<jint>> {
    let mut to = vec![0; env.get_array_length(from)? as usize];
    env.get_int_array_region(from, 0, &mut to)?;
    Ok(to)
}

#[unsafe(no_mangle)]

extern "system" fn Java_io_github_waycollection_waylary_Main_library(mut env: JNIEnv, _: JClass, ids: JLongArray, about: JIntArray, day: JIntArray, album: JIntArray, times: JObjectArray, says: JObjectArray, days: JObjectArray, albums: JObjectArray) {
    let mut read = || -> Result<Library> {
        let mut all = vec![0; env.get_array_length(&ids)? as usize];
        env.get_long_array_region(&ids, 0, &mut all)?;
        let (about, day, album) = (numbers(&mut env, &about)?, numbers(&mut env, &day)?, numbers(&mut env, &album)?);
        let (times, says) = (texts(&mut env, &times)?, texts(&mut env, &says)?);
        let (days, albums) = (texts(&mut env, &days)?, texts(&mut env, &albums)?);
        let favorites = all.iter().enumerate().filter(|(at, _)| about[at * 5 + 4] != 0).map(|(_, id)| *id).collect();
        let items = all.into_iter().zip(times.into_iter().zip(says)).enumerate().map(|(at, (id, (time, says)))| Arc::new(Item {
            id,
            width: about[at * 5] as f32,
            height: about[at * 5 + 1] as f32,
            plays: Some(about[at * 5 + 2] as u32).filter(|plays| *plays > 0),
            day: day[at] as usize,
            album: album[at] as usize,
            time,
            turned: about[at * 5 + 3].rem_euclid(360) as u16,
            says: format!("{says} {} {} {}", days[day[at] as usize], albums[album[at] as usize], if about[at * 5 + 2] > 0 { "video videos" } else { "photo photos" }).to_lowercase(),
        }));
        Ok(Library { items: items.collect(), days, albums, favorites })
    };
    match read() {
        Ok(library) => give(Given::Library(library)),
        Err(error) => log::error!("the library can't be read: {error}"),
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_waycollection_waylary_Main_allowed(_: JNIEnv, _: JClass, yes: jboolean) {
    give(Given::Allowed(yes != 0));
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_waycollection_waylary_Main_back(_: JNIEnv, _: JClass) {
    give(Given::Back);
}

/// Which picture of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// All of it, small, for the library: its shorter side has so many pixels.
    Small(u16),
    /// All of it, no larger than this.
    Whole(u16, u16),
}

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Blue, green, red, alpha: as the graphics chip has them.
    pub bgra: Vec<u8>,
}

/// The phone, for this app. Its functions can be called from any thread.
#[derive(Clone)]
pub struct Phone(pub AndroidApp);

impl Phone {
    fn tell(&self, name: &str) {
        java::call(&self.0, name, |env, activity| env.call_method(activity, name, "()V", &[]).map(drop));
    }

    /// Videos are given as negative numbers.
    fn tell_about(&self, name: &str, items: &[Arc<Item>]) {
        let ids: Vec<_> = items.iter().map(|item| if item.plays.is_some() { -item.id } else { item.id }).collect();
        java::call(&self.0, name, |env, activity| {
            let array = env.new_long_array(ids.len() as i32)?;
            env.set_long_array_region(&array, 0, &ids)?;
            env.call_method(activity, name, "([J)V", &[JValue::Object(&array)]).map(drop)
        });
    }

    /// Where a video is.
    pub fn file(&self, item: &Item) -> Option<PathBuf> {
        java::call(&self.0, "file", |env, activity| {
            let file = env.call_method(activity, "file", "(J)Ljava/lang/String;", &[JValue::Long(item.id)])?.l()?;
            if file.is_null() {
                return Ok(None);
            }
            let file: String = env.get_string(&JString::from(file))?.into();
            Ok(Some(file.into()))
        })?
    }

    /// Where Waylary keeps its own.
    pub fn folder(&self) -> Option<PathBuf> {
        self.0.internal_data_path()
    }

    pub fn ask(&self) {
        self.tell("ask");
    }

    pub fn leave(&self) {
        self.tell("leave");
    }

    pub fn share(&self, items: &[Arc<Item>]) {
        self.tell_about("share", items);
    }

    /// Android asks first.
    pub fn trash(&self, items: &[Arc<Item>]) {
        self.tell_about("trash", items);
    }

    /// Opens a picture. That takes a while.
    pub fn picture(&self, id: i64, is_video: bool, shape: (f32, f32), kind: Kind) -> Option<Pixels> {
        let (is_small, most, high) = match kind {
            Kind::Small(side) => {
                // Panoramas aren't kept any longer than that: they'd take the room of many.
                let scale = f32::from(side) / shape.0.min(shape.1).max(1.);
                let longest = f32::from(side) * 2.2;
                (true, (shape.0 * scale).min(longest).ceil() as u16, (shape.1 * scale).min(longest).ceil() as u16)
            }
            Kind::Whole(width, height) => (false, width, height),
        };
        java::call(&self.0, "picture", |env, activity| {
            let arguments = [JValue::Long(id as jlong), JValue::Bool(is_video.into()), JValue::Bool(is_small.into()), JValue::Int(most.into()), JValue::Int(high.into())];
            let buffer = env.call_method(activity, "picture", "(JZZII)Ljava/nio/ByteBuffer;", &arguments)?.l()?;
            if buffer.is_null() {
                return Ok(None);
            }
            let buffer = JByteBuffer::from(buffer);
            let (at, length) = (env.get_direct_buffer_address(&buffer)?, env.get_direct_buffer_capacity(&buffer)?);
            // SAFETY: Java made it for this alone, and keeps it for as long as `buffer` is here.
            let bytes = unsafe { std::slice::from_raw_parts(at, length) };
            let number = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
            let (width, height) = (number(0), number(4));
            let mut bgra = bytes[8..8 + width as usize * height as usize * 4].to_vec();
            bgra.chunks_exact_mut(4).for_each(|pixel| pixel.swap(0, 2));
            Ok(Some(Pixels { width, height, bgra }))
        })?
    }
}
