package io.github.waycollection.waylary;

import android.Manifest;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.Intent;
import android.content.IntentSender;
import android.content.pm.PackageManager;
import android.database.ContentObserver;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.ColorSpace;
import android.graphics.ImageDecoder;
import android.graphics.Paint;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.MediaStore;
import android.provider.MediaStore.Files.FileColumns;
import android.provider.MediaStore.MediaColumns;
import android.provider.Settings;
import android.util.Size;
import io.github.waykit.android.Splash;
import io.github.waykit.android.WaykitActivity;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.time.Instant;
import java.time.LocalDate;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** What Waylary needs from Android itself. The screens are in Rust. */
public final class Main extends WaykitActivity {
    static { System.loadLibrary("waylary"); }

    /** Everything there is, newest first. `about` has five numbers for each: width, height, how long
     *  it plays in milliseconds (0 for photos), by how many degrees it has to be turned, and whether
     *  it's a favorite. `says` is what it can be found by. */
    static native void library(long[] ids, int[] about, int[] day, int[] album, String[] times, String[] says, String[] days, String[] albums);
    /** Whether it may look at photos at all. */
    static native void allowed(boolean yes);
    static native void back();

    private static final int ASKED = 1;
    private static final Uri ALL = MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL);
    private final Handler later = new Handler(Looper.getMainLooper());
    private final Runnable reload = () -> new Thread(this::load, "library").start();
    private final ContentObserver changes = new ContentObserver(later) {
        // Many come at once, as when a hundred photos are copied.
        @Override public void onChange(boolean self) { later.removeCallbacks(reload); later.postDelayed(reload, 600); }
    };

    /** `adb shell setprop debug.waylary.drawn 1`: thousands of drawn pictures, and none of the
     *  person's own. For tests, and for showing it to others. */
    private static final boolean DRAWN = isDrawn();

    private static boolean isDrawn() {
        try {
            return new String(Runtime.getRuntime().exec(new String[] { "getprop", "debug.waylary.drawn" }).getInputStream().readAllBytes()).startsWith("1");
        } catch (IOException error) {
            return false;
        }
    }

    private void loadDrawn() {
        allowed(true);
        int count = 3000;
        long[] ids = new long[count];
        int[] about = new int[count * 5], day = new int[count], album = new int[count];
        String[] times = new String[count], says = new String[count];
        List<String> days = new ArrayList<>();
        for (int n = 0, left = 0; n < count; n++) {
            if (left-- == 0) {
                left = 1 + (days.size() * 37 + 11) % 60;
                days.add(days.isEmpty() ? "Today" : LocalDate.now().minusDays(days.size()).format(DateTimeFormatter.ofPattern("EEEE, d MMMM")));
            }
            // Far from the real ones' numbers, which favorites are kept by.
            ids[n] = 9_000_000_001L + n;
            about[n * 5] = n % 3 == 0 ? 3000 : 4000;
            about[n * 5 + 1] = n % 3 == 0 ? 4000 : 3000;
            about[n * 5 + 2] = n % 11 == 5 ? 7000 + n * 13 : 0;
            says[n] = "drawn_" + n + ".jpg";
            day[n] = days.size() - 1;
            album[n] = n % 4;
            times[n] = String.format("%02d:%02d", 23 - n % 24, n * 7 % 60);
        }
        library(ids, about, day, album, times, says, days.toArray(new String[0]), new String[] { "Camera", "Screenshots", "Downloads", "From Waydrop" });
    }

    private static Bitmap drawn(long id, int width, int height) {
        Bitmap picture = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(picture);
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        float hue = id * 47 % 360;
        paint.setShader(new android.graphics.LinearGradient(0, 0, 0, height, android.graphics.Color.HSVToColor(new float[] { hue, .45f, .95f }), android.graphics.Color.HSVToColor(new float[] { (hue + 50) % 360, .6f, .6f }), android.graphics.Shader.TileMode.CLAMP));
        canvas.drawRect(0, 0, width, height, paint);
        paint.setShader(null);
        paint.setColor(0xe6ffffff);
        canvas.drawCircle(width * (.25f + id % 5 * .12f), height * .28f, width * .08f, paint);
        for (int layer = 0; layer < 3; layer++) {
            android.graphics.Path hill = new android.graphics.Path();
            hill.moveTo(0, height);
            for (int x = 0; x <= 6; x++) hill.lineTo(width * x / 6f, height * (.55f + layer * .13f + (float) Math.sin(id * 1.7 + x * 1.9 + layer * 2) * .07f));
            hill.lineTo(width, height);
            paint.setColor(android.graphics.Color.HSVToColor(new float[] { (hue + 120 + layer * 14) % 360, .5f, .55f - layer * .15f }));
            canvas.drawPath(hill, paint);
        }
        return picture;
    }

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        if (DRAWN) { new Thread(this::loadDrawn).start(); return; }
        getContentResolver().registerContentObserver(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, true, changes);
        getContentResolver().registerContentObserver(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, true, changes);
        if (mayLook()) reload.run();
        else ask();
    }

    @Override protected void onDestroy() {
        if (!DRAWN) getContentResolver().unregisterContentObserver(changes);
        super.onDestroy();
    }

    private boolean has(String permission) { return checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED; }

    private boolean mayLook() {
        if (Build.VERSION.SDK_INT < 33) return has(Manifest.permission.READ_EXTERNAL_STORAGE);
        return has(Manifest.permission.READ_MEDIA_IMAGES) || has(Manifest.permission.READ_MEDIA_VIDEO)
            || Build.VERSION.SDK_INT >= 34 && has(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED);
    }

    /** Called from Rust, too. */
    void ask() {
        runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= 34) requestPermissions(new String[] { Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO, Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED }, ASKED);
            else if (Build.VERSION.SDK_INT == 33) requestPermissions(new String[] { Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO }, ASKED);
            else requestPermissions(new String[] { Manifest.permission.READ_EXTERNAL_STORAGE }, ASKED);
        });
    }

    @Override public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (mayLook()) reload.run();
        else allowed(false);
    }

    @Override public void onBackPressed() { back(); }

    void leave() { runOnUiThread(() -> moveTaskToBack(true)); }

    private static Uri address(long id, boolean isVideo) { return ContentUris.withAppendedId(isVideo ? MediaStore.Video.Media.EXTERNAL_CONTENT_URI : MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id); }

    /** Videos come as negative numbers, here and in `trash`. */
    private static ArrayList<Uri> addresses(long[] ids) {
        ArrayList<Uri> all = new ArrayList<>(ids.length);
        for (long id : ids) all.add(address(Math.abs(id), id < 0));
        return all;
    }

    void share(long[] ids) {
        runOnUiThread(() -> {
            ArrayList<Uri> all = addresses(ids);
            boolean photos = false, videos = false;
            for (long id : ids) if (id < 0) videos = true; else photos = true;
            String type = all.size() == 1 ? getContentResolver().getType(all.get(0)) : photos && videos ? "*/*" : videos ? "video/*" : "image/*";
            Intent send = new Intent(all.size() == 1 ? Intent.ACTION_SEND : Intent.ACTION_SEND_MULTIPLE).setType(type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            if (all.size() == 1) send.putExtra(Intent.EXTRA_STREAM, all.get(0));
            else send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, all);
            // Whoever gets them may read them by this, and needs it for more than one.
            var clip = android.content.ClipData.newRawUri(null, all.get(0));
            for (int n = 1; n < all.size(); n++) clip.addItem(new android.content.ClipData.Item(all.get(n)));
            send.setClipData(clip);
            startActivity(Intent.createChooser(send, null));
        });
    }

    /** Into Android's own trash, where they stay for 30 days. Android asks first. */
    void trash(long[] ids) {
        runOnUiThread(() -> {
            try {
                startIntentSenderForResult(MediaStore.createTrashRequest(getContentResolver(), addresses(ids), true).getIntentSender(), 2, null, 0, 0, 0);
            } catch (IntentSender.SendIntentException error) {
                android.util.Log.w("waylary", "can't ask to delete", error);
            }
        });
    }

    /** Where a video is, or null. */
    String file(long id) {
        // Drawn ones all play the same: adb push some.mp4 /sdcard/Android/data/io.github.waycollection.waylary/files/test.mp4
        if (DRAWN) return new java.io.File(getExternalFilesDir(null), "test.mp4").getPath();
        try (Cursor c = getContentResolver().query(address(id, true), new String[] { MediaColumns.DATA }, null, null, null)) {
            return c != null && c.moveToFirst() ? c.getString(0) : null;
        } catch (RuntimeException error) {
            android.util.Log.w("waylary", "can't find the video", error);
            return null;
        }
    }

    /** Whether animations are turned off in Android's settings. */
    boolean isStill() { return Settings.Global.getFloat(getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f; }

    /** The library's shapes, as src/app.rs has them. */
    @Override protected Splash.Page splash() {
        return pen -> {
            float cell = (pen.width - 4) / 3;
            int shade = 0xff161618;
            pen.box(0, 104, cell * 2 + 2, cell * 2 + 2, 0, shade);
            pen.box(cell * 2 + 4, 104, cell, cell, 0, shade);
            pen.box(cell * 2 + 4, 106 + cell, cell, cell, 0, shade);
            for (float y = 108 + cell * 2; y < pen.height; y += cell + 2) for (int x = 0; x < 3; x++) pen.box(x * (cell + 2), y, cell, cell, 0, shade);
            pen.text("Library", 18, 50, 40, 32, true, 0xffffffff);
        };
    }

    /** Asks Android for everything it has. Runs on a thread of its own. */
    private void load() {
        allowed(true);
        String[] columns = { MediaColumns._ID, FileColumns.MEDIA_TYPE, MediaColumns.WIDTH, MediaColumns.HEIGHT, MediaColumns.ORIENTATION, MediaColumns.DURATION,
            MediaColumns.DATE_TAKEN, MediaColumns.DATE_ADDED, MediaColumns.BUCKET_DISPLAY_NAME, MediaColumns.DISPLAY_NAME, MediaColumns.IS_FAVORITE };
        String wanted = FileColumns.MEDIA_TYPE + " IN (" + FileColumns.MEDIA_TYPE_IMAGE + "," + FileColumns.MEDIA_TYPE_VIDEO + ")";
        record One(long id, int width, int height, int plays, long taken, int album, int turned, String name, boolean isFavorite) {}
        List<One> all = new ArrayList<>();
        Map<String, Integer> albums = new LinkedHashMap<>();
        try (Cursor c = getContentResolver().query(ALL, columns, wanted, null, null)) {
            while (c != null && c.moveToNext()) {
                boolean turned = c.getInt(4) % 180 != 0;
                int width = Math.max(1, c.getInt(2)), height = Math.max(1, c.getInt(3));
                boolean isVideo = c.getInt(1) == FileColumns.MEDIA_TYPE_VIDEO;
                long taken = c.isNull(6) || c.getLong(6) <= 0 ? c.getLong(7) * 1000 : c.getLong(6);
                String album = c.isNull(8) ? "Other" : c.getString(8);
                Integer at = albums.putIfAbsent(album, albums.size());
                all.add(new One(c.getLong(0), turned ? height : width, turned ? width : height, isVideo ? Math.max(1, c.getInt(5)) : 0, taken, at == null ? albums.size() - 1 : at, isVideo ? c.getInt(4) : 0, c.isNull(9) ? "" : c.getString(9), c.getInt(10) != 0));
            }
        } catch (RuntimeException error) {
            android.util.Log.w("waylary", "can't read the library", error);
            return;
        }
        all.sort((a, b) -> a.taken != b.taken ? Long.compare(b.taken, a.taken) : Long.compare(b.id, a.id));

        ZoneId zone = ZoneId.systemDefault();
        LocalDate today = LocalDate.now(zone), before = null, said = null;
        String whole = "";
        DateTimeFormatter full = DateTimeFormatter.ofPattern("EEEE d MMMM yyyy"), near = DateTimeFormatter.ofPattern("EEEE, d MMMM"), far = DateTimeFormatter.ofPattern("d MMMM yyyy"), clock = DateTimeFormatter.ofPattern("HH:mm");
        int count = all.size();
        long[] ids = new long[count];
        int[] about = new int[count * 5], day = new int[count], album = new int[count];
        String[] times = new String[count], says = new String[count];
        List<String> days = new ArrayList<>();
        for (int n = 0; n < count; n++) {
            One one = all.get(n);
            var when = Instant.ofEpochMilli(one.taken).atZone(zone);
            LocalDate date = when.toLocalDate();
            if (!date.equals(before)) {
                days.add(date.equals(today) ? "Today" : date.equals(today.minusDays(1)) ? "Yesterday" : date.format(date.getYear() == today.getYear() ? near : far));
                before = date;
            }
            ids[n] = one.id;
            about[n * 5] = one.width;
            about[n * 5 + 1] = one.height;
            about[n * 5 + 2] = one.plays;
            about[n * 5 + 3] = one.turned;
            about[n * 5 + 4] = one.isFavorite ? 1 : 0;
            if (!date.equals(said)) { said = date; whole = date.format(full); }
            says[n] = one.name + " " + whole;
            day[n] = days.size() - 1;
            album[n] = one.album;
            times[n] = when.format(clock);
        }
        library(ids, about, day, album, times, says, days.toArray(new String[0]), albums.keySet().toArray(new String[0]));
    }

    /** A picture as its width, its height, and its pixels (red, green, blue, alpha), in memory Rust
     *  can read. No larger than `most` by `high`; small ones come from Android's own small copies,
     *  which is far quicker. Null if it can't be opened. Called from several threads. */
    ByteBuffer picture(long id, boolean isVideo, boolean isSmall, int most, int high) {
        // Behind drawing, but not in Android's group for the background: that hardly gets to run
        // while something is drawn, and a fast fling would show empty places.
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_DEFAULT + 4 * android.os.Process.THREAD_PRIORITY_LESS_FAVORABLE);
        try {
            Uri uri = address(id, isVideo);
            ContentResolver files = getContentResolver();
            Bitmap picture;
            if (DRAWN) {
                boolean isTall = (id - 1) % 3 == 0;
                float fit = Math.min(most / (isTall ? 3f : 4f), high / (isTall ? 4f : 3f));
                picture = drawn(id, Math.round(fit * (isTall ? 3 : 4)), Math.round(fit * (isTall ? 4 : 3)));
            } else if (isSmall || isVideo) picture = files.loadThumbnail(uri, new Size(most, high), null);
            else picture = ImageDecoder.decodeBitmap(ImageDecoder.createSource(files, uri), (decoder, info, source) -> {
                Size size = info.getSize();
                float fit = Math.min(1f, Math.min(most / (float) size.getWidth(), high / (float) size.getHeight()));
                decoder.setTargetSize(Math.max(1, Math.round(size.getWidth() * fit)), Math.max(1, Math.round(size.getHeight() * fit)));
                decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB));
            });
            int width = picture.getWidth(), height = picture.getHeight();
            if (picture.getConfig() != Bitmap.Config.ARGB_8888) picture = picture.copy(Bitmap.Config.ARGB_8888, false);
            ByteBuffer out = ByteBuffer.allocateDirect(8 + picture.getByteCount()).order(ByteOrder.nativeOrder());
            out.putInt(width).putInt(height);
            picture.copyPixelsToBuffer(out);
            picture.recycle();
            return out;
        } catch (IOException | RuntimeException | OutOfMemoryError error) {
            android.util.Log.w("waylary", "can't open a picture", error);
            return null;
        }
    }
}
