# Waylary

Your photos and videos, on Android. Built with [waykit](https://github.com/waycollection/waykit), in Rust.

- Everything on your phone by day, with albums, and your favorites.
- Search by album, day or name.
- Photos open out of their place and go back into it. Fling to the next, pinch to zoom, pull down to close.
- Videos play with [alhazen](https://crates.io/crates/alhazen-core), on the phone's own decoder.
- Hold a photo and drag over others to choose several, then share or delete them. Android asks before
  anything is deleted, and it stays in the trash for 30 days.
- Buttons of liquid glass, which bends what's behind it.

It has no access to the internet: what's in it stays on the phone.

It's new, and has been tested on one phone, with Android 15. It needs Android 11 or newer.

## Build it

It's built beside waykit:

```sh
git clone https://github.com/waycollection/waykit
git clone https://github.com/waycollection/Waylary
cd Waylary
./run.sh          # builds target/apk/waylary.apk
./run.sh install  # and puts it on the phone that's plugged in
```

What it needs (Rust's Android target, a JDK, and parts of Android's SDK) is at the top of
[waykit/android/apk.sh](https://github.com/waycollection/waykit/blob/main/android/apk.sh).

## License

[Mozilla Public License 2.0](LICENSE).
