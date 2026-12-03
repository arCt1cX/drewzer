<p align="center">
  <img src="ui/icons/logo.svg" width="96" alt="Drewzer logo">
</p>

<h1 align="center">Drewzer</h1>

<p align="center">
  A lightweight, native music player for Windows, powered by YouTube Music.<br>
  Written in Rust. No Electron, no browser, no account required.
</p>

<p align="center">
  <img src="docs/player.png" alt="Drewzer player with synced lyrics" width="860">
</p>

## Download

1. Go to the [**Releases**](../../releases/latest) page and download **`Drewzer.exe`**.
2. Double-click it. That's it: no installer, no setup.

> **Windows SmartScreen:** the exe is not code-signed, so the first time Windows may show
> *"Windows protected your PC"*. Click **More info → Run anyway**.

Requirements: Windows 10 or 11 (64-bit).

**Google TV / Android TV:** there is also a TV version made for the remote, with the same engine.
Download **`DrewzerTV.apk`** from the releases and see [docs/TV.md](docs/TV.md) for how to install it.

Drewzer is portable: if the folder that contains `Drewzer.exe` is writable, your library
(favorites, playlists, settings, cache) is stored next to it in `DrewzerData/`.
Otherwise it goes to `%LOCALAPPDATA%\Drewzer`.

## Features

- **Search everything**: songs, albums, artists, playlists, and videos & fan uploads
  (great for unreleased tracks that only live on YouTube). The tab you are on searches as you type.
- **Instant playback**: audio is streamed straight from YouTube Music and starts in about a second.
  Gapless transitions, and the next track is preloaded before the current one ends.
- **Synced lyrics** with the current line highlighted ([LRCLIB](https://lrclib.net)),
  with fallback to YouTube Music lyrics. Click a line to jump there.
- **Favorites and playlists** stored locally, with cover mosaics. Save any album or YouTube Music
  playlist as your own with one click.
- **Your Mixes**: personal mixes built from what you actually listen to (top artists, favorites,
  most played), blended with YouTube Music radio. No account needed, they update as you listen.
- **Release years** on songs, albums and in the player.
- **Media keys** (play/pause, next, previous, stop) and the Windows media overlay with cover art,
  even when the window is closed.
- **Drewzer-only volume hotkeys**: Ctrl+Alt+↑ / ↓ (also AltGr+↑ / ↓) changes Drewzer's volume by 5%,
  Ctrl+Alt+M mutes, even inside a fullscreen game with the window closed. Your other apps stay as they are.
  The tray icon also has a Volume menu and shows the current volume in its tooltip.
- **When the queue ends**: *Restart*, *Similar songs* (endless radio, like YouTube autoplay) or *Stop*.
  The choice is remembered.
- **Shuffle, repeat one, radio from any song, queue editing**: move songs up/down, "play next", remove.
- **Similar songs that know you**: the end-of-queue radio mixes in your favorites and most played
  songs from the same artists, like YouTube autoplay does.
- **Explore**: moods & genres, Italian charts, trending, new releases.
- **Offline downloads** of songs, albums and playlists.
- **10-band equalizer** (±15 dB) with presets (Bass boost, Extreme bass, Rap/Trap, Vocal, Rock, …) and manual
  sliders. A built-in limiter keeps big boosts loud and clean instead of turning the whole song down.
- **Real waveform** seek bar computed from the audio.
- **Accent colors**: purple, blue, aqua, green, pink, orange, red, gold.
- **English and Italian**: picked automatically from your Windows language, or set it in Settings.
  Charts and Explore follow your country.
- **Runs in the background**: closing the window keeps the music playing from the system tray,
  and the UI is fully unloaded, so memory drops to a few MB.

<p align="center">
  <img src="docs/settings.png" alt="Settings: accent colors and equalizer" width="420">
  <img src="docs/explore.png" alt="Explore" width="420">
</p>

## Keyboard shortcuts

| Keys | Action |
|---|---|
| `Space` | Play / pause |
| `Ctrl+K` / `Ctrl+F` | Focus search |
| `Ctrl+→` / `Ctrl+←` | Next / previous track |
| `Alt+←` | Back |
| `Esc` | Close the full-screen player |

## How it works

| Part | Library |
|---|---|
| UI | [Slint](https://slint.dev) (software renderer: no GPU driver loaded, low RAM) |
| Search, albums, artists, explore | [rustypipe](https://codeberg.org/ThetaDev/rustypipe) |
| Audio streams | small built-in InnerTube client (same approach as [NewPipe](https://github.com/TeamNewPipe/NewPipeExtractor)) |
| Decoding | [symphonia](https://github.com/pdeljanov/Symphonia) (AAC/M4A) |
| Resampling / output | [rubato](https://github.com/HEnquist/rubato) + [cpal](https://github.com/RustAudio/cpal) |
| Library | SQLite ([rusqlite](https://github.com/rusqlite/rusqlite)) |
| Lyrics | [LRCLIB](https://lrclib.net) |

## Translations

UI strings are written in English in the `.slint` files (`@tr("...")`) and translated in
`translations/<lang>/LC_MESSAGES/drewzer.po`. Strings generated in Rust use `tr("English", "Italiano")`
(see `src/i18n.rs`). Pull requests with new languages are welcome.

## Build from source

Drewzer builds with the Rust **GNU** toolchain and a MinGW-w64 GCC (no Visual Studio needed).

1. Install [Rust](https://rustup.rs) and the GNU toolchain:
   ```
   rustup toolchain install stable-x86_64-pc-windows-gnu
   rustup default stable-x86_64-pc-windows-gnu
   ```
2. Download [WinLibs](https://winlibs.com) (GCC, UCRT, x86_64) and extract it.
3. Edit `.cargo/config.toml` so the paths point to your `mingw64\bin`, and add that folder to `PATH`.
4. Build:
   ```
   cargo build --release
   ```
   The exe is in `target/x86_64-pc-windows-gnu/release/drewzer.exe`.

## Disclaimer

Drewzer is an unofficial, independent project. It is not affiliated with, endorsed by or
connected to YouTube, Google or Deezer. It uses publicly accessible YouTube Music endpoints;
using it may conflict with YouTube's Terms of Service, and you are responsible for how you use it.
Please support the artists you love.

## License

[GPL-3.0](LICENSE)
