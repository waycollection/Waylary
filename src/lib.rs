//! Waylary: your photos and videos, on Android.

pub mod layout;
pub mod motion;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod app;
#[cfg(target_os = "android")]
mod icons;
#[cfg(target_os = "android")]
mod pictures;
