//! Live pictures from a camera.

use crate::gpu::Image;
use crate::sources::attributes;
use crate::system::{self, explain};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{HSTRING, Interface, Result};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// Films until it is dropped. That also turns off the light on the camera.
pub struct Camera(Arc<Shared>);

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    latest: Mutex<Option<Arc<Image>>>,
    problem: Mutex<Option<String>>,
}

impl Camera {
    /// Returns right away, as starting a camera can take seconds.
    pub fn open(id: String) -> Camera {
        let shared = Arc::new(Shared::default());
        let camera = Camera(shared.clone());
        std::thread::spawn(move || {
            system::start();
            while !shared.stop.load(Relaxed) {
                if let Err(error) = film(&id, &shared) {
                    let problem = explain("Could not use the camera", &error);
                    *shared.problem.lock().unwrap() = Some(problem);
                    *shared.latest.lock().unwrap() = None;
                }
                // Tries again, as it may be plugged in or free later.
                for _ in 0..20 {
                    if !shared.stop.load(Relaxed) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        });
        camera
    }

    /// A camera that always shows the same picture, to try things out without a real one.
    pub fn still(image: Image) -> Camera {
        let shared = Shared::default();
        *shared.latest.lock().unwrap() = Some(Arc::new(image));
        Camera(Arc::new(shared))
    }

    pub fn latest(&self) -> Option<Arc<Image>> {
        self.0.latest.lock().unwrap().clone()
    }

    pub fn problem(&self) -> Option<String> {
        self.0.problem.lock().unwrap().clone()
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

fn film(id: &str, shared: &Shared) -> Result<()> {
    let source: IMFMediaSource = unsafe {
        let wanted = attributes(2)?;
        wanted.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        wanted.SetString(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            &HSTRING::from(id),
        )?;
        MFCreateDeviceSource(&wanted)?
    };
    let result = Reader::of_camera(&source).and_then(|mut reader| {
        while !shared.stop.load(Relaxed) {
            let Some((_, image)) = reader.next()? else {
                break;
            };
            *shared.latest.lock().unwrap() = Some(Arc::new(image));
            *shared.problem.lock().unwrap() = None;
        }
        Ok(())
    });
    let _ = unsafe { source.Shutdown() };
    result
}

/// Reads pictures one after the other, from a camera or from a video file.
pub struct Reader(IMFSourceReader);

impl Reader {
    pub fn of_camera(source: &IMFMediaSource) -> Result<Reader> {
        unsafe {
            let reader = MFCreateSourceReaderFromMediaSource(source, &reader_settings()?)?;
            let best = (0..)
                .map_while(|i| reader.GetNativeMediaType(STREAM, i).ok())
                .max_by(|a, b| rank(a).partial_cmp(&rank(b)).expect("all are numbers"));
            if let Some(best) = best {
                reader.SetCurrentMediaType(STREAM, None, &best)?;
            }
            Reader::start(reader)
        }
    }

    pub fn of_file(path: &Path) -> Result<Reader> {
        let path = HSTRING::from(path);
        Reader::start(unsafe { MFCreateSourceReaderFromURL(&path, &reader_settings()?)? })
    }

    fn start(reader: IMFSourceReader) -> Result<Reader> {
        unsafe {
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(STREAM, None, &kind)?;
        }
        Ok(Reader(reader))
    }

    /// The next picture and its time, or `None` at the end.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<(i64, Image)>> {
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            let (flags_out, time_out) = (Some(&raw mut flags), Some(&raw mut time));
            let reader = &self.0;
            unsafe { reader.ReadSample(STREAM, 0, None, flags_out, time_out, Some(&mut sample))? };
            if let Some(sample) = sample {
                return Ok(Some((time, self.image(&sample)?)));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }

    fn image(&self, sample: &IMFSample) -> Result<Image> {
        unsafe {
            let kind = self.0.GetCurrentMediaType(STREAM)?;
            let [width, height] = pair(&kind, &MF_MT_FRAME_SIZE);
            let row = width as usize * 4;
            let mut pixels = Vec::with_capacity(row * height as usize);
            let buffer: IMF2DBuffer = sample.ConvertToContiguousBuffer()?.cast()?;
            // The rows can have space between them, or start with the last one.
            let (mut first, mut step) = (std::ptr::null_mut(), 0);
            buffer.Lock2D(&mut first, &mut step)?;
            for y in 0..height as isize {
                let start = first.offset(y * step as isize);
                pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
            }
            buffer.Unlock2D()?;
            Ok(Image {
                size: [width, height],
                pixels,
            })
        }
    }
}

fn reader_settings() -> Result<IMFAttributes> {
    let settings = attributes(1)?;
    // Decodes and converts whatever the camera sends.
    unsafe { settings.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)? };
    Ok(settings)
}

/// Two numbers that are stored as one, such as a width and a height.
fn pair(kind: &IMFMediaType, key: &windows::core::GUID) -> [u32; 2] {
    let both = unsafe { kind.GetUINT64(key) }.unwrap_or(0);
    [(both >> 32) as u32, both as u32]
}

/// Cameras offer many formats. Smooth ones are better than big ones, up to a sensible size.
fn rank(kind: &IMFMediaType) -> (bool, bool, u32, f32) {
    let [width, height] = pair(kind, &MF_MT_FRAME_SIZE);
    let [frames, seconds] = pair(kind, &MF_MT_FRAME_RATE);
    let fps = frames as f32 / seconds.max(1) as f32;
    let fits = width <= 1920 && height <= 1920 && width * height <= 1920 * 1080;
    (fps >= 23.0, fits, width * height, fps.min(30.0))
}
