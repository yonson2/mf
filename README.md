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

### TUI keys

- Navigation: `j`/`k` or arrow keys
- Play selected: `Enter` (shows torrent picker, select with `Enter`)
- Play from custom link: `c`
- Go back: `Backspace` or `h`
- Manually increase progress of a show: `+`
- Drop selected show: `d` (confirm with `y`/`Enter`, cancel with `n`/`Esc`)
- Quit: `q`, `Esc`, or `Ctrl-C`
