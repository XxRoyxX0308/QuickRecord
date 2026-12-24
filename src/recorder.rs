//! A recording: takes the newest pictures and sound again and again, and writes them down.

use crate::Result;
use crate::camera::Camera;
use crate::capture::Capture;
use crate::clock::{Clock, SECOND, now};
use crate::gpu::{Canvas, Gpu, Layer, Picture};
use crate::layout::{Corner, Size, camera_place, camera_rounding, fit};
use crate::mp4::Mp4;
use crate::sound::{Listener, RATE};
use crate::sources::is_open;
use crate::system::{self, explain};
use eframe::egui::{Pos2, Rect, vec2};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::System::Power::*;
use windows::Win32::System::Threading::*;

/// Sound arrives a little later than it is heard, so wait this long before using it.
const PATIENCE: i64 = SECOND / 5;

/// What to record, and how.
pub struct Plan {
    /// Size of the movie, from `layout::movie_size`.
    pub size: [u32; 2],
    pub fps: u32,
    /// Screens or apps, and their places in the movie.
    pub captures: Vec<(Arc<Capture>, Rect)>,
    pub camera: Option<(Arc<Camera>, CameraPlace)>,
    pub sounds: Vec<Arc<Listener>>,
    pub file: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraPlace {
    /// On top of everything else.
    Corner(Corner, Size),
    /// There is nothing but the camera.
    Everywhere,
}

/// A finished recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Movie {
    pub file: PathBuf,
    pub seconds: f64,
    /// Why it ended, if nobody stopped it.
    pub note: Option<String>,
}

pub struct Recorder {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    clock: OnceLock<Arc<Clock>>,
    stop: AtomicBool,
    result: OnceLock<Result<Movie>>,
}

impl Recorder {
    /// Calls `on_end` when the movie is saved, or when something went wrong.
    pub fn start(gpu: Gpu, plan: Plan, on_end: impl FnOnce() + Send + 'static) -> Recorder {
        let shared = Arc::new(Shared::default());
        let mine = shared.clone();
        let thread = std::thread::spawn(move || {
            system::start();
            unsafe {
                // Neither the computer nor the screen may fall asleep now. Ends with the thread.
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
            }
            let result = record(&gpu, &plan, &mine);
            for sound in &plan.sounds {
                sound.stop_recording();
            }
            let _ = mine.result.set(result);
            on_end();
        });
        Recorder {
            shared,
            thread: Some(thread),
        }
    }

    /// Starting the video encoder can take a second.
    pub fn is_started(&self) -> bool {
        self.shared.clock.get().is_some()
    }

    pub fn pause(&self) {
        if let Some(clock) = self.shared.clock.get() {
            clock.pause(now());
        }
    }

    pub fn resume(&self) {
        if let Some(clock) = self.shared.clock.get() {
            clock.resume(now());
        }
    }

    pub fn is_paused(&self) -> bool {
        self.shared
            .clock
            .get()
            .is_some_and(|clock| clock.is_paused())
    }

    /// Length of the recording so far.
    pub fn seconds(&self) -> f64 {
        let clock = self.shared.clock.get();
        let elapsed = clock.map_or(0, |clock| clock.elapsed(now()));
        elapsed as f64 / SECOND as f64
    }

    /// Ends the recording. The result is there a moment later.
    pub fn stop(&self) {
        self.shared.stop.store(true, Relaxed);
    }

    pub fn is_stopping(&self) -> bool {
        self.shared.stop.load(Relaxed)
    }

    pub fn result(&self) -> Option<Result<Movie>> {
        self.shared.result.get().cloned()
    }

    /// Ends the recording and waits until it is saved.
    pub fn finish(mut self) -> Result<Movie> {
        self.end();
        let result = self.shared.result.get().cloned();
        result.unwrap_or_else(|| Err("The recording ended unexpectedly.".to_owned()))
    }

    fn end(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // Otherwise the file could not be played.
        self.end();
    }
}

