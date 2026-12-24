//! Everything that is switched on. Pictures and sound arrive here all the time, for the window
//! and for a recording.

use crate::camera::Camera;
use crate::capture::{Capture, ask_for_no_border};
use crate::gpu::Gpu;
use crate::sound::{Listener, Source};
use crate::sources::{Sources, Target};
use crate::system::{self, explain};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// What should be switched on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    pub targets: Vec<Target>,
    pub camera: Option<String>,
    pub computer: bool,
    /// The id of the microphone, or `None` in it for the one that Windows uses.
    pub microphone: Option<Option<String>>,
}

pub struct Live {
    pub gpu: Gpu,
    captures: HashMap<Target, Arc<Capture>>,
    camera: Option<(String, Arc<Camera>)>,
    computer: Option<Arc<Listener>>,
    microphone: Option<(Option<String>, Arc<Listener>)>,
    sources: Receiver<Sources>,
}

impl Live {
    /// Calls `on_change` when there is something new in `sources`.
    pub fn start(on_change: impl Fn() + Send + 'static) -> crate::Result<Live> {
        system::start();
        ask_for_no_border();
        let gpu = Gpu::new().map_err(|error| explain("Could not use the graphics card", &error))?;
        let (tx, sources) = channel();
        std::thread::spawn(move || {
            system::start();
            let mut last = None;
            loop {
                let now = Sources::list();
                if last.as_ref() != Some(&now) {
                    if tx.send(now.clone()).is_err() {
                        break;
                    }
                    on_change();
                    last = Some(now);
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        Ok(Live {
            gpu,
            captures: HashMap::new(),
            camera: None,
            computer: None,
            microphone: None,
            sources,
        })
    }

    /// The newest list of what there is, if it has changed.
    pub fn new_sources(&self) -> Option<Sources> {
        self.sources.try_iter().last()
    }

    /// Switches things on and off, and leaves alone what stays the same.
    pub fn set(&mut self, wanted: &Wanted) {
        self.captures
            .retain(|target, _| wanted.targets.contains(target));
        for target in &wanted.targets {
            if !self.captures.contains_key(target)
                && let Ok(capture) = Capture::open(&self.gpu, *target)
            {
                self.captures.insert(*target, Arc::new(capture));
            }
        }
        if self.camera.as_ref().map(|(id, _)| id) != wanted.camera.as_ref() {
            // The old one has to be let go first.
            self.camera = None;
            let open = |id: String| (id.clone(), Arc::new(Camera::open(id)));
            self.camera = wanted.camera.clone().map(open);
        }
        if self.computer.is_some() != wanted.computer {
            let listen = || Arc::new(Listener::open(Source::Computer));
            self.computer = wanted.computer.then(listen);
        }
        if self.microphone.as_ref().map(|(id, _)| id) != wanted.microphone.as_ref() {
            let listen = |id: Option<String>| {
                let source = Source::Microphone(id.clone());
                (id, Arc::new(Listener::open(source)))
            };
            self.microphone = wanted.microphone.clone().map(listen);
        }
    }

    pub fn captures(&self) -> impl Iterator<Item = (Target, &Arc<Capture>)> {
        self.captures
            .iter()
            .map(|(target, capture)| (*target, capture))
    }

    pub fn capture(&self, target: Target) -> Option<&Arc<Capture>> {
        self.captures.get(&target)
    }

    pub fn camera(&self) -> Option<&Arc<Camera>> {
        self.camera.as_ref().map(|(_, camera)| camera)
    }

    pub fn computer(&self) -> Option<&Arc<Listener>> {
        self.computer.as_ref()
    }

    pub fn microphone(&self) -> Option<&Arc<Listener>> {
        self.microphone.as_ref().map(|(_, listener)| listener)
    }
}
