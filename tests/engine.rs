//! Records real windows and screens, and looks into the movies.

mod common;

use common::*;
use eframe::egui::{Pos2, Rect, vec2};
use quickrecord::camera::Camera;
use quickrecord::capture::Capture;
use quickrecord::clock::{Clock, SECOND, now};
use quickrecord::gpu::{Gpu, Image};
use quickrecord::layout::{Corner, Size, bounds, camera_place, movie_size, pack};
use quickrecord::recorder::{CameraPlace, Movie, Plan, Recorder, new_file};
use quickrecord::sound::{Listener, RATE, Source};
use quickrecord::sources::{Sources, Target, screens};
use quickrecord::system;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn sleep(milliseconds: u64) {
    std::thread::sleep(Duration::from_millis(milliseconds));
}

/// Records one window.
fn plan(gpu: &Gpu, window: &TestWindow, folder: &Path) -> Plan {
    let capture = Arc::new(Capture::open(gpu, window.target()).unwrap());
    let size = capture
        .first(Duration::from_secs(5))
        .expect("a picture")
        .size;
    let size = movie_size(vec2(size[0] as f32, size[1] as f32));
    let everywhere = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32));
    Plan {
        size,
        fps: 30,
        captures: vec![(capture, everywhere)],
        camera: None,
        sounds: Vec::new(),
        file: new_file(folder),
    }
}

fn record(gpu: &Gpu, plan: Plan, seconds: f64) -> Movie {
    let recorder = Recorder::start(gpu.clone(), plan, || {});
    wait_until(&recorder, seconds);
    let movie = recorder.finish().unwrap();
    assert_eq!(movie.note, None);
    movie
}

/// Waits until the recording is this long.
fn wait_until(recorder: &Recorder, seconds: f64) {
    let start = Instant::now();
    while recorder.seconds() < seconds {
        assert!(start.elapsed() < Duration::from_secs(30), "waited too long");
        sleep(2);
    }
}

#[test]
fn colors_and_times_are_right() {
    let (gpu, window) = (Gpu::new().unwrap(), TestWindow::open(1280, 720));
    let movie = record(&gpu, plan(&gpu, &window, &folder("colors")), 2.0);
    assert!((1.9..2.3).contains(&movie.seconds), "{movie:?}");
    let mut last = -1.0;
    let count = pictures(&movie.file, |time, image| {
        assert_eq!(image.size, [1280, 720]);
        assert_color(image, 0.25, 0.25, RED);
        assert_color(image, 0.75, 0.25, GREEN);
        assert_color(image, 0.25, 0.75, BLUE);
        assert_color(image, 0.75, 0.75, WHITE);
        // The border between the colors is sharp.
        assert_color(image, 0.5 - 3.0 / 1280.0, 0.25, RED);
        assert_color(image, 0.5 + 3.0 / 1280.0, 0.25, GREEN);
        assert!(time > last, "{time} after {last}");
        last = time;
    });
    // Nearly no picture is left out.
    let expected = movie.seconds * 30.0;
    assert!(count as f64 > expected * 0.85, "{count} of {expected}");
    assert!((last - movie.seconds).abs() < 0.1, "{last} {movie:?}");
}

#[test]
fn all_screens_in_one_movie() {
    let gpu = Gpu::new().unwrap();
    let screens = screens();
    assert!(!screens.is_empty(), "this test needs a screen");
    let places = pack(&screens.iter().map(|s| s.place).collect::<Vec<_>>());
    let whole = bounds(&places);
    let size = movie_size(whole);
    let scale = size[0] as f32 / whole.x;
    let open = |handle| Arc::new(Capture::open(&gpu, Target::Screen(handle)).unwrap());
    let captures = screens.iter().zip(places);
    let plan = Plan {
        size,
        fps: 30,
        captures: captures
            .map(|(s, place)| (open(s.handle), place * scale))
            .collect(),
        camera: None,
        sounds: Vec::new(),
        file: new_file(&folder("screens")),
    };
    let movie = record(&gpu, plan, 1.5);
    assert_eq!(first_picture(&movie.file).size, size);
    assert!(movie.seconds > 1.0, "{movie:?}");
}