fn record(gpu: &Gpu, plan: &Plan, shared: &Shared) -> Result<Movie> {
    let say = |what| move |error| explain(what, &error);
    for (capture, _) in &plan.captures {
        capture.first(Duration::from_secs(2));
    }
    let folder = plan.file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)
        .map_err(|error| format!("Could not save to {}: {error}.", folder.display()))?;
    let mut canvas = Canvas::new(gpu, plan.size).map_err(say("Could not draw"))?;
    let with_sound = !plan.sounds.is_empty();
    let mut movie = Mp4::create(gpu, &canvas, &plan.file, plan.fps, with_sound)
        .map_err(say("Could not start the recording"))?;

    let clock = Arc::new(Clock::start(now()));
    for sound in &plan.sounds {
        sound.record(clock.clone());
    }
    let _ = shared.clock.set(clock.clone());

    // Both are where the movie goes on, one in pictures and one in samples.
    let (mut picture, mut sample) = (0, 0);
    let fps = plan.fps as i64;
    let mut write = || -> windows::core::Result<Option<String>> {
        loop {
            let elapsed = clock.elapsed(now());
            let wait = picture * SECOND / fps - elapsed;
            if wait > 0 || clock.is_paused() {
                // Checks now and then whether somebody has stopped or resumed it.
                let wait = wait.clamp(SECOND / 1000, SECOND / 100);
                std::thread::sleep(Duration::from_nanos(wait as u64 * 100));
            } else {
                // Leaves pictures out if the computer is too slow. The time stays right.
                picture = picture.max(elapsed * fps / SECOND);
                canvas.draw(&layers(plan))?;
                movie.add_picture(picture)?;
                picture += 1;
            }
            let heard = (elapsed - PATIENCE) * RATE as i64 / SECOND;
            write_sound(&mut movie, plan, &mut sample, heard)?;
            if shared.stop.load(Relaxed) && picture > 0 {
                return Ok(None);
            }
            if !plan.captures.iter().all(|(c, _)| is_open(c.target())) && picture > 0 {
                return Ok(Some(
                    "The app was closed, so the recording ended.".to_owned(),
                ));
            }
        }
    };
    let mut result = write();
    // Sound that is heard from now on does not belong to the movie.
    clock.pause(now());
    if with_sound && result.is_ok() {
        std::thread::sleep(Duration::from_nanos(PATIENCE as u64 * 100));
        let end = picture * RATE as i64 / fps;
        result = write_sound(&mut movie, plan, &mut sample, end).and(result);
    }
    let finished = movie.finish();
    let failed = |error| {
        let _ = fs::remove_file(&plan.file);
        Err(explain("The recording could not be saved", &error))
    };
    let note = match (result, finished) {
        (Ok(note), Ok(())) => note,
        // Something can be saved even if the disk is full.
        (Err(error), Ok(())) if picture > 0 => Some(explain("The recording ended early", &error)),
        (Err(error), _) | (_, Err(error)) => return failed(error),
    };
    Ok(Movie {
        file: plan.file.clone(),
        seconds: picture as f64 / fps as f64,
        note,
    })
}

fn write_sound(
    movie: &mut Mp4,
    plan: &Plan,
    position: &mut i64,
    end: i64,
) -> windows::core::Result<()> {
    if plan.sounds.is_empty() || end <= *position {
        return Ok(());
    }
    let mut sound = vec![[0.0; 2]; (end - *position) as usize];
    for listener in &plan.sounds {
        listener.mix_into(*position, &mut sound);
    }
    movie.add_sound(*position, &sound)?;
    *position = end;
    Ok(())
}

fn layers(plan: &Plan) -> Vec<Layer> {
    let size = |picture: &Picture| {
        let [width, height] = picture.size();
        vec2(width as f32, height as f32)
    };
    let movie = vec2(plan.size[0] as f32, plan.size[1] as f32);
    let mut layers = Vec::new();
    for (capture, place) in &plan.captures {
        if let Some(texture) = capture.latest() {
            let picture = Picture::Texture(texture);
            layers.push(Layer {
                place: fit(size(&picture), *place),
                picture,
                rounding: 0.0,
            });
        }
    }
    if let Some((camera, place)) = &plan.camera
        && let Some(image) = camera.latest()
    {
        let picture = Picture::Image(image);
        let (place, rounding) = match place {
            CameraPlace::Everywhere => {
                let everywhere = Rect::from_min_size(Pos2::ZERO, movie);
                (fit(size(&picture), everywhere), 0.0)
            }
            CameraPlace::Corner(corner, scale) => {
                let place = camera_place(movie, size(&picture), *corner, *scale);
                (place, camera_rounding(place))
            }
        };
        layers.push(Layer {
            picture,
            place,
            rounding,
        });
    }
    layers
}

/// A name that is not taken yet.
pub fn new_file(folder: &Path) -> PathBuf {
    let name = format!("Recording {}", system::date_label());
    let mut names = std::iter::once(folder.join(format!("{name}.mp4")))
        .chain((2..).map(|n| folder.join(format!("{name} ({n}).mp4"))));
    names
        .find(|file| !file.exists())
        .expect("there is always another name")
}
