# Drewzer for Google TV / Android TV

The TV version is the same Rust engine with a 10-foot interface built for the remote.
It runs entirely on the TV (no PC needed) and uses the TV's own internet connection.

## Install

You need the file **`DrewzerTV.apk`** from the [Releases](../../../releases) page.

### Option 1: from the TV, with the Downloader app (no PC)

1. On the TV: **Settings → System → About**, select **Android TV OS build** 7 times
   until it says you are a developer.
2. Install **Downloader** (by AFTVnews) from the Play Store on the TV.
3. **Settings → Apps → Security & restrictions → Unknown sources**: allow **Downloader**.
4. Open Downloader and type the link of `DrewzerTV.apk` from the release page.
   Install it when asked.
5. Drewzer appears in the apps row (green icon).

### Option 2: from the PC with adb (also the fastest way to update)

1. Enable developer mode on the TV (step 1 above), then
   **Settings → System → Developer options → USB debugging** (and **Wireless debugging** if present).
2. Find the TV's IP address: **Settings → Network & Internet →** your network.
3. On the PC (Android platform-tools):
   ```
   adb connect <TV-IP>:5555
   adb install -r DrewzerTV.apk
   ```
   The first time, confirm the "Allow USB debugging?" prompt on the TV.
   On Google TV 12+ with *Wireless debugging*, use `adb pair <ip>:<port>` with the code shown on the TV first.

Updates install over the old version and keep your favorites, playlists and history.

## Remote control

| In the player | |
|---|---|
| OK | Play / pause |
| ◀ / ▶ | Back / forward 10 seconds |
| ▶ ▶ (twice quickly) | Next song |
| ◀ ◀ (twice quickly) | Previous song |
| Hold ◀ / ▶ | Rewind / fast forward |
| Hold OK | Add to Favorites |
| ▲ | Queue (hold OK on a song to move it) |
| ▼ | Shuffle, repeat, when the queue ends |
| Back | Home, the music keeps playing |

| In lists | |
|---|---|
| Arrows | Move between covers and rows |
| OK | Play / open |
| Hold OK | Menu: play next, add to queue, Favorites, radio |
| ◀ at the start of a row | Side menu (Search, Home, Library, Now playing, Remote guide) |
| Back | Up; on Home opens the player; on Home with nothing playing exits |
| Media keys | Play/pause, next, previous work everywhere |

After 30 seconds without touching the remote while music plays, Drewzer switches to
**Ambient mode** (big cover and lyrics). Any key wakes it up.

## Build

The APK is built by GitHub Actions (`.github/workflows/build.yml`) for `arm64-v8a` and
`armeabi-v7a`. Locally on Windows: `android\build-apk.ps1` (needs the Android SDK/NDK 27,
`cargo-apk` and libclang for bindgen).

The UI uses Slint's software renderer through a small custom Android platform
(`src/android.rs`): no Skia/OpenGL, so it works on every TV chip and uses little RAM.
