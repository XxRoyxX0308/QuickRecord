//! Drives the real window contents with simulated mouse and keyboard, off screen.
//! Set QUICKRECORD_SHOTS to a folder to also save screenshots.

mod common;

use common::{first_picture, folder};
use eframe::egui::{Color32, ColorImage, Key, Modifiers, Rect, Role, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use quickrecord::app::{MIN_SIZE, QuickRecord, SIZE};
use quickrecord::layout::Corner;
use quickrecord::previews::Subject;
use quickrecord::sources::{Device, Screen, Sources, Target, Window as App};
use quickrecord::store::{Mode, Store};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Window {
    harness: Harness<'static, Option<QuickRecord>>,
    dir: PathBuf,
}

impl Window {
    /// Shows made-up screens and apps.
    fn open(name: &str) -> Window {
        Window::open_with(folder(name), SIZE, false)
    }

    fn open_with(dir: PathBuf, size: Vec2, live: bool) -> Window {
        let store = dir.clone();
        let mut harness = Harness::builder().with_size(size).wgpu().build_ui_state(
            move |ui, app: &mut Option<QuickRecord>| match app {
                Some(app) => app.draw(ui),
                // Fonts take effect on the next frame, so draw nothing on the first one.
                None => {
                    let store = Store::new(store.clone());
                    *app = Some(QuickRecord::new(ui.ctx(), Some(store), live));
                }
            },
            None,
        );
        harness.run_steps(3);
        let mut window = Window { harness, dir };
        if !live {
            window.app().show(made_up());
            window.paint_previews();
            window.harness.run_steps(2);
        }
        window
    }

    fn app(&mut self) -> &mut QuickRecord {
        self.harness.state_mut().as_mut().unwrap()
    }

    fn paint_previews(&mut self) {
        let sources = made_up();
        let screens = sources.screens.iter().map(|s| Target::Screen(s.handle));
        let windows = sources.windows.iter().filter(|w| !w.minimized);
        let windows = windows.map(|w| Target::Window(w.handle));
        for (i, target) in screens.chain(windows).enumerate() {
            self.app()
                .previews()
                .put(Subject::Target(target), desktop(i));
        }
        self.app().previews().put(Subject::Camera, face());
    }

    /// The previews of the camera are forgotten while it is off.
    fn switch_camera_on(&mut self) {
        self.harness
            .get_by_role_and_label(Role::Switch, "Camera")
            .click();
        self.harness.run_steps(3);
        self.paint_previews();
        self.harness.run_steps(12);
    }

    /// Clicks something with exactly this name.
    fn choose(&mut self, name: &str) {
        self.harness.get_by_label(name).click();
        self.harness.run_steps(3);
    }

    fn click(&mut self, name: &str) {
        self.harness.get_by_label_contains(name).click();
        self.harness.run_steps(3);
    }

    fn shows(&self, text: &str) -> bool {
        self.harness
            .query_all_by_label_contains(text)
            .next()
            .is_some()
    }

    fn is_on(&self, name: &str) -> bool {
        let node = self.harness.get_by_label(name);
        format!("{:?}", node.accesskit_node().toggled()) == "Some(True)"
    }

    fn wait_for(&mut self, what: &str, mut done: impl FnMut(&mut Window) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < Duration::from_secs(40),
                "waited too long: {what}"
            );
            std::thread::sleep(Duration::from_millis(15));
            self.harness.step();
        }
        self.harness.run_steps(2);
    }

    fn shot(&mut self, name: &str) {
        if let Some(folder) = std::env::var_os("QUICKRECORD_SHOTS") {
            let image = self.harness.render().unwrap();
            image
                .save(PathBuf::from(folder).join(format!("{name}.png")))
                .unwrap();
        }
    }
}

