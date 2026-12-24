//! The window: choosing what to record, and a small bar while recording.

use crate::Result;
use crate::display::{self, Overlay};
use crate::gpu::Picture;
use crate::hotkey::{self, Hotkey};
use crate::layout::{Corner, Size, bounds, movie_size, pack};
use crate::live::{Live, Wanted};
use crate::previews::{Previews, Subject};
use crate::recorder::{CameraPlace, Movie, Plan, Recorder, new_file};
use crate::sound::Listener;
use crate::sources::{self, Device, Screen, Sources, Target};
use crate::store::{Mode, Settings, Store};
use crate::theme::{self, bold};
use eframe::egui::{
    self, Align, Align2, Frame, Layout, Margin, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui,
    Vec2, ViewportCommand, WidgetInfo, WindowLevel, vec2,
};
use egui_phosphor::fill as icon;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

pub const SIZE: Vec2 = vec2(1080.0, 720.0);
pub const MIN_SIZE: Vec2 = vec2(900.0, 640.0);
/// Size of the window while recording.
const BAR: Vec2 = vec2(480.0, 72.0);
const SIDE: f32 = 300.0;

enum Message {
    Hotkey,
    Folder(Option<PathBuf>),
}

enum Stage {
    Ready,
    Recording(Recorder),
    Done(Movie),
}

pub struct QuickRecord {
    ctx: egui::Context,
    store: Option<Store>,
    settings: Settings,
    /// What the file with the settings contains.
    saved: Settings,
    /// Is missing in tests, and if the graphics card does not work.
    live: Option<Live>,
    sources: Sources,
    /// The window of the app to record. Handles do not survive a restart, so it is not saved.
    window: Option<isize>,
    previews: Previews,
    /// Windows that already got a picture.
    seen: HashSet<isize>,
    stage: Stage,
    /// Since when the recording should start, as soon as everything is there.
    starting: Option<Instant>,
    error: Option<String>,
    hotkey: Option<Hotkey>,
    /// How loud the computer and the microphone are now.
    loudness: [f32; 2],
    is_bar: bool,
    /// Size of the window before it became a bar, or `None` if it was maximized.
    size_before: Option<Vec2>,
    dialog_open: bool,
    messages: (Sender<Message>, Receiver<Message>),
}