#[test]
fn camera_is_on_top() {
    let (gpu, window) = (Gpu::new().unwrap(), TestWindow::open(1280, 720));
    let folder = folder("camera");
    let yellow = Image {
        size: [320, 240],
        pixels: [0, 210, 240, 0].repeat(320 * 240),
    };
    let camera = Arc::new(Camera::still(yellow));
    for (corner, below) in Corner::ALL.into_iter().zip([RED, GREEN, BLUE, WHITE]) {
        let mut plan = plan(&gpu, &window, &folder);
        plan.camera = Some((camera.clone(), CameraPlace::Corner(corner, Size::Medium)));
        let movie = record(&gpu, plan, 0.2);
        let image = first_picture(&movie.file);
        let place = camera_place(
            vec2(1280.0, 720.0),
            vec2(320.0, 240.0),
            corner,
            Size::Medium,
        );
        let at = |pos: Pos2| (pos.x / 1280.0, pos.y / 720.0);
        let (x, y) = at(place.center());
        assert_color(&image, x, y, [240, 210, 0]);
        let (x, y) = at(place.left_center() + vec2(6.0, 0.0));
        assert_color(&image, x, y, [240, 210, 0]);
        // The round corner shows what is behind.
        let (x, y) = at(place.left_top() + vec2(1.0, 1.0));
        assert_color(&image, x, y, below);
    }
    // Without anything else, the camera fills the movie.
    let mut plan = plan(&gpu, &window, &folder);
    plan.size = [320, 240];
    plan.captures.clear();
    plan.camera = Some((camera, CameraPlace::Everywhere));
    let movie = record(&gpu, plan, 0.2);
    let image = first_picture(&movie.file);
    assert_eq!(image.size, [320, 240]);
    assert_color(&image, 0.02, 0.02, [240, 210, 0]);
}

#[test]
fn pauses_are_left_out() {
    let (gpu, window) = (Gpu::new().unwrap(), TestWindow::open(640, 360));
    let recorder = Recorder::start(gpu.clone(), plan(&gpu, &window, &folder("pause")), || {});
    wait_until(&recorder, 0.6);
    recorder.pause();
    assert!(recorder.is_paused());
    let before = recorder.seconds();
    window.look(1);
    sleep(1000);
    assert_eq!(recorder.seconds(), before);
    window.look(2);
    sleep(100);
    recorder.resume();
    wait_until(&recorder, 1.2);
    let movie = recorder.finish().unwrap();
    assert!((1.15..1.4).contains(&movie.seconds), "{movie:?}");
    let mut last = 0.0;
    pictures(&movie.file, |time, image| {
        // It was black during the pause.
        let expected = if time < before - 0.05 { RED } else { WHITE };
        if (time - before).abs() > 0.05 {
            assert_color(image, 0.25, 0.25, expected);
        }
        assert!(time - last < 0.15, "a gap from {last} to {time}");
        last = time;
    });
}

#[test]
fn windows_can_change_their_size_and_close() {
    let (gpu, window) = (Gpu::new().unwrap(), TestWindow::open(800, 600));
    let recorder = Recorder::start(gpu.clone(), plan(&gpu, &window, &folder("resize")), || {});
    wait_until(&recorder, 0.5);
    window.resize(400, 600);
    wait_until(&recorder, 1.2);
    window.close();
    // Nobody stops it.
    let start = Instant::now();
    while recorder.result().is_none() && start.elapsed() < Duration::from_secs(10) {
        sleep(10);
    }
    let movie = recorder.result().expect("it ended by itself").unwrap();
    assert!(movie.note.as_ref().unwrap().contains("closed"), "{movie:?}");
    let mut images = Vec::new();
    pictures(&movie.file, |_, image| images.push(image.clone()));
    assert_color(&images[0], 0.1, 0.1, RED);
    // Then there is black on both sides.
    let late = &images[images.len() - 8];
    assert_eq!(late.size, [800, 600]);
    assert_color(late, 0.1, 0.1, BLACK);
    assert_color(late, 0.4, 0.25, RED);
    assert_color(late, 0.9, 0.9, BLACK);
}

/// One can look at something else while an app is recorded.
#[test]
fn covered_windows_go_on() {
    let (gpu, _front) = (Gpu::new().unwrap(), TestWindow::open(900, 700));
    let window = TestWindow::open(640, 360);
    let recorder = Recorder::start(gpu.clone(), plan(&gpu, &window, &folder("covered")), || {});
    for (i, look) in [1, 2, 1, 2].into_iter().enumerate() {
        wait_until(&recorder, (i + 1) as f64 * 0.4);
        window.look(look);
    }
    wait_until(&recorder, 2.0);
    let movie = recorder.finish().unwrap();
    let mut changes = 0;
    let mut last = None;
    pictures(&movie.file, |_, image| {
        let color = color(image, 0.25, 0.25).map(|value| value > 128);
        changes += (last.is_some() && last != Some(color)) as i32;
        last = Some(color);
    });
    assert_eq!(changes, 4);
}

#[test]
fn problems_are_explained() {
    let (gpu, window) = (Gpu::new().unwrap(), TestWindow::open(640, 360));
    let folder = folder("problems");
    std::fs::write(folder.join("file"), "not a folder").unwrap();
    let mut plan = plan(&gpu, &window, &folder);
    plan.file = folder.join("file").join("movie.mp4");
    let error = Recorder::start(gpu, plan, || {}).finish().unwrap_err();
    assert!(error.starts_with("Could not save to"), "{error}");
}