fn made_up() -> Sources {
    let screen = |handle, x, y, w, h| Screen {
        handle,
        id: format!("DISPLAY{handle}"),
        name: format!("Screen {handle}"),
        place: Rect::from_min_size(pos2(x, y), vec2(w, h)),
    };
    let app = |handle, app: &str, title: &str| App {
        handle,
        app: app.to_owned(),
        title: title.to_owned(),
        minimized: handle == 13,
    };
    let device = |name: &str| Device {
        id: name.to_lowercase(),
        name: name.to_owned(),
    };
    Sources {
        screens: vec![
            screen(1, 0.0, 0.0, 2560.0, 1440.0),
            screen(2, 2560.0, 180.0, 1920.0, 1080.0),
        ],
        windows: vec![
            app(
                11,
                "Google Chrome",
                "How to bake bread at home, step by step - Google Chrome",
            ),
            app(
                12,
                "Visual Studio Code",
                "main.rs - QuickRecord - Visual Studio Code",
            ),
            app(13, "Spotify", "Spotify Premium"),
            app(
                14,
                "Notepad",
                "\u{6703}\u{8b70}\u{7d00}\u{9304}.txt - Notepad",
            ),
        ],
        cameras: vec![device("HD Webcam"), device("Phone")],
        microphones: vec![device("Headset (USB)")],
    }
}

/// Something that looks a little like a desktop.
fn desktop(kind: usize) -> ColorImage {
    let back = [
        [52, 88, 120],
        [70, 104, 84],
        [235, 238, 240],
        [36, 39, 48],
        [240, 236, 226],
    ];
    let [r, g, b] = back[kind % back.len()];
    let mut pixels = vec![Color32::from_rgb(r, g, b); 640 * 360];
    for (y, row) in pixels.chunks_mut(640).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let line =
                y % 18 < 5 && (40..360 + (y * 37 % 200)).contains(&x) && (40..300).contains(&y);
            if line {
                *pixel = Color32::from_rgb(r / 2 + 70, g / 2 + 70, b / 2 + 70);
            } else if y > 340 {
                *pixel = Color32::from_rgb(28, 30, 36);
            }
        }
    }
    ColorImage::new([640, 360], pixels)
}

fn face() -> ColorImage {
    let mut pixels = vec![Color32::from_rgb(196, 178, 160); 320 * 180];
    for (y, row) in pixels.chunks_mut(320).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let at = |cx: f32, cy: f32, w: f32, h: f32| {
                ((x as f32 - cx) / w).powi(2) + ((y as f32 - cy) / h).powi(2) < 1.0
            };
            if at(160.0, 80.0, 34.0, 44.0) {
                *pixel = Color32::from_rgb(228, 182, 150);
            } else if at(160.0, 190.0, 80.0, 64.0) {
                *pixel = Color32::from_rgb(58, 84, 110);
            }
        }
    }
    ColorImage::new([320, 180], pixels)
}

#[test]
fn choosing_screens() {
    let mut window = Window::open("screens");
    // The first screen is chosen from the start.
    assert!(window.is_on("Screen 1") && !window.is_on("Screen 2"));
    assert!(window.shows("Records Screen 1 and computer sound."));
    window.shot("screens-one");
    window.choose("Screen 2");
    assert!(window.is_on("Screen 1") && window.is_on("Screen 2"));
    assert!(window.shows("Records Screen 1, Screen 2 and computer sound."));
    window.shot("screens-both");
    window.choose("Screen 1");
    window.choose("Screen 2");
    assert!(window.shows("Click at least one screen."));
    let record = window.harness.get_by_label_contains("  Record");
    assert!(record.accesskit_node().is_disabled());
    window.shot("screens-none");
}

#[test]
fn choosing_an_app() {
    let mut window = Window::open("apps");
    window.click("One app");
    assert!(window.shows("Click the app that you want to record."));
    window.shot("apps");
    window.click("Visual Studio Code");
    assert!(window.shows("Records Visual Studio Code and computer sound."));
    window.switch_camera_on();
    window.click("Top left");
    window.shot("apps-chosen");
    // It is closed, so it cannot be recorded anymore.
    let mut sources = made_up();
    sources.windows.remove(1);
    window.app().show(sources);
    window.harness.run_steps(2);
    assert!(window.shows("Click the app that you want to record."));
}

