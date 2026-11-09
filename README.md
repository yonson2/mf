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

1. Put `adb` in your `PATH`. Pair and connect to the Streamer with wireless debugging.
2. Install [mpvNova](https://github.com/Laskco/mpvNova) on the Streamer.
3. In mpvNova, go to Settings > Advanced. Turn off "Automatic decoder fallback" and set "Preferred decoder mode" to "HW - MediaCodec copy path". The default mode shows green areas around the video on this device.

Run `mf --tv` or `mf play --tv <link>`. To stop, press Back twice on the remote, or press `q` in `mf` (`Ctrl-C` in `mf play`).

### TUI keys

- Navigation: `j`/`k` or arrow keys
- Play selected: `Enter` (shows torrent picker, select with `Enter`)
- Play from custom link: `c`
- Go back: `Backspace` or `h`
- Manually increase progress of a show: `+`
- Quit: `q`, `Esc`, or `Ctrl-C`
