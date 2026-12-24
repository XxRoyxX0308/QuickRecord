# QuickRecord

A simple recorder for Windows, written in Rust. Pick what you want to record, press the
red button, and get an MP4.

Everything stays on your own computer. There is no account, no upload, no time limit and
no watermark.

## What it can do

- Record one screen, or several screens together in one movie
- Record a single app, without anything else that is on the screen
- Show the camera in a corner, or record only the camera
- Record what the computer plays, the microphone, or both
- Pause and go on in the same movie

## Using it

1. Choose **Screens**, **One app** or **Only camera** at the top, then click the screens
   or the app in the black display. Whatever has a red outline will be in the movie.
2. Switch the camera and the sound on or off at the right. The amber lamps move when
   there is something to hear.
3. Press **Record**. The window becomes a small bar with the time, **Pause** and **Stop**.

`Ctrl+Shift+F9` starts and stops from any app, even while QuickRecord is minimized.

Movies are saved in `Videos\QuickRecord`, or in a folder you choose. Nothing is ever
replaced. All choices come back at the next start, except the app to record.

## Good to know

- QuickRecord never shows up in a recording, and not in screenshots either.
- Screens are put together the way they stand on your desk. A movie can be up to
  4096 pixels wide or high, so very wide combinations are scaled down.
- An app can be covered by other windows while it is recorded, but not minimized.
- Menus and dialogs can be missing when you record one app, because Windows treats them as
  windows of their own. Record the whole screen if you need them.
- If an app changes its size, the movie keeps its size and fills up with black. If the app
  is closed, the recording ends and is saved.
- If you close QuickRecord while it records, the movie is saved first. After a crash or a
  power cut, the movie cannot be played.
- The camera and the microphone are only on while their switches are on, and not while the
  window is minimized, unless you are recording.

## What it cannot do

- Record movies from apps that protect them, such as streaming services. They stay black.
- Record the sound of only one app
- Edit. For that there is [QuickCut](https://github.com/XxRoyxX0308/QuickCut).

## Building

Needs [Rust](https://rustup.rs) with the Visual Studio C++ build tools, and Windows 10
version 2004 or newer.

    cargo run --release

The finished program is the single file `target\release\quickrecord.exe`. It needs nothing
else and can be copied anywhere.

## Tests

    cargo test

The tests open small windows behind all others, record them and the real screens, and look
into the movies. They also drive the real window contents off screen. Set
`QUICKRECORD_SHOTS` to an existing folder to save screenshots. One test plays a very high
and quiet tone to check that sound and pictures fit together, and runs only when asked for:

    cargo test --test engine -- --ignored --nocapture

## Code

| File | Job |
| --- | --- |
| `sources.rs` | Which screens, apps, cameras and microphones there are |
| `capture.rs` | Live pictures of a screen or an app |
| `camera.rs` | Live pictures from a camera |
| `sound.rs` | What the computer plays, or a microphone hears, put in its place in time |
| `live.rs` | Keeps everything open that is switched on |
| `layout.rs` | Where everything goes in the movie |
| `gpu.rs` | Putting pictures together on the graphics card |
| `mp4.rs` | Writing the MP4 |
| `clock.rs`, `recorder.rs` | Time with pauses, and the recording itself |
| `app.rs` | The window, and the bar while recording |
| `display.rs` | The black display with screens and apps |
| `previews.rs` | Small copies of the live pictures |
| `hotkey.rs` | The keys that work from any app |
| `theme.rs`, `store.rs`, `system.rs` | Looks, saved choices, and help with Windows |

Everything that has to do with pictures, sound and video is done by Windows itself, through
the [windows](https://crates.io/crates/windows) crate. The window is made with
[egui](https://crates.io/crates/egui).

## License

[MIT](LICENSE)