#[test]
fn lists_what_is_there() {
    system::start();
    let sources = Sources::list();
    assert_eq!(sources.screens[0].name, "Screen 1");
    assert!(sources.screens.iter().all(|s| s.place.width() >= 640.0));
    assert!(
        sources
            .windows
            .iter()
            .all(|w| !w.title.is_empty() && !w.app.is_empty())
    );
    assert!(
        sources
            .microphones
            .iter()
            .all(|m| !m.id.is_empty() && !m.name.is_empty())
    );
    assert!(
        sources
            .cameras
            .iter()
            .all(|c| !c.id.is_empty() && !c.name.is_empty())
    );
}

/// How much of a very high tone is in a few milliseconds of sound. Music has hardly any of it.
fn high_tone(sound: &[f32]) -> f32 {
    let turn = |i: usize| i as f32 * TONE / RATE as f32 * std::f32::consts::TAU;
    let part = |wave: fn(f32) -> f32| {
        let sum: f32 = sound
            .iter()
            .enumerate()
            .map(|(i, s)| s * wave(turn(i)))
            .sum();
        sum * 2.0 / sound.len() as f32
    };
    part(f32::sin).hypot(part(f32::cos))
}

const TONE: f32 = 15_000.0;

/// Plays a quiet and very high tone, together with a white flash.
#[test]
#[ignore = "needs speakers"]
fn sound_and_pictures_fit_together() {
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;
    system::start();
    let (gpu, window) = (Gpu::new().unwrap(), TestWindow::open(640, 360));
    window.look(1);
    let mut plan = plan(&gpu, &window, &folder("sync"));
    plan.fps = 60;
    let listener = Arc::new(Listener::open(Source::Computer));
    plan.sounds.push(listener.clone());
    let format = WAVEFORMATEX {
        wFormatTag: 3,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    let (client, player) = unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags,
                SECOND / 10,
                0,
                &format,
                None,
            )
            .unwrap();
        let player: IAudioRenderClient = client.GetService().unwrap();
        (client, player)
    };
    let recorder = Recorder::start(gpu, plan, || {});
    wait_until(&recorder, 1.0);
    // The flash and the tone, each with the moment when it can be noticed.
    let flash = now();
    window.look(2);
    let room = unsafe { client.GetBufferSize().unwrap() };
    let tone = |i: u32| (i as f32 * TONE / RATE as f32 * std::f32::consts::TAU).sin() * 0.02;
    unsafe {
        let data = player.GetBuffer(room).unwrap().cast::<f32>();
        for i in 0..room {
            *data.add(i as usize * 2) = tone(i);
            *data.add(i as usize * 2 + 1) = tone(i);
        }
        player.ReleaseBuffer(room, 0).unwrap();
    }
    let played = now();
    unsafe { client.Start().unwrap() };
    wait_until(&recorder, 2.0);
    let movie = recorder.finish().unwrap();
    assert_eq!(movie.note, None);
    assert_eq!(listener.problem(), None);

    let mut white = None;
    pictures(&movie.file, |time, image| {
        if white.is_none() && color(image, 0.5, 0.5)[0] > 128 {
            white = Some(time);
        }
    });
    let sound = sound(&movie.file);
    let length = sound.len() as f64 / RATE as f64;
    assert!((length - movie.seconds).abs() < 0.1, "{length} {movie:?}");
    let parts: Vec<f32> = sound.windows(240).step_by(48).map(high_tone).collect();
    let loud = parts.iter().position(|tone| *tone > 0.008).expect("a tone");
    // The tone fills half of the part where it is first found.
    let (white, loud) = (
        white.expect("a flash"),
        (loud * 48 + 120) as f64 / RATE as f64,
    );
    let expected = (played - flash) as f64 / SECOND as f64;
    let late = loud - white - expected;
    println!("The sound comes {:.0} ms after the picture.", late * 1000.0);
    assert!(late.abs() < 0.06, "{late}");
}

/// Only looks at how loud it is, and keeps nothing.
#[test]
#[ignore = "needs a microphone"]
fn microphones_can_be_heard() {
    system::start();
    let devices = Sources::list().microphones;
    let mut choices = vec![None];
    choices.extend(devices.into_iter().map(|device| Some(device.id)));
    for id in choices {
        let listener = Listener::open(Source::Microphone(id.clone()));
        let clock = Arc::new(Clock::start(now()));
        listener.record(clock);
        sleep(800);
        println!("{id:?}: loudness {}", listener.take_peak());
        assert_eq!(listener.problem(), None);
    }
    // One that was unplugged.
    let listener = Listener::open(Source::Microphone(Some("gone".to_owned())));
    sleep(500);
    let problem = listener.problem().or_else(|| {
        sleep(500);
        listener.problem()
    });
    println!("{problem:?}");
    assert!(problem.unwrap().starts_with("Could not use the microphone"));
}
