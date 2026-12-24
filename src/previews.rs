//! Small copies of the live pictures, made in the background and shown in the window.

use crate::capture::Capture;
use crate::gpu::{Canvas, Gpu, Image, Layer, Picture};
use crate::sources::Target;
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, vec2};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// No preview is wider or higher than this, in pixels.
const LIMIT: u32 = 720;
/// Time between two pictures.
const PAUSE: Duration = Duration::from_millis(66);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Target(Target),
    Camera,
}

/// A finished picture, or `None` when all that were asked for are finished.
type Made = Option<(Subject, ColorImage)>;

pub struct Previews {
    ctx: egui::Context,
    textures: HashMap<Subject, TextureHandle>,
    made: (Sender<Made>, Receiver<Made>),
    jobs: Option<Sender<Vec<(Subject, Picture)>>>,
    /// When the last pictures were asked for, and whether they are still being made.
    asked: Instant,
    busy: bool,
}

impl Previews {
    pub fn new(ctx: &egui::Context) -> Previews {
        Previews {
            ctx: ctx.clone(),
            textures: HashMap::new(),
            made: channel(),
            jobs: None,
            asked: Instant::now(),
            busy: false,
        }
    }

    pub fn get(&self, subject: Subject) -> Option<&TextureHandle> {
        self.textures.get(&subject)
    }

    pub fn put(&mut self, subject: Subject, image: ColorImage) {
        match self.textures.get_mut(&subject) {
            Some(texture) => texture.set(image, TextureOptions::LINEAR),
            None => {
                let texture = self
                    .ctx
                    .load_texture("preview", image, TextureOptions::LINEAR);
                self.textures.insert(subject, texture);
            }
        }
    }

    pub fn forget(&mut self, subject: Subject) {
        self.textures.remove(&subject);
    }

    /// Takes over what is ready, and asks for the next pictures when it is time.
    pub fn update(&mut self, gpu: &Gpu, pictures: impl FnOnce() -> Vec<(Subject, Picture)>) {
        while let Ok(made) = self.made.1.try_recv() {
            match made {
                Some((subject, image)) => self.put(subject, image),
                None => self.busy = false,
            }
        }
        if self.busy || self.asked.elapsed() < PAUSE {
            return;
        }
        self.asked = Instant::now();
        let made = &self.made.0;
        let start = || worker(gpu.clone(), made.clone(), self.ctx.clone());
        let jobs = self.jobs.get_or_insert_with(start);
        self.busy = jobs.send(pictures()).is_ok();
    }

    /// Makes one picture of each window, which shows up when it is ready.
    pub fn snapshot(&self, gpu: &Gpu, targets: Vec<Target>) {
        let (gpu, made, ctx) = (gpu.clone(), self.made.0.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            crate::system::start();
            let Ok(mut canvas) = Canvas::new(&gpu, [LIMIT; 2]) else {
                return;
            };
            for target in targets {
                let Ok(capture) = Capture::open(&gpu, target) else {
                    continue;
                };
                if let Some(texture) = capture.first(Duration::from_millis(500))
                    && let Some(image) = shrink(&mut canvas, Picture::Texture(texture))
                {
                    let _ = made.send(Some((Subject::Target(target), image)));
                    ctx.request_repaint();
                }
            }
        });
    }
}

fn worker(gpu: Gpu, made: Sender<Made>, ctx: egui::Context) -> Sender<Vec<(Subject, Picture)>> {
    let (tx, rx) = channel::<Vec<(Subject, Picture)>>();
    std::thread::spawn(move || {
        let mut canvas = Canvas::new(&gpu, [LIMIT; 2]).ok();
        for jobs in rx {
            for (subject, picture) in jobs {
                let small = canvas.as_mut().and_then(|canvas| shrink(canvas, picture));
                if let Some(image) = small {
                    let _ = made.send(Some((subject, image)));
                }
            }
            let _ = made.send(None);
            ctx.request_repaint();
        }
    });
    tx
}

fn shrink(canvas: &mut Canvas, picture: Picture) -> Option<ColorImage> {
    let [width, height] = picture.size().map(|side| side as f32);
    let scale = (LIMIT as f32 / width.max(height)).min(1.0);
    let size = [width, height].map(|side| ((side * scale) as u32).max(1));
    let place = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32));
    let layer = Layer {
        picture,
        place,
        rounding: 0.0,
    };
    canvas.draw(&[layer]).ok()?;
    canvas.read(size).ok().map(to_egui)
}

fn to_egui(image: Image) -> ColorImage {
    let color = |pixel: &[u8; 4]| Color32::from_rgb(pixel[2], pixel[1], pixel[0]);
    let pixels = image.pixels.as_chunks().0.iter().map(color).collect();
    ColorImage::new(image.size.map(|side| side as usize), pixels)
}