#[test]
fn camera_on_top_or_alone() {
    let mut window = Window::open("camera");
    assert!(!window.shows("Top left"));
    window.switch_camera_on();
    assert!(window.shows("Records Screen 1, the camera and computer sound."));
    window.choose("Screen 2");
    window.click("Bottom left");
    window.choose("Large");
    assert_eq!(window.app().settings().corner, Corner::BottomLeft);
    window.harness.run_steps(12);
    window.shot("camera-on-top");
    window.click("Only camera");
    assert!(window.shows("Records the camera and computer sound."));
    assert!(!window.shows("Bottom left"));
    window.shot("camera-alone");

    let mut sources = made_up();
    sources.cameras.clear();
    window.app().show(sources);
    window.harness.run_steps(3);
    assert!(window.shows("No camera is connected."));
    window.shot("camera-missing");
}

#[test]
fn choices_come_back() {
    let dir = folder("choices");
    let mut window = Window::open_with(dir.clone(), SIZE, false);
    window.choose("Screen 2");
    window.choose("Microphone");
    window.click("60, smoother");
    window.shot("microphone");
    window.click("One app");
    drop(window);
    let mut window = Window::open_with(dir, SIZE, false);
    let settings = window.app().settings();
    assert_eq!(
        (settings.mode, settings.fps, settings.microphone),
        (Mode::App, 60, true)
    );
    window.click("Screens");
    assert!(window.is_on("Screen 1") && window.is_on("Screen 2"));
    // The chosen screens are not there, but one can still record.
    let mut sources = made_up();
    sources
        .screens
        .iter_mut()
        .for_each(|screen| screen.id += " new");
    window.app().show(sources);
    window.harness.run_steps(2);
    assert!(window.is_on("Screen 1") && !window.is_on("Screen 2"));
}

#[test]
fn fits_into_the_smallest_window() {
    let mut window = Window::open_with(folder("small"), MIN_SIZE, false);
    window.switch_camera_on();
    window.choose("Microphone");
    window.harness.run_steps(12);
    window.shot("small");
    window.click("One app");
    window.shot("small-apps");
    let record = window.harness.get_by_label_contains("  Record").rect();
    assert!(record.max.y <= MIN_SIZE.y, "{record:?}");
}

#[test]
fn works_with_the_keyboard() {
    let mut window = Window::open("keyboard");
    window.harness.get_by_label("Screen 2").focus();
    window.harness.run_steps(2);
    window
        .harness
        .key_press_modifiers(Modifiers::NONE, Key::Space);
    window.harness.run_steps(3);
    assert!(window.is_on("Screen 2"));
    window.shot("keyboard");
}

/// Records the real screen, from the first click to the finished file.
#[test]
fn records_the_real_screen() {
    let mut window = Window::open_with(folder("real"), SIZE, true);
    let movies = window.dir.join("movies");
    window.app().save_in(movies.clone());
    let record = format!("{}  Record", egui_phosphor::fill::RECORD);
    window.wait_for("the first picture", |w| {
        !w.harness
            .get_by_label(&record)
            .accesskit_node()
            .is_disabled()
    });
    window.click(&record);
    window.shot("bar-start");
    window.wait_for("the start", |w| {
        w.app().recording().is_some_and(|s| s > 1.0)
    });
    window.shot("bar");
    window.click("Pause");
    let paused = window.app().recording().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    window.harness.run_steps(2);
    window.shot("bar-paused");
    assert_eq!(window.app().recording(), Some(paused));
    window.click("Resume");
    window.wait_for("more", |w| w.app().recording().unwrap() > paused + 0.3);
    window.click("Stop");
    window.wait_for("the movie", |w| w.app().movie().is_some());
    let movie = window.app().movie().unwrap().clone();
    assert_eq!(movie.note, None);
    assert_eq!(movie.file.parent(), Some(movies.as_path()));
    assert!(
        (paused + 0.3..paused + 1.5).contains(&movie.seconds),
        "{movie:?}"
    );
    assert!(window.shows("Saved Recording 20"));
    let screen = window.app().sources().screens[0].place.size();
    let size = first_picture(&movie.file).size;
    assert_eq!(vec2(size[0] as f32, size[1] as f32), screen);
}
