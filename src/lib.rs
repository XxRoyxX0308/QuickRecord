//! QuickRecord, a simple recorder for the screen, the camera and sound.
//!
//! - `sources`: which screens, apps, cameras and microphones there are
//! - `capture`, `camera`, `sound`: live pictures and sound from them
//! - `live`: keeps those open that are switched on
//! - `layout`: where everything goes in the movie
//! - `gpu`, `mp4`: drawing pictures on the graphics card, and writing them into a file
//! - `clock`, `recorder`: time, and the recording that uses all of the above
//! - `app`: the window, made of `display` (screens and apps to choose from) and `previews` (small
//!   copies of live pictures), with looks in `theme`
//! - `hotkey`, `store`, `system`: keys that always work, saved settings, and help with Windows

pub mod app;
pub mod camera;
pub mod capture;
pub mod clock;
pub mod display;
pub mod gpu;
pub mod hotkey;
pub mod layout;
pub mod live;
pub mod mp4;
pub mod previews;
pub mod recorder;
pub mod sound;
pub mod sources;
pub mod store;
pub mod system;
pub mod theme;

/// Errors are sentences that can be shown as they are.
pub type Result<T> = std::result::Result<T, String>;