impl QuickRecord {
    /// Without `live`, nothing real is opened, and tests decide what there is.
    pub fn new(ctx: &egui::Context, store: Option<Store>, live: bool) -> QuickRecord {
        theme::apply(ctx);
        let settings = store.as_ref().map(Store::load).unwrap_or_default();
        let messages = channel();
        let (mut hotkey, mut error) = (None, None);
        let live = live.then(|| {
            // The window would only be in the way in a recording.
            ctx.send_viewport_cmd(ViewportCommand::ContentProtected(true));
            let (tx, repaint) = (messages.0.clone(), ctx.clone());
            hotkey = Hotkey::listen(move || {
                let _ = tx.send(Message::Hotkey);
                repaint.request_repaint();
            });
            let repaint = ctx.clone();
            Live::start(move || repaint.request_repaint())
        });
        let live = live.and_then(|live| live.map_err(|problem| error = Some(problem)).ok());
        QuickRecord {
            ctx: ctx.clone(),
            store,
            saved: settings.clone(),
            settings,
            live,
            sources: Sources::default(),
            window: None,
            previews: Previews::new(ctx),
            seen: HashSet::new(),
            stage: Stage::Ready,
            starting: None,
            error,
            hotkey,
            loudness: [0.0; 2],
            is_bar: false,
            size_before: Some(SIZE),
            dialog_open: false,
            messages,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn previews(&mut self) -> &mut Previews {
        &mut self.previews
    }

    pub fn sources(&self) -> &Sources {
        &self.sources
    }

    /// Length of the running recording, or `None` if there is none.
    pub fn recording(&self) -> Option<f64> {
        match &self.stage {
            Stage::Recording(recorder) => Some(recorder.seconds()),
            _ => None,
        }
    }

    pub fn movie(&self) -> Option<&Movie> {
        match &self.stage {
            Stage::Done(movie) => Some(movie),
            _ => None,
        }
    }

    pub fn save_in(&mut self, folder: PathBuf) {
        self.settings.folder = folder;
    }

    /// Takes over a new list of what can be recorded.
    pub fn show(&mut self, sources: Sources) {
        self.sources = sources;
        let windows = &self.sources.windows;
        let there = |handle: &isize| windows.iter().any(|w| w.handle == *handle);
        self.window = self.window.filter(there);
        let gone: Vec<isize> = self.seen.iter().copied().filter(|h| !there(h)).collect();
        for handle in gone {
            self.seen.remove(&handle);
            self.previews
                .forget(Subject::Target(Target::Window(handle)));
        }
    }

    fn is_chosen(&self, screen: &Screen) -> bool {
        let first = self.sources.screens.first();
        match &self.settings.screens {
            // The chosen ones can all be unplugged.
            Some(ids)
                if ids.is_empty() || self.sources.screens.iter().any(|s| ids.contains(&s.id)) =>
            {
                ids.contains(&screen.id)
            }
            _ => first == Some(screen),
        }
    }

    fn chosen_screens(&self) -> Vec<&Screen> {
        let screens = self.sources.screens.iter();
        screens.filter(|screen| self.is_chosen(screen)).collect()
    }

    fn chosen_camera(&self) -> Option<&Device> {
        let cameras = &self.sources.cameras;
        let chosen = |camera: &&Device| Some(&camera.id) == self.settings.camera_id.as_ref();
        cameras.iter().find(chosen).or(cameras.first())
    }

    /// Whether the camera is part of the movie.
    fn with_camera(&self) -> bool {
        self.settings.mode == Mode::Camera || self.settings.camera
    }

    fn overlay(&self) -> Option<Overlay> {
        let shown = self.settings.camera && self.chosen_camera().is_some();
        shown.then_some(Overlay {
            corner: self.settings.corner,
            size: self.settings.size,
        })
    }

    /// What has to be switched on for the window and for the movie.
    fn wanted(&self) -> Wanted {
        let recording = matches!(self.stage, Stage::Recording(_));
        let targets = match self.settings.mode {
            // The display shows all of them, so that one can choose.
            Mode::Screens => {
                let screens = self.sources.screens.iter();
                let needed = screens.filter(|screen| !recording || self.is_chosen(screen));
                needed.map(|screen| Target::Screen(screen.handle)).collect()
            }
            Mode::App => self.window.map(Target::Window).into_iter().collect(),
            Mode::Camera => Vec::new(),
        };
        let camera = self.chosen_camera().filter(|_| self.with_camera());
        let microphones = &self.sources.microphones;
        let microphone = self.settings.microphone_id.clone();
        let microphone = microphone.filter(|id| microphones.iter().any(|m| m.id == *id));
        Wanted {
            targets,
            camera: camera.map(|camera| camera.id.clone()),
            computer: self.settings.computer,
            microphone: self.settings.microphone.then_some(microphone),
        }
    }

    /// Whether there is still something to choose before recording.
    fn to_choose(&self) -> Option<&'static str> {
        match self.settings.mode {
            Mode::Screens if self.chosen_screens().is_empty() => Some("Click at least one screen."),
            Mode::App if self.window.is_none() => Some("Click the app that you want to record."),
            Mode::Camera if self.chosen_camera().is_none() => Some("No camera is connected."),
            _ => None,
        }
    }

    /// Everything that a recording needs except for the file, or a sentence about what is missing.
    fn plan(&self) -> Result<Plan> {
        if let Some(problem) = self.to_choose() {
            return Err(problem.to_owned());
        }
        let live = self
            .live
            .as_ref()
            .ok_or("The graphics card cannot be used.")?;
        let waiting = || "Waiting for the first picture…".to_owned();
        let size = |[width, height]: [u32; 2]| vec2(width as f32, height as f32);
        let camera = if self.with_camera() && self.chosen_camera().is_some() {
            let camera = live.camera().ok_or_else(waiting)?;
            if let Some(problem) = camera.problem() {
                return Err(problem);
            }
            let image = camera.latest().ok_or("Waiting for the camera…")?;
            Some((camera.clone(), size(image.size)))
        } else {
            None
        };
        let (content, captures) = match self.settings.mode {
            Mode::Screens => {
                let screens = self.chosen_screens();
                let places = pack(&screens.iter().map(|s| s.place).collect::<Vec<_>>());
                let captures = screens.iter().zip(&places).map(|(screen, place)| {
                    let capture = live.capture(Target::Screen(screen.handle));
                    let capture = capture.filter(|capture| capture.latest().is_some());
                    Ok((capture.ok_or_else(waiting)?.clone(), *place))
                });
                (bounds(&places), captures.collect::<Result<Vec<_>>>()?)
            }
            Mode::App => {
                let window = self.window.map(Target::Window);
                let capture = window.and_then(|window| live.capture(window));
                let capture = capture.ok_or("Windows does not allow recording this app.")?;
                let size = size(capture.latest().ok_or_else(waiting)?.size);
                let place = Rect::from_min_size(Pos2::ZERO, size);
                (size, vec![(capture.clone(), place)])
            }
            Mode::Camera => {
                let (_, size) = camera.as_ref().ok_or_else(waiting)?;
                (*size, Vec::new())
            }
        };
        let movie = movie_size(content);
        let scale = movie[0] as f32 / content.x;
        let captures = captures.into_iter();
        let place = match self.settings.mode {
            Mode::Camera => CameraPlace::Everywhere,
            _ => CameraPlace::Corner(self.settings.corner, self.settings.size),
        };
        Ok(Plan {
            size: movie,
            fps: self.settings.fps,
            captures: captures
                .map(|(capture, at)| (capture, at * scale))
                .collect(),
            camera: camera.map(|(camera, _)| (camera, place)),
            sounds: [live.computer(), live.microphone()]
                .into_iter()
                .flatten()
                .cloned()
                .collect(),
            file: PathBuf::new(),
        })
    }

    /// Says in one sentence what the movie will contain.
    fn summary(&self) -> String {
        let mut parts = match self.settings.mode {
            Mode::Screens => self
                .chosen_screens()
                .iter()
                .map(|s| s.name.clone())
                .collect(),
            Mode::App => {
                let window = self
                    .sources
                    .windows
                    .iter()
                    .find(|w| Some(w.handle) == self.window);
                window
                    .map(|window| window.app.clone())
                    .into_iter()
                    .collect()
            }
            Mode::Camera => vec!["the camera".to_owned()],
        };
        if self.overlay().is_some() && self.settings.mode != Mode::Camera {
            parts.push("the camera".to_owned());
        }
        if self.settings.computer {
            parts.push("computer sound".to_owned());
        }
        if self.settings.microphone {
            parts.push("the microphone".to_owned());
        }
        let last = parts.pop().unwrap_or_default();
        if parts.is_empty() {
            format!("Records {last}.")
        } else {
            format!("Records {} and {last}.", parts.join(", "))
        }
    }

    fn start(&mut self) {
        self.error = None;
        match (self.plan(), &self.live) {
            (Ok(mut plan), Some(live)) => {
                plan.file = new_file(&self.settings.folder);
                let ctx = self.ctx.clone();
                let on_end = move || ctx.request_repaint();
                self.stage = Stage::Recording(Recorder::start(live.gpu.clone(), plan, on_end));
            }
            (Err(problem), _) => self.error = Some(problem),
            _ => {}
        }
    }

    fn become_bar(&mut self) {
        self.size_before = self.ctx.input(|i| {
            let window = i.viewport();
            let size = window.inner_rect.map_or(SIZE, |rect| rect.size());
            (window.maximized != Some(true)).then_some(size)
        });
        self.ctx
            .send_viewport_cmd(ViewportCommand::Maximized(false));
        self.ctx
            .send_viewport_cmd(ViewportCommand::MinInnerSize(BAR));
        self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(BAR));
        let on_top = ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop);
        self.ctx.send_viewport_cmd(on_top);
    }

    fn become_window(&mut self) {
        let normal = ViewportCommand::WindowLevel(WindowLevel::Normal);
        self.ctx.send_viewport_cmd(normal);
        self.ctx
            .send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
        let size = self.size_before.unwrap_or(SIZE);
        self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        if self.size_before.is_none() {
            self.ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
    }

    fn pick_folder(&mut self) {
        if std::mem::replace(&mut self.dialog_open, true) {
            return;
        }
        let (tx, ctx) = (self.messages.0.clone(), self.ctx.clone());
        let start = self.settings.folder.clone();
        std::thread::spawn(move || {
            // The folder is only made when the first movie is saved.
            let there = start.ancestors().find(|folder| folder.is_dir());
            let mut dialog = rfd::FileDialog::new();
            if let Some(there) = there {
                dialog = dialog.set_directory(there);
            }
            let _ = tx.send(Message::Folder(dialog.pick_folder()));
            ctx.request_repaint();
        });
    }

    /// Everything that has to go on even if the window is hidden.
    fn update(&mut self, hidden: bool) {
        while let Ok(message) = self.messages.1.try_recv() {
            match message {
                Message::Hotkey => match &self.stage {
                    Stage::Recording(recorder) => recorder.stop(),
                    _ => self.starting = Some(Instant::now()),
                },
                Message::Folder(folder) => {
                    self.dialog_open = false;
                    if let Some(folder) = folder {
                        self.settings.folder = folder;
                    }
                }
            }
        }
        if let Some(sources) = self.live.as_ref().and_then(Live::new_sources) {
            self.show(sources);
        }
        if let Stage::Recording(recorder) = &self.stage
            && let Some(result) = recorder.result()
        {
            self.stage = Stage::Ready;
            match result {
                Ok(movie) => self.stage = Stage::Done(movie),
                Err(error) => self.error = Some(error),
            }
        }

        let recording = matches!(self.stage, Stage::Recording(_));
        // A hidden window has no use for the camera and the microphone.
        let wanted = if hidden && !recording && self.starting.is_none() {
            Wanted::default()
        } else {
            self.wanted()
        };
        if let Some(live) = &mut self.live {
            live.set(&wanted);
            let levels = [live.computer(), live.microphone()];
            for (level, listener) in self.loudness.iter_mut().zip(levels) {
                let peak = listener.map_or(0.0, |listener| listener.take_peak());
                *level = peak.max(*level * 0.85);
            }
            if !recording {
                let pictures = || {
                    let captures = live.captures().filter_map(|(target, capture)| {
                        let picture = Picture::Texture(capture.latest()?);
                        Some((Subject::Target(target), picture))
                    });
                    let camera = live.camera().and_then(|camera| camera.latest());
                    let camera = camera.map(|image| (Subject::Camera, Picture::Image(image)));
                    captures.chain(camera).collect()
                };
                self.previews.update(&live.gpu, pictures);
            }
            if !recording && !hidden && self.settings.mode == Mode::App {
                let new = self.sources.windows.iter().filter(|w| !w.minimized);
                let new: Vec<isize> = new
                    .map(|w| w.handle)
                    .filter(|h| self.seen.insert(*h))
                    .collect();
                if !new.is_empty() {
                    let targets = new.into_iter().map(Target::Window).collect();
                    self.previews.snapshot(&live.gpu, targets);
                }
            }
        }
        if let Some(since) = self.starting {
            match self.plan() {
                Err(problem) if since.elapsed() > Duration::from_secs(5) => {
                    self.starting = None;
                    self.error = Some(problem);
                }
                Err(_) => {}
                Ok(_) => {
                    self.starting = None;
                    self.start();
                    if hidden {
                        sources::show_own_window();
                    }
                }
            }
        }
        if wanted.camera.is_none() {
            self.previews.forget(Subject::Camera);
        }
        if self.settings != self.saved {
            self.saved = self.settings.clone();
            if let Some(store) = &self.store {
                // Not worth a message, as nothing but a few choices would be lost.
                let _ = store.save(&self.settings);
            }
        }
        if self.live.is_some() {
            let pause = if recording { 100 } else { 33 };
            self.ctx.request_repaint_after(Duration::from_millis(pause));
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        self.update(false);
        let recording = matches!(self.stage, Stage::Recording(_));
        // Not when the recording starts, as a minimized window ignores its new size.
        if recording != self.is_bar {
            self.is_bar = recording;
            if recording {
                self.become_bar();
            } else {
                self.become_window();
            }
        }
        if recording {
            self.bar(ui);
            return;
        }
        let strip = Frame::new().fill(theme::METAL).inner_margin(Margin {
            left: 20,
            right: 20,
            top: 4,
            bottom: 18,
        });
        egui::Panel::bottom("strip")
            .frame(strip)
            .show_separator_line(false)
            .show(ui, |ui| self.strip(ui));
        let side = Frame::new().fill(theme::METAL).inner_margin(Margin {
            left: 4,
            right: 20,
            top: 20,
            bottom: 8,
        });
        egui::Panel::right("side")
            .frame(side)
            .resizable(false)
            .exact_size(SIDE + 24.0)
            .show_separator_line(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.side(ui));
            });
        let center = Frame::new().fill(theme::METAL).inner_margin(Margin {
            left: 20,
            right: 16,
            top: 20,
            bottom: 10,
        });
        egui::CentralPanel::default()
            .frame(center)
            .show(ui, |ui| self.display(ui));
    }

    fn display(&mut self, ui: &mut Ui) {
        let screens = format!("{}  Screens", icon::MONITOR);
        let app = format!("{}  One app", icon::APP_WINDOW);
        let camera = format!("{}  Only camera", icon::WEBCAM);
        let modes = [
            (Mode::Screens, screens.as_str()),
            (Mode::App, app.as_str()),
            (Mode::Camera, camera.as_str()),
        ];
        if let Some(mode) = theme::keys(ui, "mode", &modes, self.settings.mode, 42.0) {
            self.settings.mode = mode;
            // Coming back to the apps makes new pictures of them.
            self.seen.clear();
        }
        let overlay = self.overlay();
        theme::glass().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match self.settings.mode {
                Mode::Screens => {
                    let (list, previews) = (&self.sources.screens, &self.previews);
                    let chosen = |screen: &Screen| self.is_chosen(screen);
                    let clicked = display::screens(ui, list, chosen, overlay, previews);
                    if let Some(id) = clicked.map(|screen| screen.id.clone()) {
                        self.toggle_screen(id);
                    }
                }
                Mode::App => {
                    let (list, previews) = (&self.sources.windows, &self.previews);
                    let clicked = display::windows(ui, list, self.window, overlay, previews);
                    if let Some(window) = clicked {
                        self.window = Some(window.handle);
                        if window.minimized && self.live.is_some() {
                            sources::show_window(window);
                        }
                    }
                }
                Mode::Camera => {
                    let problem = self.camera_problem();
                    let waiting = problem.unwrap_or_else(|| "Waiting for the camera…".to_owned());
                    display::only_camera(ui, &waiting, &self.previews);
                }
            }
        });
    }

    fn toggle_screen(&mut self, id: String) {
        let mut ids: Vec<String> = self.chosen_screens().iter().map(|s| s.id.clone()).collect();
        match ids.iter().position(|other| *other == id) {
            Some(place) => drop(ids.remove(place)),
            None => ids.push(id),
        }
        self.settings.screens = Some(ids);
    }

    fn camera_problem(&self) -> Option<String> {
        if self.chosen_camera().is_none() {
            return Some("No camera is connected.".to_owned());
        }
        self.live.as_ref()?.camera()?.problem()
    }

    fn side(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 7.0;
        self.camera_settings(ui);
        divider(ui);
        self.sound_settings(ui);
        divider(ui);

        ui.label(egui::RichText::new("Pictures per second").font(bold(15.0)));
        let options = [(30, "30, smaller file"), (60, "60, smoother")];
        if let Some(fps) = theme::keys(ui, "fps", &options, self.settings.fps, 32.0) {
            self.settings.fps = fps;
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Save in").font(bold(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::button(ui, "Change…").clicked() {
                    self.pick_folder();
                }
            });
        });
        let folder = self.settings.folder.display().to_string();
        ui.add(egui::Label::new(theme::soft(&folder)).truncate());
    }

    fn camera_settings(&mut self, ui: &mut Ui) {
        let only_camera = self.settings.mode == Mode::Camera;
        let there = self.chosen_camera().is_some();
        ui.add_enabled_ui(there && !only_camera, |ui| {
            // It is always on if there is nothing else.
            let mut on = there && self.with_camera();
            if theme::switch(ui, &mut on, icon::WEBCAM, "Camera").changed() {
                self.settings.camera = on;
            }
        });
        if !there {
            ui.label(theme::soft("No camera is connected."));
            return;
        }
        if !self.with_camera() {
            return;
        }
        let current = self.chosen_camera().map(|camera| camera.id.clone());
        let cameras = self.sources.cameras.iter();
        let options = cameras
            .map(|c| (Some(c.id.clone()), c.name.clone()))
            .collect();
        if let Some(id) = choose(ui, "Choose the camera", options, &current) {
            self.settings.camera_id = id;
        }
        if let Some(problem) = self.camera_problem() {
            theme::alert(ui, &problem);
        }
        if only_camera {
            return;
        }
        ui.horizontal(|ui| {
            for corner in Corner::ALL {
                if corner_key(ui, corner, self.settings.corner == corner).clicked() {
                    self.settings.corner = corner;
                }
            }
        });
        let sizes = Size::ALL.map(|size| (size, size.name()));
        if let Some(size) = theme::keys(ui, "size", &sizes, self.settings.size, 32.0) {
            self.settings.size = size;
        }
    }

    fn sound_settings(&mut self, ui: &mut Ui) {
        let live = self.live.as_ref();
        let problem = |listener: Option<&Arc<Listener>>| listener.and_then(|l| l.problem());
        let computer_problem = problem(live.and_then(Live::computer));
        let microphone_problem = problem(live.and_then(Live::microphone));

        let on = &mut self.settings.computer;
        theme::switch(ui, on, icon::SPEAKER_HIGH, "Computer sound");
        if *on {
            meter(ui, self.loudness[0]);
        }
        if let Some(problem) = computer_problem {
            theme::alert(ui, &problem);
        }
        ui.add_space(6.0);
        let there = !self.sources.microphones.is_empty();
        ui.add_enabled_ui(there, |ui| {
            let mut on = there && self.settings.microphone;
            if theme::switch(ui, &mut on, icon::MICROPHONE, "Microphone").changed() {
                self.settings.microphone = on;
            }
        });
        if !there {
            ui.label(theme::soft("No microphone is connected."));
        } else if self.settings.microphone {
            meter(ui, self.loudness[1]);
            let mut options = vec![(None, "The one Windows uses".to_owned())];
            let microphones = self.sources.microphones.iter();
            options.extend(microphones.map(|m| (Some(m.id.clone()), m.name.clone())));
            let current = self.settings.microphone_id.clone();
            if let Some(id) = choose(ui, "Choose the microphone", options, &current) {
                self.settings.microphone_id = id;
            }
            if let Some(problem) = microphone_problem {
                theme::alert(ui, &problem);
            }
        }
    }

    /// The red key, and what it is going to do or has done.
    fn strip(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(58.0);
            let to_choose = self.to_choose().map(str::to_owned);
            let missing = to_choose.or_else(|| self.live.as_ref().and(self.plan().err()));
            let ready = missing.is_none();
            ui.add_enabled_ui(ready, |ui| {
                let text = format!("{}  Record", icon::RECORD);
                if theme::red_button(ui, &text, vec2(170.0, 54.0)).clicked() {
                    self.start();
                }
            });
            ui.add_space(10.0);
            let done = match &self.stage {
                Stage::Done(movie) => Some(movie.clone()),
                _ => None,
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(movie) = &done {
                    if theme::button(ui, "Show in folder").clicked()
                        && opener::reveal(&movie.file).is_err()
                    {
                        self.error = Some("The file is not there anymore.".to_owned());
                    }
                    let play = format!("{}  Play", icon::PLAY);
                    if theme::button(ui, &play).clicked() && opener::open(&movie.file).is_err() {
                        self.error = Some("The movie could not be opened.".to_owned());
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add_space(8.0);
                    self.words(ui, missing, done);
                });
            });
        });
    }

    fn words(&self, ui: &mut Ui, missing: Option<String>, done: Option<Movie>) {
        let line = |ui: &mut Ui, text: egui::RichText| {
            ui.add(egui::Label::new(text).truncate());
        };
        let main = |text: String| egui::RichText::new(text).font(bold(16.0)).color(theme::INK);
        if let Some(error) = &self.error {
            line(ui, main(error.clone()).color(theme::ALERT));
        } else if let Some(movie) = done {
            let name = movie.file.file_name().unwrap_or_default().to_string_lossy();
            let length = theme::time_label(movie.seconds);
            line(ui, main(format!("Saved {name} ({length})")));
            if let Some(note) = movie.note {
                line(ui, theme::soft(note).color(theme::ALERT));
                return;
            }
        } else {
            line(ui, main(missing.unwrap_or_else(|| self.summary())));
        }
        let keys = match self.hotkey {
            Some(_) => format!("{} starts and stops from any app.", hotkey::NAME),
            None => format!("{} does not work, as another app uses it.", hotkey::NAME),
        };
        line(ui, theme::soft(keys));
    }

    /// All there is while recording.
    fn bar(&mut self, ui: &mut Ui) {
        let Stage::Recording(recorder) = &self.stage else {
            return;
        };
        let started = recorder.is_started();
        let (paused, stopping) = (recorder.is_paused(), recorder.is_stopping());
        let seconds = recorder.seconds();
        let frame = Frame::new()
            .fill(theme::GLASS)
            .inner_margin(Margin::symmetric(16, 14));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(44.0);
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                let on = started && !paused && !stopping && seconds.fract() < 0.6;
                let color = if on {
                    theme::RED_LIGHT
                } else {
                    theme::GLASS_LINE
                };
                ui.painter().circle_filled(dot.center(), 8.0, color);
                let text = match (started, stopping) {
                    (_, true) => "Saving…".to_owned(),
                    (false, _) => "Get ready…".to_owned(),
                    _ => theme::time_label(seconds),
                };
                let text = egui::RichText::new(text)
                    .font(bold(24.0))
                    .color(theme::GLASS_INK);
                ui.label(text);
                if stopping {
                    return;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let stop = format!("{}  Stop", icon::STOP);
                    if theme::red_button(ui, &stop, vec2(104.0, 42.0)).clicked() {
                        recorder.stop();
                    }
                    let (symbol, name) = if paused {
                        (icon::PLAY, "Resume")
                    } else {
                        (icon::PAUSE, "Pause")
                    };
                    let pause = egui::Button::new(format!("{symbol}  {name}"));
                    let size = vec2(104.0, 42.0);
                    if ui
                        .add_enabled_ui(started, |ui| ui.add_sized(size, pause))
                        .inner
                        .clicked()
                    {
                        if paused {
                            recorder.resume();
                        } else {
                            recorder.pause();
                        }
                    }
                    if self.settings.computer || self.settings.microphone {
                        let width = ui.available_width().min(110.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
                        let loudness = self.loudness[0].max(self.loudness[1]);
                        theme::lamps(ui.painter(), rect, loudness);
                    }
                });
            });
        });
    }
}

