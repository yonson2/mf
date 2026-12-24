# mf

`mf` is an opinionated and minimalistic anime tracker/player — a stripped down, cross‑platform TUI inspired by [taiga](https://github.com/erengy/taiga).

It currently supports tracking via [AniList](https://anilist.co/). An AniList account is required.

## Install

- Prerequisites: Rust toolchain and `mpv` in your `PATH`.
- From source (recommended):
  - Clone this repo, then run: `cargo install --path .` (or `cargo build --release` and use `target/release/mf`).

## Usage

- First run prompts for AniList auth. Follow the printed link, copy your token, then paste it into the editor window that opens.
- Launch TUI: `mf`
- Add mode: `mf add`
- Config:
  - Edit: `mf config`
  - Show path: `mf config --path`

### Watch on a Google TV Streamer

Your computer downloads the torrent and the Streamer plays it, with full ASS subtitles. Both must be on the same network.

Setup:

1. Put `adb` in your `PATH`.
2. On the Streamer, go to Settings > System > About. Press "Android TV OS build" 7 times to enable Developer options.
3. Go to Settings > System > Developer options. Turn on "Wireless debugging".
4. Pair, first time only. Select "Pair device with pairing code", run `adb pair <ip>:<pairing-port>`, and enter the code.
5. Connect. Run `adb connect <ip>:<port>` with the "IP address & Port" from the Wireless debugging screen. This port is not the pairing port.
6. Run `adb devices -l`. The Streamer must show as `device` with `model:Google_TV_Streamer`.
7. Install [mpvNova](https://github.com/Laskco/mpvNova) on the Streamer.
8. In mpvNova, go to Settings > Advanced. Turn off "Automatic decoder fallback" and set "Preferred decoder mode" to "HW - MediaCodec copy path". The default mode shows green areas around the video on this device.

The port changes each time wireless debugging turns on, and a restart of the Streamer can turn it off. If `mf --tv` does not find the Streamer, do steps 3, 5 and 6 again.

Run `mf --tv` or `mf play --tv <link>`. To stop, press Back twice on the remote, or press `q` in `mf` (`Ctrl-C` in `mf play`).

### Android TV app

`android/` is a standalone app for Android TV and Google TV. The TV downloads the torrent and plays it itself, so it doesn't need a computer or another player after the install. The [wiki](https://github.com/yonson2/mf/wiki/Android-TV-app) has a longer guide.

Build and install:

1. Install the Android SDK, the NDK `29.0.14206865`, and a JDK that the Android Gradle plugin supports. The JDK in Android Studio works.
2. Set `ANDROID_HOME` and `JAVA_HOME`.
3. Run `cargo install cargo-ndk`.
4. Run `rustup target add armv7-linux-androideabi aarch64-linux-android`.
5. Connect `adb` to the TV. For a Google TV Streamer, do steps 1 to 6 of the section above.
6. In `android/`, run `./gradlew assembleRelease`.
7. Run `adb install -r app/build/outputs/apk/release/app-release.apk`.

On the first start, scan the QR code with a phone on the same network and follow the page. The phone sends the AniList token to the TV over plain HTTP, so use a network that you trust.

To update, pull the new code and do steps 5 to 7 again. The app stays signed in.

Remote:

- OK on a show: choose a release. Hold OK: mark the episode as watched, or drop the show
- In the player: left and right seek, OK pauses, down opens subtitles and audio, Back exits

After 5 minutes of playback, the app marks the episode as watched on AniList.

### Cover grid

In a terminal that supports images (kitty, iTerm2 or Sixel protocol), the shows appear as a grid of covers. Other terminals, and windows that are too small, show a list.

### TUI keys

- Navigation: `j`/`k` or arrow keys, and `h`/`l` in the cover grid
- Play selected: `Enter` (shows torrent picker, select with `Enter`)
- Play from custom link: `c`
- Go back: `Esc`, `Backspace` or `h` (`Esc` or `Backspace` in text inputs)
- Manually increase progress of a show: `+`
- Drop selected show: `d` (confirm with `y`/`Enter`, cancel with `n`/`Esc`)
- Quit: `q` or `Ctrl-C`, and `Esc` on the main screen

Mouse, or touch if your terminal sends taps as clicks:

- Click a show, torrent or search result to select it, and click it again to open it
- Scroll to move the selection
- To select text, hold `Shift` or `Option` in most terminals
