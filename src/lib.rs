//! Waylary: your photos and videos, on Android.

pub mod favorites;
pub mod layout;
pub mod motion;
pub mod search;
pub mod turn;
pub mod wish;

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod app;
#[cfg(target_os = "android")]
mod icons;
#[cfg(target_os = "android")]
mod pictures;
#[cfg(target_os = "android")]
mod video;