impl eframe::App for QuickRecord {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Otherwise `draw` takes care of it.
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            self.update(true);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        // Saves the movie if the window is closed while recording.
        if let Stage::Recording(recorder) = std::mem::replace(&mut self.stage, Stage::Ready) {
            let _ = recorder.finish();
        }
    }
}

fn divider(ui: &mut Ui) {
    ui.add_space(8.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0, theme::LINE);
    ui.add_space(8.0);
}

fn meter(ui: &mut Ui, loudness: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    theme::lamps(ui.painter(), rect, loudness);
}

type Choice = (Option<String>, String);

/// A list that opens when it is clicked. Returns what was picked.
fn choose(
    ui: &mut Ui,
    name: &str,
    options: Vec<Choice>,
    current: &Option<String>,
) -> Option<Option<String>> {
    let mut picked = None;
    let shown = options
        .iter()
        .find(|(id, _)| id == current)
        .or(options.first());
    let shown = shown.map(|(_, name)| name.clone()).unwrap_or_default();
    let response = egui::ComboBox::from_id_salt(name)
        .selected_text(shown.clone())
        .width(ui.available_width())
        .truncate()
        .show_ui(ui, |ui| {
            for (id, name) in options {
                if ui.selectable_label(id == *current, name).clicked() {
                    picked = Some(id);
                }
            }
        })
        .response;
    let label = format!("{name}: {shown}");
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, &label));
    picked
}

/// A small screen with a block where the camera goes.
fn corner_key(ui: &mut Ui, corner: Corner, on: bool) -> egui::Response {
    let width = (SIDE - 3.0 * ui.spacing().item_spacing.x) / 4.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 42.0), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, on, corner.name()));
    let (fill, ink) = match (on, response.hovered()) {
        (true, _) => (theme::INK, theme::GLASS_INK),
        (false, true) => (theme::KEY_HOVER, theme::INK),
        (false, false) => (theme::KEY, theme::INK_SOFT),
    };
    let painter = ui.painter();
    let edge = Stroke::new(1.0, if on { theme::INK } else { theme::LINE });
    painter.rect(rect, 5, fill, edge, StrokeKind::Inside);
    let screen = Rect::from_center_size(rect.center(), vec2(40.0, 25.0));
    painter.rect_stroke(screen, 2, Stroke::new(1.5, ink), StrokeKind::Inside);
    let align = match corner {
        Corner::TopLeft => Align2::LEFT_TOP,
        Corner::TopRight => Align2::RIGHT_TOP,
        Corner::BottomLeft => Align2::LEFT_BOTTOM,
        Corner::BottomRight => Align2::RIGHT_BOTTOM,
    };
    let block = align.align_size_within_rect(vec2(14.0, 9.0), screen.shrink(4.0));
    let color = if on { theme::RED_LIGHT } else { ink };
    painter.rect_filled(block, 1, color);
    theme::focus_ring(ui, &response, theme::INK);
    response.on_hover_text(corner.name())
}
